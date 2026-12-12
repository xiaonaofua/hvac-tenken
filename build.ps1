# 点検報告アシスタント（hvac-tenken）をビルドする。
#
#   powershell -ExecutionPolicy Bypass -File build.ps1
#
# 必要なもの: Rust (stable, x86_64-pc-windows-msvc) と Visual Studio Build Tools (C++)
#
# dist\ にそのまま配布できる一式ができる:
#
#   dist\
#   ├─ hvac-tenken.exe   ダブルクリックで起動（画面）。rules と demo は exe に同梱済み
#   ├─ tenken-cli.exe    コマンド版（自己診断・CSV/PDF 出力）
#   ├─ rules\            点検項目・定型文・周期（書き換えると exe 同梱分より優先される）
#   └─ README.md         使い方
#
# 実行すると exe の隣に data\（tenken.db・録音）が作られる。

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "[1/3] テストを実行しています..." -ForegroundColor Cyan
cargo test --release
if ($LASTEXITCODE -ne 0) { throw "テストが失敗しました。ビルドを中止します。" }

Write-Host "[2/3] exe をビルドしています..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "ビルドに失敗しました。" }

Write-Host "[3/3] 配布物をまとめています..." -ForegroundColor Cyan
if (Test-Path dist) { Remove-Item dist -Recurse -Force }
New-Item -ItemType Directory dist | Out-Null
Copy-Item target\release\hvac-tenken.exe dist\hvac-tenken.exe -Force
Copy-Item target\release\tenken-cli.exe  dist\tenken-cli.exe  -Force
Copy-Item rules dist\rules -Recurse -Force
Copy-Item README.md dist\README.md -Force

$size = [math]::Round((Get-Item dist\hvac-tenken.exe).Length / 1MB, 1)
Write-Host ""
Write-Host "完了: dist\hvac-tenken.exe ($size MB)" -ForegroundColor Green
Write-Host "  動作確認: dist\hvac-tenken.exe --selftest"
