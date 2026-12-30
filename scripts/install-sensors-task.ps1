[CmdletBinding()]
param(
    [string]$SourceDir = (Join-Path $PSScriptRoot '../desktop/sensors/bin/published'),
    [switch]$StartNow
)
$ErrorActionPreference = 'Stop'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (![Security.Principal.WindowsPrincipal]::new($identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    [Console]::Error.WriteLine('请用当前用户打开管理员 PowerShell，运行 pwsh -File .\scripts\install-sensors-task.ps1 -StartNow')
    exit 1
}
$sid = $identity.User.Value
$parent = 'C:\Program Files\DynamicIsland'
$dest = Join-Path $parent 'Sensors'

$runtime = 'C:\Program Files\dotnet'
if (!(Test-Path "$runtime\shared\Microsoft.NETCore.App\10.*\coreclr.dll")) { throw '受保护目录缺少 .NET 10 运行时' }
$source = Get-Item -LiteralPath $SourceDir -Force
foreach ($file in 'island-sensors.exe','island-sensors.dll','island-sensors.runtimeconfig.json','island-sensors.deps.json') {
    if (!(Test-Path -LiteralPath (Join-Path $source.FullName $file) -PathType Leaf)) { throw "缺少 $file" }
}
function Assert-NoLinks($item) {
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "拒绝使用链接 $($item.FullName)" }
    if ($item.PSIsContainer) { Get-ChildItem -LiteralPath $item.FullName -Force | ForEach-Object { Assert-NoLinks $_ } }
}
Assert-NoLinks $source
& "$env:SystemRoot\System32\sc.exe" query PawnIO
if ($LASTEXITCODE) { Write-Warning '无法查询 PawnIO，请自行确认驱动状态。脚本不会更改驱动。' }

# Reject writable or redirected parents and never overlay an existing DLL tree.
if (!(Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent | Out-Null }
function Assert-Protected($path) {
    $item = Get-Item -LiteralPath $path -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "拒绝链接 $path" }
    $acl = Get-Acl -LiteralPath $path
    $trusted = @('S-1-5-18','S-1-5-32-544')
    if ($path -eq $parent) {
        # TrustedInstaller owns inherited Program Files entries.
        $trusted += 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464'
    }
    if ($acl.GetOwner([Security.Principal.SecurityIdentifier]).Value -notin $trusted) { throw "不安全的所有者 $path" }
    foreach ($rule in $acl.GetAccessRules($true,$true,[Security.Principal.SecurityIdentifier])) {
        if ($rule.AccessControlType -eq 'Allow' -and $rule.IdentityReference.Value -notin $trusted -and
            ([int]$rule.FileSystemRights -band 0xD0156) -and !($rule.PropagationFlags -band [Security.AccessControl.PropagationFlags]::InheritOnly)) {
            throw "检测到非管理员写权限 $path"
        }
    }
}
Assert-Protected $parent
if (Test-Path -LiteralPath $dest) { throw '目标目录已存在，请先核对并卸载旧版采集器。' }
New-Item -ItemType Directory -Path $dest | Out-Null
$acl = [Security.AccessControl.DirectorySecurity]::new()
$acl.SetSecurityDescriptorSddlForm("O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;$sid)")
Set-Acl -LiteralPath $dest -AclObject $acl
Assert-Protected $dest
# Only install a trusted, locally verified release. Do not preserve source ACLs.
Get-ChildItem -LiteralPath $source.FullName -Force | Copy-Item -Destination $dest -Recurse
Get-ChildItem -LiteralPath $dest -Force -Recurse | ForEach-Object { Assert-Protected $_.FullName }

# Hidden task metadata alone does not hide a console. Wait for the child to enforce IgnoreNew.
$launch = @'
Get-ChildItem Env: | Where-Object Name -Match '^(DOTNET_|CORECLR_|COR_|COMPlus_)' | ForEach-Object { Remove-Item -LiteralPath ("Env:" + $_.Name) }
$env:DOTNET_ROOT = 'C:\Program Files\dotnet'
$env:DOTNET_ROOT_X64 = $env:DOTNET_ROOT
$env:Path = "$env:SystemRoot\System32;$env:SystemRoot"
$p = Start-Process -FilePath 'C:\Program Files\DynamicIsland\Sensors\island-sensors.exe' -ArgumentList '--pipe --allow-sid USER_SID' -WindowStyle Hidden -Wait -PassThru
exit $p.ExitCode
'@
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($launch.Replace('USER_SID',$sid)))
$service = New-Object -ComObject Schedule.Service
$service.Connect()
# Read/execute only for the filtered user token. Local policy may still block schtasks /Run.
$security = "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;$sid)"
try { $folder = $service.GetFolder('\DynamicIsland') }
catch { $folder = $service.GetFolder('\').CreateFolder('DynamicIsland',$security) }
$task = $service.NewTask(0)
$task.Principal.UserId = $sid
$task.Principal.LogonType = 3 # InteractiveToken
$task.Principal.RunLevel = 1 # Highest
$task.Settings.MultipleInstances = 2 # IgnoreNew
$task.Settings.AllowDemandStart = $true
$task.Settings.DisallowStartIfOnBatteries = $false
$task.Settings.StopIfGoingOnBatteries = $false
$task.Settings.Hidden = $true
$task.Settings.ExecutionTimeLimit = 'PT0S'
$action = $task.Actions.Create(0)
$action.Path = "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
$action.WorkingDirectory = $dest
$action.Arguments = "-NoProfile -NonInteractive -WindowStyle Hidden -EncodedCommand $encoded"
# TASK_CREATE | TASK_DONT_ADD_PRINCIPAL_ACE
$registered = $folder.RegisterTaskDefinition('HardwareSensors',$task,0x12,$sid,$null,3,$security)
Write-Output "已注册 $($registered.Path)，请在普通终端验证 schtasks /Run /TN \DynamicIsland\HardwareSensors"
if ($StartNow) { $registered.Run($null) | Out-Null }

