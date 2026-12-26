param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$Message = "",
    [string[]]$Notes = @(),
    [switch]$WindowsOnly,
    [switch]$MacOnly,
    [switch]$LinuxOnly
)

$ErrorActionPreference = "Stop"
$CleanVer = $Version.Trim().TrimStart("v", "V")
if ($CleanVer -notmatch "^\d+\.\d+\.\d+$") {
    throw "版本号格式无效: '$Version'（示例: 1.5.3）"
}
$Tag = "v$CleanVer"
$ProjectRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $ProjectRoot

Write-Host "==> 正在同步更新版本号至 $CleanVer ..." -ForegroundColor Cyan

# 1. 更新 package.json 与 src-tauri/tauri.conf.json
foreach ($jsonFile in @("package.json", "src-tauri\tauri.conf.json")) {
    $raw = Get-Content $jsonFile -Raw -Encoding UTF8 | ConvertFrom-Json
    $raw.version = $CleanVer
    $out = ($raw | ConvertTo-Json -Depth 20) + "`n"
    [System.IO.File]::WriteAllText((Join-Path $ProjectRoot $jsonFile), $out, (New-Object System.Text.UTF8Encoding($false)))
}

# 2. 更新 src-tauri/Cargo.toml
$cargoPath = Join-Path $ProjectRoot "src-tauri\Cargo.toml"
$cargoContent = [System.IO.File]::ReadAllText($cargoPath, [System.Text.Encoding]::UTF8)
$cargoContent = [regex]::Replace($cargoContent, '(?m)^version\s*=\s*".*?"', "version = `"$CleanVer`"")
[System.IO.File]::WriteAllText($cargoPath, $cargoContent, (New-Object System.Text.UTF8Encoding($false)))

# 3. 确保 CHANGELOG.md 包含当前版本的详细更新说明（若尚未手动编写则根据 -Notes / -Message 自动生成结构化条目）
$changelogPath = Join-Path $ProjectRoot "CHANGELOG.md"
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
if (-not (Test-Path $changelogPath)) {
    [System.IO.File]::WriteAllText($changelogPath, "# MailDesk 版本更新日志 (Changelog)`n`n---`n", $utf8NoBom)
}
$clText = [System.IO.File]::ReadAllText($changelogPath, [System.Text.Encoding]::UTF8)
$escapedVer = [regex]::Escape($CleanVer)
if ($clText -notmatch "(?m)^##\s+\[?v?$escapedVer\]?") {
    $today = (Get-Date).ToString("yyyy-MM-dd")
    $bulletLines = New-Object System.Collections.Generic.List[string]
    if ($Notes -and $Notes.Count -gt 0) {
        foreach ($n in $Notes) {
            $t = $n.Trim()
            if ($t) {
                if ($t.StartsWith("-") -or $t.StartsWith("###")) { $bulletLines.Add($t) }
                else { $bulletLines.Add("- $t") }
            }
        }
    } elseif ($Message.Trim()) {
        $parts = $Message.Trim() -split "[；;、]"
        foreach ($p in $parts) {
            $t = $p.Trim()
            if ($t) { $bulletLines.Add("- $t") }
        }
    } else {
        $bulletLines.Add("- MailDesk $Tag 体验优化与稳定性提升")
    }

    $newSection = "`n## [v$CleanVer] - $today`n`n### ✨ 本次更新内容`n" + ($bulletLines -join "`n") + "`n`n---`n"
    $dividerIdx = $clText.IndexOf("---")
    if ($dividerIdx -ge 0) {
        $insertPos = $dividerIdx + 3
        $clText = $clText.Substring(0, $insertPos) + "`n" + $newSection + $clText.Substring($insertPos).TrimStart("`r", "`n")
    } else {
        $clText = $newSection + "`n" + $clText
    }
    [System.IO.File]::WriteAllText($changelogPath, $clText, $utf8NoBom)
    Write-Host "==> 已自动写入 CHANGELOG.md [v$CleanVer] 更新章节" -ForegroundColor Cyan
}

# 4. 同步生成前端内置版本更新日志 src/releaseNotes.ts
$nodeBin = if (Test-Path "E:\node\node.exe") { "E:\node\node.exe" } else { "node" }
& $nodeBin "scripts/sync-changelog-ts.mjs"
if ($LASTEXITCODE -ne 0) { throw "同步 src/releaseNotes.ts 失败" }

# 5. 提交全部变更、打标签并推送到 GitHub 自动触发云端构建 + Ed25519 签名发版
git add -A
$scopeTag = if ($WindowsOnly) { " [win-only]" } elseif ($MacOnly) { " [mac-only]" } elseif ($LinuxOnly) { " [linux-only]" } else { "" }
$commitMsg = if ($Message) { "chore(release): $Tag$scopeTag - $Message" } else { "chore(release): $Tag$scopeTag" }

$diff = git status --porcelain
if ($diff) {
    git commit -m $commitMsg
}

git tag -f $Tag
git push origin main
git push origin $Tag --force

Write-Host ""
Write-Host "✅ 已推送标签 $Tag 至 GitHub！" -ForegroundColor Green
Write-Host "GitHub Actions 正在云端自动构建安装包、签发含更新说明的 Ed25519 在线更新清单并发布正式 Release："
Write-Host "👉 https://github.com/17sho/MailDesk/actions" -ForegroundColor Yellow
