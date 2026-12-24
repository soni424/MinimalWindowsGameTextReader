# Samples CPU, memory, threads and GPU memory of a process and all its children.
# Usage: measure.ps1 -Id 1234 [-Seconds 20]   -> one JSON line
param([Parameter(Mandatory)][int]$Id, [int]$Seconds = 20)
$ErrorActionPreference = 'Stop'
function Tree([int]$root) {
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
    $found = [System.Collections.Generic.HashSet[int]]::new(); [void]$found.Add($root); $added = $true
    while ($added) { $added = $false; foreach ($p in $all) { if ($found.Contains([int]$p.ParentProcessId) -and $found.Add([int]$p.ProcessId)) { $added = $true } } }
    $found
}
function Snap($ids) {
    $r = @{ ws = 0; pb = 0; cpu = 0; threads = 0; handles = 0; n = 0; switches = 0 }
    foreach ($i in $ids) { $p = Get-Process -Id $i -ErrorAction SilentlyContinue; if ($p) { $r.n++; $r.ws += $p.WorkingSet64; $r.pb += $p.PrivateMemorySize64; $r.cpu += $p.TotalProcessorTime.TotalMilliseconds; $r.threads += $p.Threads.Count; $r.handles += $p.HandleCount } }
    $r
}
$ids = Tree $Id; $a = Snap $ids; $clock = [Diagnostics.Stopwatch]::StartNew(); Start-Sleep -Seconds $Seconds; $ms = $clock.Elapsed.TotalMilliseconds; $b = Snap $ids
$gpu = 0; try { $gpu = ((Get-Counter '\GPU Process Memory(*)\Dedicated Usage' -ErrorAction Stop).CounterSamples | Where-Object { $s = $_.InstanceName; $ids | Where-Object { $s -like "pid_$($_)_*" } } | Measure-Object CookedValue -Sum).Sum } catch {}
[pscustomobject]@{ processes = $b.n; workingSetMB = [math]::Round($b.ws / 1MB, 1); privateMB = [math]::Round($b.pb / 1MB, 1); threads = $b.threads; handles = $b.handles; cpuPercentOfOneCore = [math]::Round(($b.cpu - $a.cpu) / $ms * 100, 2); gpuDedicatedMB = [math]::Round($gpu / 1MB, 1); seconds = [math]::Round($ms / 1000, 1) } | ConvertTo-Json -Compress
