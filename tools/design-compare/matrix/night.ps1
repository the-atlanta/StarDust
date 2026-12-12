# Ночной прогон пар «оригинал против GPUI»: идёт, пока не нажать Ctrl+C.
#   powershell -ExecutionPolicy Bypass -File tools\design-compare\matrix\night.ps1
# Страница: http://<адрес компьютера>:8765. Остановить - Ctrl+C.
param([int]$Lanes = 12, [long]$Limit = 0, [string]$Features = "scroll,hover,down,click,spin", [string]$Out = "out/matrix/night")
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$bin = "$root\out\night-bin"
$launcher = Resolve-Path "$root\..\..\old_source\launcher"

# Оригинал отдаётся двумя статическими серверами: 1422 с перемонтированием, 1421 для отчёта.
# Проверяются перед каждым запуском прогона: чужие или упавшие серверы поднимаются заново.
$servers = [System.Collections.ArrayList]@()
function Start-Servers {
    foreach ($s in @(@(1421, "dist"), @(1422, "dist-remount"))) {
        if (-not (Get-NetTCPConnection -LocalPort $s[0] -State Listen -ErrorAction SilentlyContinue)) {
            $p = Start-Process node -ArgumentList "node_modules/vite/bin/vite.js preview --outDir `"$root\out\$($s[1])`" --port $($s[0]) --strictPort" -WorkingDirectory $launcher -WindowStyle Hidden -PassThru
            [void]$servers.Add($p)
            Start-Sleep -Seconds 4
        }
    }
}
$busy = Get-NetTCPConnection -LocalPort 8765 -State Listen -ErrorAction SilentlyContinue
if ($busy) { throw "Порт 8765 занят процессом $($busy.OwningProcess): закройте старую страницу прогона." }
# Комп не должен засыпать и гасить экран, пока идёт прогон.
Add-Type -Name Power -Namespace Night -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint flags);'
[Night.Power]::SetThreadExecutionState([uint32]2147483651) | Out-Null

$skins = ("nikki", "Lostiii0_0", "Zeragorn", "rofl", "drugbee" | ForEach-Object { "$root\out\skins\$_.png" }) -join ","
try {
    # Потребление за ночь (раз в 10 с) - в memory.csv рядом с результатами.
    New-Item -ItemType Directory -Force "$root\$Out" | Out-Null
    $watch = Start-Process powershell -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\memwatch.ps1`" -Csv `"$root\$Out\memory.csv`"" -WindowStyle Hidden -PassThru
    # Упавший прогон (код 3 или сбой) запускается снова и продолжает с того же места.
    while ($true) {
        Start-Servers
        $run = @("matrix/run.mjs", "--judge", "$root\gpujudge\target\release\gpujudge.exe", "--gpui", "$bin\night-gpui.exe",
            "--url", "http://localhost:1422/", "--lanes", $Lanes, "--skins", $skins,
            "--host", "0.0.0.0", "--python", "$bin\venv\Scripts\python.exe", "--out", $Out, "--features", $Features)
        if ($Limit -gt 0) { $run += @("--limit", $Limit) }
        & node @run
        if ($LASTEXITCODE -eq 0) { break }
        Write-Host "прогон прервался (код $LASTEXITCODE), перезапуск через 20 с"
        Start-Sleep -Seconds 20
    }
}
finally {
    # Ctrl+C: итоговый отчёт по всему, что успели снять. Второй Ctrl+C - без отчёта.
    if ($Limit -eq 0 -and (Test-Path "$root\$Out\results.jsonl")) {
        Write-Host "Собираю отчёт, это несколько минут..."
        Start-Servers
        $env:PYTHONIOENCODING = "utf-8"
        & "$bin\venv\Scripts\python.exe" matrix/report.py $Out "$bin\night-gpui.exe"
    }
    if ($watch) { Stop-Process -Id $watch.Id -ErrorAction SilentlyContinue }
    [Night.Power]::SetThreadExecutionState([uint32]2147483648) | Out-Null
    $servers | ForEach-Object { Stop-Process -Id $_.Id -ErrorAction SilentlyContinue }
}
Write-Host "Готово. Результаты: $root\$Out"
