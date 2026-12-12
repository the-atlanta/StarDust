# Приватная память и CPU участников прогона: замер каждые 0,5 с,
# строка в файл каждые 10 с (средняя и пиковая память, сумма CPU-секунд).
param([Parameter(Mandatory)][string]$Csv)
if (-not (Test-Path $Csv)) { "time,process,count,private_mb_avg,private_mb_max,cpu_s" | Out-File $Csv -Encoding utf8 }
while ($true) {
    $seen = @{}
    $until = (Get-Date).AddSeconds(10)
    while ((Get-Date) -lt $until) {
        Get-Process night-gpui, msedge, gpujudge, node -ErrorAction SilentlyContinue | Group-Object ProcessName | ForEach-Object {
            $mb = ($_.Group | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB
            if (-not $seen[$_.Name]) { $seen[$_.Name] = @{ sum = 0.0; n = 0; max = 0.0; count = 0; cpu = 0.0 } }
            $s = $seen[$_.Name]
            $s.sum += $mb; $s.n++; $s.count = $_.Count
            if ($mb -gt $s.max) { $s.max = $mb }
            $s.cpu = ($_.Group | Measure-Object CPU -Sum).Sum
        }
        Start-Sleep -Milliseconds 500
    }
    $now = Get-Date -Format "yyyy-MM-dd HH:mm:ss"
    $seen.GetEnumerator() | ForEach-Object {
        "{0},{1},{2},{3},{4},{5}" -f $now, $_.Key, $_.Value.count, [int]($_.Value.sum / $_.Value.n), [int]$_.Value.max, [int]$_.Value.cpu
    } | Out-File $Csv -Encoding utf8 -Append
}
