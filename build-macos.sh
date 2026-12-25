#!/usr/bin/env bash
# MailDesk v1.2.0 (Tauri v2 + Rust + WKWebView) macOS 一键打包脚本
# 支持产出：
#   - Apple Silicon 原生包 (--arch arm64)
#   - Intel Mac 原生包     (--arch x64)
#   - 双芯片通用二合一包   (--arch universal)
#   - 当前机器原生包       (--arch native，默认)
#
# 用法示例：
#   chmod +x build-macos.sh
#   ./build-macos.sh                       # 构建当前 Mac 芯片架构的 .app + .dmg + .zip
#   ./build-macos.sh --arch universal      # 构建 Apple Silicon + Intel 二合一通用版 .dmg + .zip
#   ./build-macos.sh --mode test           # 运行全量 Rust 单元测试

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

MODE="release"
ARCH="native"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --mode)
      MODE="$2"
      shift 2
      ;;
    --arch)
      ARCH="$2"
      shift 2
      ;;
    *)
      echo "未知参数: $1 (支持 --mode release|test --arch native|arm64|x64|universal)" >&2
      exit 1
      ;;
  esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "错误：macOS 原生 .app / .dmg 包依赖 Apple Cocoa / WKWebView / Security.framework 与 hdiutil，" >&2
  echo "必须在 macOS 本机或 GitHub Actions macOS Runner (.github/workflows/macos-release.yml) 上执行。" >&2
  exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "未检测到 Rust 工具链 (cargo)，请先运行: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
  exit 1
fi

if ! command -v npm >/dev/null 2>&1; then
  echo "未检测到 Node.js / npm，请先安装 Node.js 20+ (例如 brew install node)" >&2
  exit 1
fi

if [[ "$MODE" == "test" ]]; then
  echo "==> 运行 MailDesk Rust 核心单元测试..."
  (cd src-tauri && cargo test --lib)
  exit 0
fi

HOST_MACHINE="$(uname -m)"
case "$ARCH" in
  native)
    if [[ "$HOST_MACHINE" == "arm64" ]]; then
      RUST_TARGET="aarch64-apple-darwin"
      ASSET_ARCH="arm64"
    else
      RUST_TARGET="x86_64-apple-darwin"
      ASSET_ARCH="x64"
    fi
    ;;
  arm64|aarch64)
    RUST_TARGET="aarch64-apple-darwin"
    ASSET_ARCH="arm64"
    ;;
  x64|x86_64)
    RUST_TARGET="x86_64-apple-darwin"
    ASSET_ARCH="x64"
    ;;
  universal)
    RUST_TARGET="universal-apple-darwin"
    ASSET_ARCH="universal"
    ;;
  *)
    echo "不支持的 --arch 值: $ARCH (可选: native | arm64 | x64 | universal)" >&2
    exit 1
    ;;
esac

echo "==> 检查并安装 Rust 目标架构 ($RUST_TARGET)..."
if [[ "$RUST_TARGET" == "universal-apple-darwin" ]]; then
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
else
  rustup target add "$RUST_TARGET"
fi

if [[ ! -d node_modules ]]; then
  echo "==> 安装前端依赖..."
  npm install
fi

VERSION="$(node -p "require('./package.json').version")"
echo "==> 开始构建 MailDesk v${VERSION} (macOS ${ASSET_ARCH})..."

npx tauri build --target "$RUST_TARGET" --bundles app

APP_BUNDLE="src-tauri/target/${RUST_TARGET}/release/bundle/macos/MailDesk.app"
if [[ ! -d "$APP_BUNDLE" ]]; then
  echo "未找到构建产物: $APP_BUNDLE" >&2
  exit 1
fi

echo "==> 执行 macOS Ad-hoc 签名与 Bundle 结构校验..."
codesign --force --deep --sign - "$APP_BUNDLE"
plutil -lint "$APP_BUNDLE/Contents/Info.plist"
EXEC_NAME="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$APP_BUNDLE/Contents/Info.plist")"
test -x "$APP_BUNDLE/Contents/MacOS/$EXEC_NAME"
file "$APP_BUNDLE/Contents/MacOS/$EXEC_NAME"
du -sh "$APP_BUNDLE"

OUT_DIR="$SCRIPT_DIR/release-artifacts"
BASE_NAME="MailDesk-v${VERSION}-macos-${ASSET_ARCH}"
STAGE_DIR="$(mktemp -d)/${BASE_NAME}"
mkdir -p "$OUT_DIR" "$STAGE_DIR"

ditto "$APP_BUNDLE" "$STAGE_DIR/MailDesk.app"
if [[ -f "$SCRIPT_DIR/docs/MACOS.md" ]]; then
  cp "$SCRIPT_DIR/docs/MACOS.md" "$STAGE_DIR/MACOS_README.md"
fi

echo "==> 生成 macOS 便携更新包 (${BASE_NAME}.zip)..."
rm -f "$OUT_DIR/${BASE_NAME}.zip"
ditto -c -k --sequesterRsrc --keepParent "$STAGE_DIR" "$OUT_DIR/${BASE_NAME}.zip"

echo "==> 生成 macOS 拖拽安装镜像 (${BASE_NAME}.dmg)..."
ln -s /Applications "$STAGE_DIR/Applications"
rm -f "$OUT_DIR/${BASE_NAME}.dmg"
hdiutil create -volname "MailDesk" -srcfolder "$STAGE_DIR" -ov -format UDZO "$OUT_DIR/${BASE_NAME}.dmg"

(
  cd "$OUT_DIR"
  shasum -a 256 "${BASE_NAME}.dmg" "${BASE_NAME}.zip" > "SHA256SUMS-macos-${ASSET_ARCH}.txt"
)

echo ""
echo "构建完成！macOS 发行包已输出至: $OUT_DIR"
du -h "$OUT_DIR/${BASE_NAME}.dmg" "$OUT_DIR/${BASE_NAME}.zip"
cat "$OUT_DIR/SHA256SUMS-macos-${ASSET_ARCH}.txt"
