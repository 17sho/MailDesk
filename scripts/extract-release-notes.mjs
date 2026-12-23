#!/usr/bin/env node
/**
 * 从 CHANGELOG.md 提取指定版本的结构化更新说明（若未找到对应章节则自动汇总最近 Git 提交记录），
 * 确保每一次发布在 GitHub Release 页面与客户端 Ed25519 签名清单（应用内更新弹窗）中都附带清晰的更新内容。
 *
 * 用法：
 *   node scripts/extract-release-notes.mjs <version> [output_file]
 */
import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const rawVer = (process.argv[2] || "").trim().replace(/^v/i, "");
const outFile = process.argv[3] || "";

if (!rawVer) {
  console.error("用法: node scripts/extract-release-notes.mjs <version> [output_file]");
  process.exit(1);
}

function extractFromChangelog(version) {
  const changelogPath = path.resolve("CHANGELOG.md");
  if (!fs.existsSync(changelogPath)) return "";
  const content = fs.readFileSync(changelogPath, "utf8").replace(/\r\n/g, "\n");
  const escaped = version.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const headingRe = new RegExp(
    `^##\\s+(?:\\[?v?${escaped}\\]?)(?:\\s+-\\s+.*|\\s*)$`,
    "m",
  );
  const match = headingRe.exec(content);
  if (!match) return "";

  const startIdx = match.index + match[0].length;
  const rest = content.slice(startIdx);
  const nextHeading = /^##\s+\[?v?\d+\.\d+\.\d+/m.exec(rest);
  const section = (nextHeading ? rest.slice(0, nextHeading.index) : rest)
    .replace(/^\s*---\s*$/gm, "")
    .trim();
  return section;
}

function fallbackFromGitLog(version) {
  try {
    const tagsRaw = execSync("git tag --sort=-v:refname", {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    })
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((t) => /^v\d+\.\d+\.\d+$/.test(t) && t !== `v${version}`);
    const prevTag = tagsRaw[0] || "";
    const range = prevTag ? `${prevTag}..HEAD` : "-n 12";
    const logOut = execSync(`git log ${range} --pretty=format:%s`, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    })
      .split(/\r?\n/)
      .map((line) =>
        line
          .trim()
          .replace(/\s*\[(win-only|mac-only)\]\s*/gi, " ")
          .replace(/^chore\(release\):\s*v[\d.]+\s*-\s*/i, ""),
      )
      .filter((line) => line && !/^chore\(release\):\s*v[\d.]+$/i.test(line));

    const unique = [...new Set(logOut)];
    if (unique.length === 0) return "";
    const bullets = [];
    for (const item of unique) {
      if (item.includes("、") && item.length > 22 && !item.startsWith("-")) {
        for (const sub of item.split("、").map((s) => s.trim()).filter(Boolean)) {
          bullets.push(`- ${sub}`);
        }
      } else {
        bullets.push(`- ${item}`);
      }
    }
    return `### ✨ 本次更新要点\n${bullets.join("\n")}`;
  } catch {
    return "";
  }
}

let notes = extractFromChangelog(rawVer);
if (!notes) {
  notes = fallbackFromGitLog(rawVer);
}
if (!notes) {
  notes = `- MailDesk v${rawVer} 体验优化与稳定性提升`;
}

if (outFile) {
  fs.writeFileSync(outFile, notes + "\n", "utf8");
} else {
  process.stdout.write(notes + "\n");
}
