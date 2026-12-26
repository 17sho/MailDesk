#!/usr/bin/env node
/**
 * MailDesk 发行包 Ed25519 签名清单与 SHA256SUMS 生成工具（零第三方依赖，基于 Node.js 原生 crypto）
 *
 * 产出文件（与客户端 src-tauri/src/enterprise.rs 在线更新协议 100% 对齐）：
 *   - MailDesk-update-manifest-v1.json
 *   - MailDesk-update-manifest-v1.sig   (64-byte raw Ed25519 签名)
 *   - SHA256SUMS.txt
 *
 * 用法：
 *   1. 生成全新 Ed25519 密钥对：
 *      node scripts/sign-release-manifest.mjs --keygen
 *   2. 对构建产物目录生成签名清单与校验文件：
 *      MAILDESK_SIGNING_KEY_HEX=<64位私钥种子hex> node scripts/sign-release-manifest.mjs <version> <owner/repo> <dist_dir>
 */
import { execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);

if (args.includes("--keygen")) {
  const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
  const pubDer = publicKey.export({ type: "spki", format: "der" });
  const privDer = privateKey.export({ type: "pkcs8", format: "der" });
  const rawPub = pubDer.subarray(pubDer.length - 32);
  const rawSeed = privDer.subarray(privDer.length - 32);
  console.log("Ed25519 Public Key (Base64 -> 填入 enterprise.rs TRUSTED_PUBKEYS_B64):");
  console.log(rawPub.toString("base64"));
  console.log("\nEd25519 Private Seed (Hex -> 存入 GitHub Secret MAILDESK_SIGNING_KEY_HEX):");
  console.log(rawSeed.toString("hex"));
  process.exit(0);
}

const [rawVersion, repo, distDir, optionalNotesFile] = args;
if (!rawVersion || !repo || !distDir) {
  console.error("用法: node scripts/sign-release-manifest.mjs <version> <owner/repo> <dist_dir> [notes_file]");
  process.exit(1);
}

const version = rawVersion.replace(/^v/i, "").trim();
const seedHex = (process.env.MAILDESK_SIGNING_KEY_HEX || "").trim();
if (!/^[0-9a-fA-F]{64}$/.test(seedHex)) {
  console.error("缺少有效的 64 位十六进制环境变量 MAILDESK_SIGNING_KEY_HEX");
  process.exit(1);
}

// 组装 RFC 8410 PKCS#8 Ed25519 私钥 DER 头 + 32 字节种子
const pkcs8Prefix = Buffer.from("302e020100300506032b657004220420", "hex");
const privKeyObj = crypto.createPrivateKey({
  key: Buffer.concat([pkcs8Prefix, Buffer.from(seedHex, "hex")]),
  format: "der",
  type: "pkcs8",
});

const ASSET_EXTS = [".exe", ".zip", ".7z", ".dmg", ".tar.gz", ".appimage", ".deb", ".rpm"];
const files = fs
  .readdirSync(distDir)
  .filter(
    (f) =>
      !f.startsWith("MailDesk-update-manifest") &&
      !f.startsWith("SHA256SUMS") &&
      !f.includes("source-bundle") &&
      ASSET_EXTS.some((ext) => f.toLowerCase().endsWith(ext)),
  )
  .sort();

if (files.length === 0) {
  console.error(`目录 ${distDir} 中未找到可签名的发行安装包`);
  process.exit(1);
}

const assets = {};
const shaLines = [];

for (const name of files) {
  const full = path.join(distDir, name);
  const stat = fs.statSync(full);
  if (!stat.isFile()) continue;
  const buf = fs.readFileSync(full);
  const sha256 = crypto.createHash("sha256").update(buf).digest("hex");
  assets[name] = {
    size: buf.length,
    sha256,
    url: `https://github.com/${repo}/releases/download/v${version}/${encodeURIComponent(name)}`,
  };
  shaLines.push(`${sha256}  ${name}`);
}

let releaseNotes = "";
try {
  if (optionalNotesFile && fs.existsSync(optionalNotesFile)) {
    releaseNotes = fs.readFileSync(optionalNotesFile, "utf8").trim();
  } else {
    releaseNotes = execFileSync(
      process.execPath,
      [path.resolve("scripts/extract-release-notes.mjs"), version],
      { encoding: "utf8" },
    ).trim();
  }
} catch {
  releaseNotes = "";
}

const manifest = {
  schemaVersion: 1,
  version,
  repository: repo,
  publishedAt: new Date().toISOString(),
  releaseNotes,
  assets,
};

const manifestBytes = Buffer.from(JSON.stringify(manifest, null, 2) + "\n", "utf8");
const rawSig = crypto.sign(null, manifestBytes, privKeyObj); // 64 bytes raw Ed25519 signature

const manifestPath = path.join(distDir, "MailDesk-update-manifest-v1.json");
const sigPath = path.join(distDir, "MailDesk-update-manifest-v1.sig");
const sumsPath = path.join(distDir, "SHA256SUMS.txt");

fs.writeFileSync(manifestPath, manifestBytes);
fs.writeFileSync(sigPath, rawSig);

const manifestSha = crypto.createHash("sha256").update(manifestBytes).digest("hex");
const sigSha = crypto.createHash("sha256").update(rawSig).digest("hex");
shaLines.push(`${manifestSha}  MailDesk-update-manifest-v1.json`);
shaLines.push(`${sigSha}  MailDesk-update-manifest-v1.sig`);
fs.writeFileSync(sumsPath, shaLines.join("\n") + "\n", "utf8");

console.log(
  `已签发 v${version} 更新清单 (${Object.keys(assets).length} 个发行包): MailDesk-update-manifest-v1.json / .sig & SHA256SUMS.txt`,
);
