$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$rel = Join-Path $root "src-tauri\target\release\popx.exe"
if (-not (Test-Path $rel)) { throw "release exe missing: run npm run tauri build first" }
$out = Join-Path $root "dist-portable"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Path $out | Out-Null
Copy-Item $rel $out
Copy-Item (Join-Path $root "README.md") $out
Copy-Item (Join-Path $root "examples\sample-extension") $out -Recurse
$version = (Get-Item $rel).VersionInfo.FileVersion
if (-not $version) { $version = "0.1.0" }
$zip = Join-Path $root ("popx-" + $version + "-portable.zip")
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path (Join-Path $out "*") -DestinationPath $zip
Write-Host ("portable package: " + $zip)
Write-Host ("size: " + [math]::Round((Get-Item $zip).Length / 1MB, 2) + " MB")