#!/usr/bin/env node
/**
 * 将根目录 CHANGELOG.md 自动解析并生成前端内置的 src/releaseNotes.ts，
 * 让应用内「版本更新日志」弹窗即使在离线或静默无感升级完成后也能随时查看每个版本的详细更新项。
 */
import fs from "node:fs";
import path from "node:path";

const changelogPath = path.resolve("CHANGELOG.md");
const targetTsPath = path.resolve("src/releaseNotes.ts");

const raw = fs.existsSync(changelogPath)
  ? fs.readFileSync(changelogPath, "utf8").replace(/\r\n/g, "\n")
  : "";

const entries = [];
const regex = /^##\s+\[?v?(\d+\.\d+\.\d+)\]?(?:\s+-\s+([^\n]+))?\s*$/gm;
const matches = [...raw.matchAll(regex)];

for (let i = 0; i < matches.length; i++) {
  const m = matches[i];
  const version = m[1].trim();
  const date = (m[2] || "").trim();
  const start = m.index + m[0].length;
  const end = i + 1 < matches.length ? matches[i + 1].index : raw.length;
  const notes = raw
    .slice(start, end)
    .replace(/^\s*---\s*$/gm, "")
    .trim();
  if (notes) {
    entries.push({ version, date, notes });
  }
}

const tsSource = `// 本文件由 scripts/sync-changelog-ts.mjs 从 CHANGELOG.md 自动同步生成
export interface ReleaseChangelogEntry {
  version: string;
  date: string;
  notes: string;
}

export const BUNDLED_CHANGELOG: ReleaseChangelogEntry[] = ${JSON.stringify(
  entries,
  null,
  2,
)};

/**
 * 清洗 GitHub Release Body 中的下载表格与模板横幅，仅保留纯粹的「更新了哪些东西」条目，供应用内更新弹窗结构化展示
 */
export function cleanReleaseNotesForModal(rawNotes?: string, version?: string): string {
  let text = (rawNotes || "").replace(/\\r\\n/g, "\\n").trim();
  if (text) {
    // 剥离顶部版本大标题与 Ed25519 固定提示引用行
    text = text
      .replace(/^##\\s+⚡\\s+MailDesk[^\\n]*\\n+/gm, "")
      .replace(/^>\\s*本次发布包含完整的\\s*\\*\\*Ed25519[\\s\\S]*?(?=\\n\\n|\\n###|$)/gm, "")
      .replace(/^###\\s*📝\\s*本次更新内容[^\\n]*\\n+/gm, "");

    // 剥离「下载选择指南」表格及后续的 macOS 首次打开提示 / Full Changelog 链接
    const dlIdx = text.search(/^###\\s*📦\\s*下载选择指南/m);
    if (dlIdx >= 0) {
      text = text.slice(0, dlIdx);
    }
    text = text
      .replace(/^\\*\\*Full Changelog\\*\\*:.*$/gm, "")
      .replace(/^\\s*---\\s*$/gm, "")
      .trim();
  }

  if (text) return text;
  if (version) {
    const cleanVer = version.replace(/^v/i, "").trim();
    const hit = BUNDLED_CHANGELOG.find((e) => e.version === cleanVer);
    if (hit) return hit.notes;
  }
  return BUNDLED_CHANGELOG[0]?.notes || "";
}
`;

fs.writeFileSync(targetTsPath, tsSource, "utf8");
console.log(`已同步 ${entries.length} 个版本的更新日志至 src/releaseNotes.ts`);
