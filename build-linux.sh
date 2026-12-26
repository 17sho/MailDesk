#!/usr/bin/env bash
# MailDesk (Tauri v2 + Rust + WebKitGTK) Linux 一键打包脚本
# 支持产出：
#   - Debian / Ubuntu / Deepin / UOS 安装包 (.deb，约 5~6 MB)
#   - Fedora / RHEL / openSUSE 安装包       (.rpm，约 5~6 MB)
#   - 全发行版通用绿色单文件便携包          (.AppImage，支持应用内 Ed25519 原子自更新)
#
# 用法示例：
#   chmod +x build-linux.sh
#   ./build-linux.sh                       # 构建当前 Linux 架构的 .deb + .rpm + .AppImage
#   ./build-linux.sh --bundles deb,rpm     # 按需指定打包格式
#   ./build-linux.sh --mode test           # 运行全量 Rust 单元测试与二进制入口校验

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

MODE="release"
BUNDLES="deb,rpm,appimage"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --mode)
      MODE="$2"
      shift 2
      ;;
    --bundles)
      BUNDLES="$2"
      shift 2
      ;;
    *)
      echo "未知参数: $1 (支持 --mode release|test --bundles deb,rpm,appimage)" >&2
      exit 1
      ;;
  esac
done

if [[ "$(uname -s)" != "Linux" ]]; then
  echo "错误：Linux 原生 .deb / .rpm / .AppImage 依赖 GTK3 / WebKitGTK 4.1 与系统链接器，" >&2
  echo "请在 Linux 本机或 GitHub Actions ubuntu-22.04 Runner 上执行。" >&2
  exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "未检测到 Rust 工具链 (cargo)，请先安装: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
  exit 1
fi

if ! command -v npm >/dev/null 2>&1; then
  echo "未检测到 Node.js / npm，请先安装 Node.js 20+" >&2
  exit 1
fi

if [[ "$MODE" == "test" ]]; then
  echo "==> 运行 MailDesk Linux Rust 核心单元测试与二进制入口校验..."
  (cd src-tauri && cargo test --lib && cargo check --bins)
  exit 0
fi

HOST_ARCH="$(uname -m)"
case "$HOST_ARCH" in
  x86_64|amd64)
    ASSET_ARCH="x64"
    ;;
  aarch64|arm64)
    ASSET_ARCH="arm64"
    ;;
  *)
    ASSET_ARCH="$HOST_ARCH"
    ;;
esac

if [[ ! -d node_modules ]]; then
  echo "==> 安装前端依赖..."
  npm ci || npm install
fi

VERSION="$(node -p "require('./package.json').version")"
echo "==> 开始构建 MailDesk v${VERSION} (Linux ${ASSET_ARCH}, bundles=${BUNDLES})..."

# 兼容 Ubuntu 22.04/24.04 新版 ELF .relr.dyn 段与无 FUSE 容器环境下的 AppImage 打包
export NO_STRIP=true
export APPIMAGE_EXTRACT_AND_RUN=1

IFS=',' read -r -a BUNDLE_ARR <<< "$BUNDLES"
npx tauri build --bundles "${BUNDLE_ARR[@]}"

OUT_DIR="$SCRIPT_DIR/release-artifacts"
BASE_NAME="MailDesk-v${VERSION}-linux-${ASSET_ARCH}"
mkdir -p "$OUT_DIR"

BUNDLE_ROOT="src-tauri/target/release/bundle"
COLLECTED_FILES=()

if [[ -d "$BUNDLE_ROOT/deb" ]]; then
  DEB_SRC="$(find "$BUNDLE_ROOT/deb" -maxdepth 1 -type f -name '*.deb' | head -n 1 || true)"
  if [[ -n "$DEB_SRC" ]]; then
    cp -f "$DEB_SRC" "$OUT_DIR/${BASE_NAME}.deb"
    COLLECTED_FILES+=("${BASE_NAME}.deb")
  fi
fi

if [[ -d "$BUNDLE_ROOT/rpm" ]]; then
  RPM_SRC="$(find "$BUNDLE_ROOT/rpm" -maxdepth 1 -type f -name '*.rpm' | head -n 1 || true)"
  if [[ -n "$RPM_SRC" ]]; then
    cp -f "$RPM_SRC" "$OUT_DIR/${BASE_NAME}.rpm"
    COLLECTED_FILES+=("${BASE_NAME}.rpm")
  fi
fi

if [[ -d "$BUNDLE_ROOT/appimage" ]]; then
  APPIMG_SRC="$(find "$BUNDLE_ROOT/appimage" -maxdepth 1 -type f -name '*.AppImage' | head -n 1 || true)"
  if [[ -n "$APPIMG_SRC" ]]; then
    cp -f "$APPIMG_SRC" "$OUT_DIR/${BASE_NAME}.AppImage"
    chmod +x "$OUT_DIR/${BASE_NAME}.AppImage"
    COLLECTED_FILES+=("${BASE_NAME}.AppImage")
  fi
fi

if [[ "${#COLLECTED_FILES[@]}" -eq 0 ]]; then
  echo "错误：未在 $BUNDLE_ROOT 下找到任何已生成的 Linux 安装包" >&2
  exit 1
fi

(
  cd "$OUT_DIR"
  sha256sum "${COLLECTED_FILES[@]}" > "SHA256SUMS-linux-${ASSET_ARCH}.txt"
)

echo ""
echo "✅ 构建完成！Linux 发行包已输出至: $OUT_DIR"
(cd "$OUT_DIR" && ls -lh "${COLLECTED_FILES[@]}")
cat "$OUT_DIR/SHA256SUMS-linux-${ASSET_ARCH}.txt"
