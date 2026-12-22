#!/usr/bin/env node
import fs from "node:fs";

const raw = (process.argv[2] || "").trim().replace(/^v/i, "");
if (!/^\d+\.\d+\.\d+/.test(raw)) {
  console.error(`版本号无效: ${process.argv[2]}`);
  process.exit(1);
}

for (const jsonPath of ["package.json", "src-tauri/tauri.conf.json"]) {
  const data = JSON.parse(fs.readFileSync(jsonPath, "utf8"));
  data.version = raw;
  fs.writeFileSync(jsonPath, JSON.stringify(data, null, 2) + "\n", "utf8");
}

let toml = fs.readFileSync("src-tauri/Cargo.toml", "utf8");
toml = toml.replace(/^version\s*=\s*".*?"/m, `version = "${raw}"`);
fs.writeFileSync("src-tauri/Cargo.toml", toml, "utf8");
console.log(`版本号已同步为 ${raw}`);
