# Сборка релиза нового лаунчера для star.mitsuki.cc (запускать на Windows).
#   powershell -ExecutionPolicy Bypass -File installer\package-windows.ps1 -Version 0.2.0
# Нужны: cargo, dotnet, zip. Приватный ключ подписи — STARDUST_SIGNING_SEED_HEX
# (без него скрипт подпишет тестовым ключом и честно предупредит).
param(
  [Parameter(Mandatory = $true)][string]$Version,
  [string]$Out = "installer\out"
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSCommandPath)
Set-Location $root

Write-Host "== 1/5 сборка ядра и GPUI =="
cargo build --release -p stardust-core -p stardust-gpui
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

Write-Host "== 2/5 сборка WinUI =="
dotnet build clients\windows-winui\Stardust.sln -c Release -p:Platform=x64
if ($LASTEXITCODE -ne 0) { throw "dotnet build failed" }

Write-Host "== 3/5 пакет клиента =="
$stage = Join-Path $Out "client"
$www = Join-Path $Out "www"
Remove-Item $stage, $www -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $stage, $www | Out-Null
$winui = "clients\windows-winui\StardustApp\bin\x64\Release\net8.0-windows10.0.19041.0\win-x64"
Copy-Item "$winui\*" $stage -Recurse -Force
# Ядро едет внутри установщика, отдельным файлом в пакете не нужно.
$zip = Join-Path $www "client.zip"
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -Force
$sha = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()

Write-Host "== 4/5 мигратор внутрь установщика =="
cargo build --release -p stardust-installer --bin stardust-migrate
if ($LASTEXITCODE -ne 0) { throw "migrator build failed" }
New-Item -ItemType Directory "installer\assets" -Force | Out-Null
Copy-Item "target\release\stardust-migrate.exe" "installer\assets\stardust-migrate.exe" -Force
cargo build --release -p stardust-installer --bin stardust-installer
if ($LASTEXITCODE -ne 0) { throw "installer build failed" }
Copy-Item "target\release\stardust-installer.exe" $www -Force

Write-Host "== 5/5 подпись манифеста =="
$manifest = [ordered]@{
  version = $Version
  channel = "stable"
  url = "https://star.mitsuki.cc/launcher/stable/client.zip"
  sha256 = $sha
  signature_hex = ""
  min_protocol = "1"
  rollout_percent = 100
  mandatory = $false
}
$unsigned = Join-Path $Out "manifest-unsigned.json"
$manifest | ConvertTo-Json | Set-Content $unsigned -Encoding utf8
Get-Content $unsigned -Raw | & "target\release\sign-manifest.exe" | Set-Content (Join-Path $www "windows.json") -Encoding utf8
Remove-Item $unsigned

Write-Host ""
Write-Host "Готово. Залить в R2 (star.mitsuki.cc/launcher/stable/):"
Get-ChildItem $www | ForEach-Object { Write-Host "  $($_.Name)  $($_.Length) B" }
Write-Host "Установщик для тестеров: $www\stardust-installer.exe"
