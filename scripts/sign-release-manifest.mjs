#!/usr/bin/env node
/**
 * MailDesk 发行包 Ed25519 签名清单生成工具（零第三方依赖，基于 Node.js 原生 crypto）
 *
 * 用法：
 *   1. 生成全新 Ed25519 密钥对：
 *      node scripts/sign-release-manifest.mjs --keygen
 *   2. 对构建产物生成 update-manifest.json 与 update-manifest.json.sig：
 *      MAILDESK_SIGNING_KEY_HEX=<64位私钥种子hex> node scripts/sign-release-manifest.mjs <version> <repo> <dist_dir>
 */
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);

if (args.includes("--keygen")) {
  const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
  const pubDer = publicKey.export({ type: "spki", format: "der" });
  const privDer = privateKey.export({ type: "pkcs8", format: "der" });
  // RFC 8410: Ed25519 SPKI 末尾 32 字节为原始公钥，PKCS#8 末尾 32 字节为原始私钥种子
  const rawPubHex = pubDer.subarray(pubDer.length - 32).toString("hex");
  const rawSeedHex = privDer.subarray(privDer.length - 32).toString("hex");
  console.log("Ed25519 Public Key (填入 src-tauri/src/enterprise.rs TRUSTED_UPDATE_PUBKEY_HEX):");
  console.log(rawPubHex);
  console.log("\nEd25519 Private Seed (存入 GitHub Actions Secret MAILDESK_SIGNING_KEY_HEX):");
  console.log(rawSeedHex);
  process.exit(0);
}

const [version, repo, distDir] = args;
if (!version || !repo || !distDir) {
  console.error("用法: node scripts/sign-release-manifest.mjs <version> <owner/repo> <dist_dir>");
  process.exit(1);
}

const seedHex = (process.env.MAILDESK_SIGNING_KEY_HEX || "").trim();
if (seedHex.length !== 64) {
  console.error("缺少有效的 64 位十六进制环境变量 MAILDESK_SIGNING_KEY_HEX");
  process.exit(1);
}

// 组装 PKCS#8 Ed25519 私钥 DER 头 + 32 字节种子
const pkcs8Prefix = Buffer.from("302e020100300506032b657004220420", "hex");
const privKeyObj = crypto.createPrivateKey({
  key: Buffer.concat([pkcs8Prefix, Buffer.from(seedHex, "hex")]),
  format: "der",
  type: "pkcs8",
});

const files = fs
  .readdirSync(distDir)
  .filter((f) => f.endsWith(".exe") || f.endsWith(".zip") || f.endsWith(".7z"));

const assets = files.map((name) => {
  const full = path.join(distDir, name);
  const buf = fs.readFileSync(full);
  const sha256 = crypto.createHash("sha256").update(buf).digest("hex");
  return {
    name,
    size: buf.length,
    sha256,
    url: `https://github.com/${repo}/releases/download/v${version}/${encodeURIComponent(name)}`,
  };
});

const manifest = {
  version,
  publishedAt: new Date().toISOString(),
  assets,
};

const manifestBytes = Buffer.from(JSON.stringify(manifest, null, 2), "utf8");
const sigHex = crypto.sign(null, manifestBytes, privKeyObj).toString("hex");

fs.writeFileSync(path.join(distDir, "update-manifest.json"), manifestBytes);
fs.writeFileSync(path.join(distDir, "update-manifest.json.sig"), sigHex, "utf8");
console.log(`已生成签名清单 (${assets.length} 个产物): update-manifest.json & update-manifest.json.sig`);
