# Сборка релиза нового лаунчера для star.mitsuki.cc (запускать на Windows).
#   powershell -ExecutionPolicy Bypass -File installer\package-windows.ps1 -Version 0.2.0
# Нужны: cargo, dotnet, zip. Приватный ключ подписи — STARDUST_SIGNING_SEED_HEX
# (без него скрипт подпишет тестовым ключом и честно предупредит).
# Телеметрия ОБТ запекается в бинари из env вызывающего (в git ключей нет):
#   STARDUST_HYPERDX_ENDPOINT=https://telemetry.qsx.ltd/v1/logs
#   STARDUST_HYPERDX_API_KEY=<ingestion key>
# Уровень по умолчанию для ОБТ — debug, окружение — obt (задаём ниже, если не заданы).
param(
  [Parameter(Mandatory = $true)][string]$Version,
  [string]$Out = "installer\out"
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $PSCommandPath)
Set-Location $root

# Телеметрия ОБТ: уровень debug по умолчанию (перекрывается env вызывающего);
# эндпоинт/ключ HDX приходят из env и запекаются в бинари при сборке cargo.
if (-not $env:STARDUST_TELEMETRY_LEVEL) { $env:STARDUST_TELEMETRY_LEVEL = 'debug' }
if (-not $env:STARDUST_HYPERDX_API_KEY) {
  Write-Warning "STARDUST_HYPERDX_API_KEY не задан: HDX-телеметрия в пакете будет выключена"
}

Write-Host "== 1/6 сборка ядра и GPUI =="
cargo build --release -p stardust-core -p stardust-gpui
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

Write-Host "== 2/6 сборка WinUI =="
# Телеметрия WinUI запекается MSBuild-пропами из env вызывающего (в git ключей нет);
# каждый проп добавляем только когда его env непуст.
$dotnetArgs = @("build", "clients\windows-winui\Stardust.sln", "-c", "Release", "-p:Platform=x64")
if ($env:STARDUST_RUSTRAK_DSN) { $dotnetArgs += "/p:SentryDsn=$env:STARDUST_RUSTRAK_DSN" }
elseif ($env:STARDUST_SENTRY_DSN) { $dotnetArgs += "/p:SentryDsn=$env:STARDUST_SENTRY_DSN" }
if ($env:STARDUST_TELEMETRY_LEVEL) { $dotnetArgs += "/p:SentryLevel=$env:STARDUST_TELEMETRY_LEVEL" }
if ($env:STARDUST_HYPERDX_ENDPOINT) { $dotnetArgs += "/p:TelemetryHyperDxEndpoint=$env:STARDUST_HYPERDX_ENDPOINT" }
if ($env:STARDUST_HYPERDX_API_KEY) { $dotnetArgs += "/p:TelemetryHyperDxApiKey=$env:STARDUST_HYPERDX_API_KEY" }
if ($env:STARDUST_TELEMETRY_BACKEND) { $dotnetArgs += "/p:TelemetryBackend=$env:STARDUST_TELEMETRY_BACKEND" }
dotnet @dotnetArgs
if ($LASTEXITCODE -ne 0) { throw "dotnet build failed" }

Write-Host "== 3/6 пакеты компонентов =="
$www = Join-Path $Out "www"
$stable = Join-Path $www "stable"
Remove-Item $www -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $stable -Force | Out-Null
function Zip-Hash([string]$stageDir, [string]$zipPath) {
  Compress-Archive -Path (Join-Path $stageDir '*') -DestinationPath $zipPath -Force
  (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
}
$hashes = @{}
# core
$stageCore = Join-Path $Out "stage-core"
New-Item -ItemType Directory $stageCore -Force | Out-Null
Copy-Item "target\release\stardust-core.exe" $stageCore -Force
$hashes.core = Zip-Hash $stageCore (Join-Path $stable "core.zip")
# winui (ядро внутри не едет — отдельным компонентом)
$stageWinui = Join-Path $Out "stage-winui"
New-Item -ItemType Directory $stageWinui -Force | Out-Null
$winui = "clients\windows-winui\StardustApp\bin\x64\Release\net8.0-windows10.0.19041.0\win-x64"
Copy-Item "$winui\*" $stageWinui -Recurse -Force
Remove-Item (Join-Path $stageWinui "stardust-core.exe") -Force -ErrorAction SilentlyContinue
$hashes.winui = Zip-Hash $stageWinui (Join-Path $stable "winui.zip")
# gpui
$stageGpui = Join-Path $Out "stage-gpui"
New-Item -ItemType Directory $stageGpui -Force | Out-Null
Copy-Item "target\release\stardust-gpui.exe" $stageGpui -Force
$hashes.gpui = Zip-Hash $stageGpui (Join-Path $stable "gpui.zip")

Write-Host "== 4/6 мигратор внутрь установщика =="
cargo build --release -p stardust-installer --bin stardust-migrate
if ($LASTEXITCODE -ne 0) { throw "migrator build failed" }
New-Item -ItemType Directory "installer\assets" -Force | Out-Null
Copy-Item "target\release\stardust-migrate.exe" "installer\assets\stardust-migrate.exe" -Force
cargo build --release -p stardust-installer --bin stardust-installer
if ($LASTEXITCODE -ne 0) { throw "installer build failed" }
# StarDust-Setup.exe теперь собирает стадия 6 (шелл архива с payload внутри);
# прямая копия установщика как setup больше не нужна.

Write-Host "== 5/6 подпись манифестов компонентов =="
cargo build --release -p stardust-installer --bin sign-manifest
if ($LASTEXITCODE -ne 0) { throw "signer build failed" }
if (-not $env:STARDUST_SIGNING_SEED_HEX) {
  Write-Warning "STARDUST_SIGNING_SEED_HEX не задан: манифесты подпишутся ТЕСТОВЫМ ключом"
}
$utf8NoBom = New-Object System.Text.UTF8Encoding $false
# Абсолютный путь обязателен: & "target\..." PowerShell трактует как модуль.
$signer = Join-Path $root "target\release\sign-manifest.exe"
foreach ($comp in @("core", "winui", "gpui")) {
  $manifest = [ordered]@{
    version = $Version
    channel = "stable"
    url = "https://star.mitsuki.cc/launcher/stable/$comp.zip"
    sha256 = $hashes[$comp]
    signature_hex = ""
    min_protocol = "1"
    rollout_percent = 100
    mandatory = $false
  }
  $unsigned = Join-Path $Out "manifest-$comp-unsigned.json"
  [System.IO.File]::WriteAllText($unsigned, ($manifest | ConvertTo-Json), $utf8NoBom)
  # stderr подписанта (предупреждение про тестовый ключ) при EAP=Stop рвёт
  # pipeline как NativeCommandError: на один вызов ставим Continue, провал
  # ловим проверкой пустоты ниже.
  $savedEap = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  $signed = (Get-Content $unsigned -Raw | & $signer 2>$null) -join "`n"
  $ErrorActionPreference = $savedEap
  if (-not $signed) { throw "sign-manifest не вернул манифест для $comp" }
  $dest = Join-Path $stable "$comp.json"
  [System.IO.File]::WriteAllText($dest, $signed.Trim() + "`n", $utf8NoBom)
  if (-not (Test-Path $dest) -or (Get-Item $dest).Length -eq 0) { throw "манифест $comp не записан" }
  Remove-Item $unsigned
}

Write-Host "== 6/6 payload и оболочка Setup =="
cargo build --release -p stardust-fs --bin pack-archive
if ($LASTEXITCODE -ne 0) { throw "pack-archive build failed" }
# GUI ещё не собирался стадиями выше — он нужен в payload модулем.
cargo build --release -p stardust-installer --bin stardust-gui
if ($LASTEXITCODE -ne 0) { throw "gui build failed" }
$payload = Join-Path $Out "payload"
Remove-Item $payload -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory (Join-Path $payload "modules") -Force | Out-Null
New-Item -ItemType Directory (Join-Path $payload "components") -Force | Out-Null
# Один файл установщика под двумя именами: SDAR дедупит по sha256 (один blob).
Copy-Item "target\release\stardust-installer.exe" (Join-Path $payload "modules\stardust-installer.exe") -Force
Copy-Item "target\release\stardust-installer.exe" (Join-Path $payload "modules\stardust-updater.exe") -Force
Copy-Item "target\release\stardust-gui.exe" (Join-Path $payload "modules\stardust-gui.exe") -Force
Copy-Item "target\release\stardust-migrate.exe" (Join-Path $payload "modules\stardust-migrate.exe") -Force
Copy-Item (Join-Path $stable "*") (Join-Path $payload "components") -Force
New-Item -ItemType Directory "tools" -Force | Out-Null
$packer = Join-Path $root "target\release\pack-archive.exe"
& $packer pack $payload "tools\payload.sdar"
if ($LASTEXITCODE -ne 0) { throw "pack-archive pack failed" }
Copy-Item "tools\payload.sdar" "installer\assets\payload.sdar" -Force
cargo build --release -p stardust-installer --bin stardust-archive
if ($LASTEXITCODE -ne 0) { throw "archive shell build failed" }
Copy-Item "target\release\stardust-archive.exe" (Join-Path $www "StarDust-Setup.exe") -Force
$setupSize = (Get-Item (Join-Path $www "StarDust-Setup.exe")).Length
Write-Host "StarDust-Setup.exe (архив с payload): $setupSize байт"
if ($setupSize -gt 80MB) { throw "StarDust-Setup.exe превышает 80 МБ ($setupSize байт)" }

Write-Host ""
Write-Host "Готово. Залить в R2:"
Get-ChildItem $www -Recurse -File | ForEach-Object { Write-Host "  $($_.FullName.Replace((Resolve-Path $www).Path,''))  $($_.Length) B" }
Write-Host "Установщик для тестеров: $www\StarDust-Setup.exe"
