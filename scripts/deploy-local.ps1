[CmdletBinding()]
param(
    [string]$TargetDir = (Join-Path $env:LOCALAPPDATA 'DynamicIsland-Dev'),
    [switch]$SkipBuild,
    [switch]$NoRestart,
    [switch]$SkipSidecar
)
$ErrorActionPreference = 'Stop'
$desktop = Resolve-Path (Join-Path $PSScriptRoot '../desktop')
$release = Join-Path $desktop 'target/release'
$TargetDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetDir)
if ([IO.Path]::TrimEndingDirectorySeparator($TargetDir) -eq $release) { throw '不能部署到构建目录' }

if (!$SkipBuild) {
    Push-Location $desktop
    try {
        if (!$env:CARGO_HOME) { $env:CARGO_HOME = [Environment]::GetEnvironmentVariable('CARGO_HOME','User') }
        if (!$env:RUSTUP_HOME) { $env:RUSTUP_HOME = [Environment]::GetEnvironmentVariable('RUSTUP_HOME','User') }
        if ($env:CARGO_HOME) { $env:Path = "$env:CARGO_HOME\bin;$env:Path" }
        $env:CARGO_TARGET_DIR = Join-Path $desktop 'target'
        pnpm build
        if ($LASTEXITCODE) { throw '前端构建失败' }
        if (!$SkipSidecar) {
            node scripts/prepare-sidecar.mjs
            if ($LASTEXITCODE) { throw 'CLI 构建失败' }
        }
        node scripts/prepare-sensors.mjs
        if ($LASTEXITCODE) { throw '温度采集器构建失败' }
        cargo build --release -p dynamic-island --features tauri/custom-protocol
        if ($LASTEXITCODE) { throw '主程序构建失败' }
    } finally { Pop-Location }
}

$names = @('dynamic-island.exe', 'island-spectrum.exe')
if (!$SkipSidecar) { $names += 'island-cli.exe' }
$hashes = @{}
foreach ($name in $names) {
    $source = Get-Item -LiteralPath (Join-Path $release $name)
    if (!$source.Length) { throw "空产物 $name" }
    $hashes[$name] = (Get-FileHash -LiteralPath $source.FullName -Algorithm SHA256).Hash
}
[IO.Directory]::CreateDirectory($TargetDir) | Out-Null
$published = Join-Path $desktop 'sensors/bin/published'
$sensors = Join-Path $TargetDir 'sensors'
if (!(Test-Path -LiteralPath (Join-Path $published 'island-sensors.exe') -PathType Leaf)) { throw '缺少采集器发布产物' }
[IO.Directory]::CreateDirectory($sensors) | Out-Null
if ((Get-Item -LiteralPath $sensors).LinkType) { throw '拒绝部署到链接目录' }
Get-ChildItem -LiteralPath $published | Copy-Item -Destination $sensors -Recurse -Force
$paths = @(foreach ($name in $names) { Join-Path $TargetDir $name })
foreach ($path in $paths) {
    foreach ($file in @($path, "$path.bak")) {
        if (Test-Path -LiteralPath $file) {
            $item = Get-Item -LiteralPath $file -Force
            if ($item.PSIsContainer -or $item.LinkType -or $item.IsReadOnly) { throw "无法安全覆盖 $file" }
        }
    }
}
Get-Process -Name ($names -replace '\.exe$','') -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -in $paths } | ForEach-Object {
        Stop-Process -InputObject $_ -Force
        if (!$_.WaitForExit(10000)) { throw "等待进程退出超时 $($_.Id)" }
    }
$changed = $false
foreach ($path in $paths) {
    if (!(Test-Path -LiteralPath $path)) { continue }
    for ($attempt = 0; ; $attempt++) {
        try {
            [IO.File]::Open($path, 'Open', 'ReadWrite', 'None').Dispose()
            break
        } catch [IO.IOException] {
            if ($attempt -ge 50) { throw }
            Start-Sleep -Milliseconds 200
        }
    }
    $old = (Get-FileHash -LiteralPath $path).Hash
    if ($old -ne $hashes[[IO.Path]::GetFileName($path)]) { $changed = $true }
}
foreach ($path in $paths) {
    if ((Test-Path -LiteralPath $path) -and ($changed -or !(Test-Path -LiteralPath "$path.bak"))) {
        Copy-Item -LiteralPath $path -Destination "$path.bak" -Force
    }
}
foreach ($name in $names) {
    $path = Join-Path $TargetDir $name
    Copy-Item -LiteralPath (Join-Path $release $name) -Destination $path -Force
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
    if ($hash -ne $hashes[$name]) { throw "SHA256 不一致 $path" }
    Get-Item -LiteralPath $path | Format-List FullName,VersionInfo,Length,LastWriteTime
    Write-Output "SHA256 $hash"
}

function Get-DeploymentDesktopName {
    try {
        if (-not ('Island.DeploymentDesktop' -as [type])) {
            Add-Type -ErrorAction Stop -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

namespace Island {
    public static class DeploymentDesktop {
        [DllImport("kernel32.dll")]
        private static extern uint GetCurrentThreadId();

        [DllImport("user32.dll")]
        private static extern IntPtr GetThreadDesktop(uint threadId);

        [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern bool GetUserObjectInformationW(
            IntPtr handle, int index, StringBuilder buffer, uint bytes, out uint needed);

        public static string GetName() {
            const int UOI_NAME = 2;
            var desktop = GetThreadDesktop(GetCurrentThreadId());
            if (desktop == IntPtr.Zero) return null;
            uint bytes;
            GetUserObjectInformationW(desktop, UOI_NAME, null, 0, out bytes);
            if (bytes == 0) return null;
            var name = new StringBuilder(checked((int)bytes / sizeof(char)));
            return GetUserObjectInformationW(desktop, UOI_NAME, name, bytes, out bytes)
                ? name.ToString() : null;
        }
    }
}
'@
        }
        return [Island.DeploymentDesktop]::GetName()
    } catch {
        Write-Warning "检测当前桌面失败：$($_.Exception.Message)"
        return $null
    }
}

if (!$NoRestart) {
    $exe = $paths[0]
    $desktopName = Get-DeploymentDesktopName
    if ($desktopName -ine 'Default') {
        $location = if ($desktopName) { "当前终端位于隔离桌面 ($desktopName)" } else { '无法确认当前终端所在桌面' }
        Write-Output "SKIP_RESTART: $location，已完成文件部署但未自动启动 GUI（避免在不可见桌面占用端口）；请在真实桌面启动 $exe"
        return
    }

    $proc = Start-Process -FilePath $exe -WorkingDirectory $TargetDir -PassThru
    if ($proc.WaitForExit(3000)) { throw "主程序启动后 3 秒内提前退出，退出码 $($proc.ExitCode) $exe" }
    Write-Output "PID $($proc.Id) $($proc.Path)"
}
