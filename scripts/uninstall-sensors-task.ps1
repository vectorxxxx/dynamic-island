[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
if (![Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    [Console]::Error.WriteLine('请打开管理员 PowerShell，运行 pwsh -File .\scripts\uninstall-sensors-task.ps1')
    exit 1
}
$dest = 'C:\Program Files\DynamicIsland\Sensors'
function Assert-NoLinks($path, $recurse) {
    $item = Get-Item -LiteralPath $path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "拒绝删除链接 $path" }
    if ($recurse -and $item.PSIsContainer) {
        Get-ChildItem -LiteralPath $path -Force | ForEach-Object { Assert-NoLinks $_.FullName $true }
    }
}
if (Test-Path -LiteralPath $dest) {
    Assert-NoLinks 'C:\Program Files\DynamicIsland' $false
    Assert-NoLinks $dest $true
    if (!(Test-Path -LiteralPath "$dest\island-sensors.exe" -PathType Leaf)) { throw '未识别采集器目录，拒绝删除' }
}
$task = Get-ScheduledTask -TaskPath '\DynamicIsland\' -TaskName 'HardwareSensors' -ErrorAction SilentlyContinue
if ($task) {
    Stop-ScheduledTask -InputObject $task
    Unregister-ScheduledTask -InputObject $task -Confirm:$false
}
Get-Process -Name island-sensors -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq "$dest\island-sensors.exe" } | ForEach-Object {
        Stop-Process -InputObject $_ -Force
        if (!$_.WaitForExit(10000)) { throw '等待采集器退出超时' }
    }
if (Test-Path -LiteralPath $dest) { Remove-Item -LiteralPath $dest -Recurse -Force }
Write-Output '已移除温度采集任务和受保护部署目录，未改动 PawnIO。'
