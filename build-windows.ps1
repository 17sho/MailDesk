param(
    [ValidateSet("test", "dev", "release")]
    [string]$Mode = "release"
)

$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$ToolchainRoot = "e:\email\.toolchain"
$Sysroot = "$ToolchainRoot\gnu-sysroot"
$MinGWBin = "$ToolchainRoot\w64devkit\bin"

New-Item -ItemType Directory -Force -Path "$ToolchainRoot\tmp", "$ToolchainRoot\localappdata" | Out-Null
$env:CARGO_HOME = "$ToolchainRoot\cargo-home"
$env:LOCALAPPDATA = "$ToolchainRoot\localappdata"
$env:RUSTC = "$Sysroot\bin\rustc.exe"
$env:RUSTDOC = "$Sysroot\bin\rustdoc.exe"
$env:TEMP = "$ToolchainRoot\tmp"
$env:TMP = "$ToolchainRoot\tmp"
$env:PATH = "$Sysroot\bin;E:\node;$env:PATH;$MinGWBin"

Set-Location $ProjectRoot

switch ($Mode) {
    "test" {
        Set-Location "$ProjectRoot\src-tauri"
        & "$Sysroot\bin\cargo.exe" test --lib
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
    "dev" {
        cmd.exe /c "E:\node\npm.cmd run tauri dev"
    }
    "release" {
        cmd.exe /c "E:\node\npm.cmd run build"
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        Set-Location "$ProjectRoot\src-tauri"
        cmd.exe /c "`"$Sysroot\bin\cargo.exe`" build --release --features tauri/custom-protocol"
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        $PkgVer = (& "E:\node\node.exe" -p "require('$($ProjectRoot -replace '\\','/')/package.json').version").Trim()
        $RelDir = "$ProjectRoot\release-artifacts"
        $PortableDir = "$RelDir\MailDesk-v1.0.0-windows-x64"
        New-Item -ItemType Directory -Force -Path $PortableDir | Out-Null

        Get-Process -Name "MailDesk", "maildesk" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 350

        Copy-Item "target\release\maildesk.exe" "$PortableDir\MailDesk.exe" -Force
        $WvDll = Get-ChildItem "$ToolchainRoot\cargo-home\registry\src\*\webview2-com-sys-*\x64\WebView2Loader.dll" | Select-Object -First 1
        if ($WvDll) {
            Copy-Item $WvDll.FullName "$PortableDir\WebView2Loader.dll" -Force
            Copy-Item $WvDll.FullName "target\release\WebView2Loader.dll" -Force
        }
        Copy-Item "$ProjectRoot\README.md" "$PortableDir\README.md" -Force

        $ZipPath = "$RelDir\MailDesk-v$PkgVer-windows-x64-portable.zip"
        $SevenZPath = "$RelDir\MailDesk-v$PkgVer-windows-x64-portable.7z"
        $SfxExePath = "$RelDir\MailDesk-v$PkgVer-windows-x64-singlefile-sfx.exe"
        Remove-Item -Force -ErrorAction SilentlyContinue $ZipPath, $SevenZPath, $SfxExePath

        $CleanFiles = @("$PortableDir\MailDesk.exe", "$PortableDir\WebView2Loader.dll", "$PortableDir\README.md")
        if (Test-Path "D:\7-Zip\7z.exe") {
            & "D:\7-Zip\7z.exe" a -tzip -mx=9 $ZipPath $CleanFiles | Out-Null
            & "D:\7-Zip\7z.exe" a -t7z -mx=9 $SevenZPath $CleanFiles | Out-Null
            if (Test-Path "D:\7-Zip\7z.sfx") {
                cmd.exe /c "copy /b `"D:\7-Zip\7z.sfx`" + `"$SevenZPath`" `"$SfxExePath`" >nul"
            }
        } else {
            Compress-Archive -Path $CleanFiles -DestinationPath $ZipPath -CompressionLevel Optimal
        }
        Write-Host "构建完成，产物输出于: $RelDir" -ForegroundColor Green
    }
}
