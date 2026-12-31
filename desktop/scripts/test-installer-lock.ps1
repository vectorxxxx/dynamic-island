# Run with PowerShell 7 on Windows. Exercise the actual hook without installing the app.
[CmdletBinding()]
param([string]$MakeNsis = "$env:LOCALAPPDATA\tauri\NSIS\makensis.exe")
$ErrorActionPreference = 'Stop'
$hook = (Resolve-Path "$PSScriptRoot\..\src-tauri\nsis\hooks.nsh").Path
$root = [IO.Directory]::CreateTempSubdirectory('island-hook-')
$testDir = Join-Path $root.FullName "Test & 'space'"
$target = Join-Path $testDir 'dynamic-island.exe'
$binary = Join-Path $root.FullName 'fixture.exe'
$source = Join-Path $root.FullName 'fixture.nsi'
$probe = Join-Path $root.FullName 'probe.exe'
$child = $null
try {
    [IO.Directory]::CreateDirectory($testDir) | Out-Null
    @'
Unicode true
RequestExecutionLevel user
SilentInstall silent
OutFile "fixture.exe"
!include "hooks.nsh"
Section
  StrCpy $INSTDIR "$EXEDIR\Test & 'space'"
  SetOutPath "$INSTDIR"
  !insertmacro NSIS_HOOK_PREINSTALL
  IfFileExists "$INSTDIR\dynamic-island.exe" 0 done
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\dynamic-island.exe", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r1'
  StrCmp $1 -1 0 close
  SetErrorLevel 77
  Quit
  close:
  System::Call 'kernel32::CloseHandle(p r1)'
  done:
SectionEnd
'@ | Set-Content -LiteralPath $source -Encoding utf8BOM
    Copy-Item -LiteralPath $hook -Destination $root.FullName
    & $MakeNsis /V2 $source
    if ($LASTEXITCODE) { throw 'Cannot compile installer hook fixture' }
    function Invoke-IslandHookFixture {
        $process = Start-Process -FilePath $binary -WindowStyle Hidden -PassThru
        if (!$process.WaitForExit(35000)) { throw 'Installer hook timed out' }
        return $process.ExitCode
    }
    if ((Invoke-IslandHookFixture) -ne 0 -or (Test-Path -LiteralPath $target)) {
        throw 'A clean install must not create an empty target'
    }
    # A second name for the same executable models an image still mapped after
    # the original process disappears from the name-based process list.
    Copy-Item -LiteralPath "$env:WINDIR\System32\ping.exe" -Destination $probe
    New-Item -ItemType HardLink -Path $target -Target $probe | Out-Null
    $before = (Get-FileHash -LiteralPath $target).Hash
    $child = Start-Process -FilePath $probe -ArgumentList '-n','5','127.0.0.1' -WindowStyle Hidden -PassThru
    Start-Sleep -Milliseconds 200
    [IO.File]::Open($target, 'Open', 'Read', 'None').Dispose()
    try {
        [IO.File]::Open($target, 'Open', 'Write', 'None').Dispose()
        throw 'Fixture did not hold an image lock'
    } catch [IO.IOException] { }
    $result = Invoke-IslandHookFixture
    if ($result -ne 0) { throw "Cannot open main executable for writing after preinstall (exit $result)" }
    $child.WaitForExit()
    if ((Get-FileHash -LiteralPath $target).Hash -ne $before) { throw 'Preflight changed the file' }
    'PASS clean install, mapped image released, contents unchanged'

    # Never continue into extraction on a persistent sharing violation or a
    # read-only target. Silent fixtures must abort instead of showing a dialog.
    $lock = [IO.File]::Open($target, 'Open', 'Read', 'Read')
    try {
        $elapsed = [Diagnostics.Stopwatch]::StartNew()
        $result = Invoke-IslandHookFixture
        if ($result -ne 2 -or $elapsed.Elapsed.TotalSeconds -lt 12) {
            throw "Persistent lock did not wait and abort (exit $result)"
        }
    } finally { $lock.Dispose() }
    'PASS persistent sharing violation stops extraction'
    [IO.File]::SetAttributes($target, [IO.FileAttributes]::ReadOnly)
    try {
        if ((Invoke-IslandHookFixture) -ne 2) { throw 'Read-only target was accepted' }
    } finally { [IO.File]::SetAttributes($target, [IO.FileAttributes]::Normal) }
    if ((Get-FileHash -LiteralPath $target).Hash -ne $before) { throw 'Blocked target changed' }
    'PASS read-only target preserved'
} finally {
    if ($child) { $child.WaitForExit() }
    foreach ($file in @($target, $probe, $source, $binary, (Join-Path $root.FullName 'hooks.nsh'))) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force }
    }
    [IO.Directory]::Delete($testDir)
    $root.Delete()
}
