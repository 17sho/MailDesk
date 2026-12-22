param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$Message = "",
    [switch]$WindowsOnly
)

$ErrorActionPreference = "Stop"
$CleanVer = $Version.Trim().TrimStart("v", "V")
if ($CleanVer -notmatch "^\d+\.\d+\.\d+$") {
    throw "版本号格式无效: '$Version'（示例: 1.2.1）"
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

# 3. 提交变更、打标签并推送到 GitHub 自动触发双端构建 + Ed25519 签名发版
git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml
$scopeTag = if ($WindowsOnly) { " [win-only]" } else { "" }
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
Write-Host "GitHub Actions 正在云端自动构建 Windows + macOS (arm64 / x64 / universal) 安装包、签发 Ed25519 在线更新清单并发布正式 Release："
Write-Host "👉 https://github.com/17sho/MailDesk/actions" -ForegroundColor Yellow
