# Build desktop first. Uses a private profile and a hidden integration-test host.
[CmdletBinding()]
param(
    [string]$Cases = 'blank:8:1,static:8:1,open:2:1,settings:2:1,selection:2:1',
    [int]$IntervalMs = 2000
)
$ErrorActionPreference = 'Stop'
$env:ISLAND_PROBE_DIR = Join-Path ([IO.Path]::GetTempPath()) "island-lab-$PID-$(Get-Date -Format yyyyMMddHHmmss)"
$env:ISLAND_PROBE_CASES = $Cases
$dir = (New-Item -ItemType Directory -Path $env:ISLAND_PROBE_DIR).FullName
Write-Output $dir
$job = Start-Job -ArgumentList $dir,$IntervalMs -ScriptBlock {
    param($dir,$interval)
    $ErrorActionPreference = 'Stop'
    $events = Join-Path $dir 'events.csv'
    while (!(Test-Path -LiteralPath $events)) { Start-Sleep -Milliseconds 250 }
    $rootId = [int]((Get-Content $events -First 1) -split 'pid-')[1]
    $browser = Get-CimInstance Win32_Process -Filter "ParentProcessId=$rootId AND Name='msedgewebview2.exe'"
    $browserId = $browser.ProcessId
    $browser.ExecutablePath
    $nodes = Get-CimInstance Win32_Process -Filter "ParentProcessId=$browserId AND Name='msedgewebview2.exe'"
    $gpuId = ($nodes | Where-Object CommandLine -Match 'type=gpu-process').ProcessId
    if (!$gpuId) { throw 'GPU process missing' }
    while (Get-Process -Id $rootId -ErrorAction SilentlyContinue) {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $gpu = Get-Process -Id $gpuId -ErrorAction SilentlyContinue
        if (!$gpu) { break }
        $tree = Get-Process -Id (@($browserId) + @($nodes.ProcessId)) -ErrorAction SilentlyContinue
        $mem = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -Filter "Name LIKE 'pid[_]${gpuId}[_]%'"
        if ($mem) {
            [pscustomobject]@{
                ms = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
                dedicated = ($mem.DedicatedUsage | Measure-Object -Sum).Sum / 1MB
                shared = ($mem.SharedUsage | Measure-Object -Sum).Sum / 1MB
                gpuCpu = $gpu.CPU
                webCpu = ($tree.CPU | Measure-Object -Sum).Sum
                webPrivate = ($tree.PrivateMemorySize64 | Measure-Object -Sum).Sum / 1MB
                gpuPrivate = $gpu.PrivateMemorySize64 / 1MB
            } | Export-Csv -LiteralPath (Join-Path $dir 'memory.csv') -Append
        }
        Start-Sleep -Milliseconds ([Math]::Max(1, $interval - [int]$clock.ElapsedMilliseconds))
    }
}
Push-Location (Join-Path $PSScriptRoot '../desktop/src-tauri')
try {
    cargo test --test webview_gpu -- --ignored --nocapture
    if ($LASTEXITCODE) { throw 'Probe failed' }
    Wait-Job $job -Timeout 10 | Out-Null
    Receive-Job $job
    Get-Content (Join-Path $dir 'events.csv')
    if (!(Test-Path (Join-Path $dir 'memory.csv'))) { throw 'No GPU samples' }
} finally {
    Pop-Location
    Remove-Job $job -Force
    Remove-Item Env:ISLAND_PROBE_DIR,Env:ISLAND_PROBE_CASES
}
