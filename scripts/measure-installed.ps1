# Read-only sampler for the installed NSIS client. Run in PowerShell 7.
# CPU is normalized by logical processor count. Sensors are listed separately.
[CmdletBinding()]
param(
    [ValidateRange(1, 3600)][int]$Seconds = 60,
    [ValidateRange(0, 100)][double]$MaxCpu = 100,
    [double]$MaxPrivateMiB = [double]::PositiveInfinity,
    [string]$OutFile,
    [string]$GpuOutFile
)
$ErrorActionPreference = 'Stop'
$app = Get-Process -Name dynamic-island |
    Where-Object Path -eq "$env:LOCALAPPDATA\Dynamic Island\dynamic-island.exe"
if (@($app).Count -ne 1) { throw 'Expected one installed island' }

function Get-IslandRoles([int]$RootId) {
    $nodes = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR Name='island-sensors.exe'"
    $browser = ($nodes | Where-Object ParentProcessId -eq $RootId).ProcessId
    if (!$browser) { throw 'WebView2 missing' }
    $map = @{ $RootId = 'app' }
    foreach ($node in $nodes) {
        $id = [int]$node.ProcessId
        if ($node.Name -eq 'island-sensors.exe') { $map[$id] = 'sensor'; continue }
        if ($id -in $browser) { $map[$id] = 'browser'; continue }
        if ($node.ParentProcessId -notin $browser) { continue }
        $map[$id] = [regex]::Match($node.CommandLine, '--type=([\w-]+)').Groups[1].Value
        if ($node.CommandLine -match '--utility-sub-type=(\w+)') { $map[$id] = $Matches[1] }
    }
    return $map
}

$roles = Get-IslandRoles $app.Id
$ids = [int[]]$roles.Keys
$cores = (Get-CimInstance Win32_ComputerSystem).NumberOfLogicalProcessors
# Slow WMI counters are sampled in a separate job so CPU snapshots stay at 1 Hz.
$gpuJob = $null
if ($GpuOutFile) {
    $gpu = @($ids | Where-Object { $roles[$_] -eq 'gpu-process' })
    if ($gpu.Count -ne 1) { throw 'Expected one WebView2 GPU process' }
    $tree = $ids | Where-Object { $roles[$_] -ne 'sensor' }
    $gpuJob = Start-Job -ArgumentList $gpu[0], ($tree -join ','), $Seconds -ScriptBlock {
        param($gpuId, $processIds, $duration)
        $ErrorActionPreference = 'Stop'
        $members = $processIds.Split(',')
        $filter = ($members | ForEach-Object { "IDProcess=$_" }) -join ' OR '
        $clock = [Diagnostics.Stopwatch]::StartNew()
        for ($i = 0; $i -lt $duration; $i += 10) {
            $delay = 1000 * $i - $clock.ElapsedMilliseconds
            if ($delay -gt 0) { Start-Sleep -Milliseconds $delay }
            $ws = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter $filter
            $eng = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine `
                -Filter "Name LIKE 'pid[_]${gpuId}[_]%3D'"
            $mem = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory |
                Where-Object Name -like "pid_${gpuId}_*"
            if ($ws.Count -ne $members.Count -or !$eng -or !$mem) { throw 'Incomplete GPU or process counters' }
            [pscustomobject]@{
                t = $clock.Elapsed.TotalSeconds
                count = $ws.Count
                ws = ($ws.WorkingSetPrivate | Measure-Object -Sum).Sum / 1MB
                gpu = ($eng.UtilizationPercentage | Measure-Object -Maximum).Maximum
                dedicated = ($mem.DedicatedUsage | Measure-Object -Sum).Sum / 1MB
                shared = ($mem.SharedUsage | Measure-Object -Sum).Sum / 1MB
            }
        }
    }
}
try {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $rows = for ($i = 0; $i -le $Seconds; $i++) {
        $delay = 1000 * $i - $watch.ElapsedMilliseconds
        if ($delay -gt 0) { Start-Sleep -Milliseconds $delay }
        foreach ($p in (Get-Process -Id $ids | Sort-Object Id)) {
            [pscustomobject]@{
                t = $watch.Elapsed.TotalSeconds
                id = $p.Id
                role = $roles[$p.Id]
                cpu = $p.CPU
                private = $p.PrivateMemorySize64 / 1MB
                ws = $p.WorkingSet64 / 1MB
                handles = $p.HandleCount
                threads = $p.Threads.Count
            }
        }
    }
    if (Compare-Object $ids ([int[]](Get-IslandRoles $app.Id).Keys)) {
        throw 'Process tree changed during sampling. Repeat the run.'
    }
    if ($OutFile) { $rows | Export-Csv -LiteralPath $OutFile -NoClobber }

    if ($gpuJob) {
        $samples = Receive-Job $gpuJob -Wait -ErrorAction Stop |
            Select-Object t, count, ws, gpu, dedicated, shared
        $samples | Export-Csv -LiteralPath $GpuOutFile -NoClobber
        foreach ($key in 'ws', 'gpu', 'dedicated', 'shared') {
            $values = $samples.$key | Measure-Object -Average -Maximum -Minimum
            "{0} n={1} avg={2:F3} min={3:F3} max={4:F3}" -f $key, $values.Count, $values.Average, $values.Minimum, $values.Maximum
        }
    }
} finally {
    if ($gpuJob) { Remove-Job $gpuJob -Force }
}
$total = 0
$mem = 0
$summary = foreach ($g in $rows | Group-Object id) {
    $a = $g.Group[0]
    $b = $g.Group[-1]
    $cpu = 100 * ($b.cpu - $a.cpu) / ($b.t - $a.t) / $cores
    $m = ($g.Group.private | Measure-Object -Average).Average
    if ($a.role -ne 'sensor') { $total += $cpu; $mem += $m }
    [pscustomobject]@{
        role = $a.role
        id = $a.id
        cpuPct = [math]::Round($cpu, 3)
        privateMiB = [math]::Round($m, 2)
        changeMiB = [math]::Round($b.private - $a.private, 2)
    }
}
# Compare consecutive snapshots in PID order and use actual elapsed time.
$samples = for ($i = 1; $i -le $Seconds; $i++) {
    $sum = 0
    for ($j = 0; $j -lt $ids.Count; $j++) {
        $x = $rows[($i - 1) * $ids.Count + $j]
        $y = $rows[$i * $ids.Count + $j]
        if ($x.id -ne $y.id -or $y.cpu -lt $x.cpu -or $y.t -le $x.t) { throw 'Invalid CPU interval' }
        if ($x.role -ne 'sensor') { $sum += 100 * ($y.cpu - $x.cpu) / ($y.t - $x.t) / $cores }
    }
    $sum
}
$p95 = ($samples | Sort-Object)[[int][math]::Ceiling(0.95 * $Seconds) - 1]
$summary | Sort-Object cpuPct -Descending | Format-Table
"App + WebView2 ($cores logical CPUs) avg CPU {0:F3}% P95 {2:F3}% private {1:F2} MiB" -f $total, $mem, $p95
if ($total -gt $MaxCpu -or $mem -gt $MaxPrivateMiB) { throw 'Sample exceeded supplied budget' }
