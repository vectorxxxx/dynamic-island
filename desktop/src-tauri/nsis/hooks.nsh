!include "LogicLib.nsh"

; A mapped executable can pass an exclusive read and still reject writes.
; GENERIC_WRITE + OPEN_EXISTING checks replacement access without truncating.
!macro IslandCheckWritable relative
  StrCpy $2 "$INSTDIR\${relative}"
  System::Call 'kernel32::CreateFileW(w r2, i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r1 ?e'
  Pop $3
  ${If} $1 != -1
    System::Call 'kernel32::CloseHandle(p r1)'
  ${ElseIf} $3 != 2 ; ERROR_FILE_NOT_FOUND
  ${AndIf} $3 != 3 ; ERROR_PATH_NOT_FOUND
    Goto island_wait
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  Push $0
  Push $1
  Push $2
  Push $3
  island_retry:
  ; Pass the directory as data, including when it contains PowerShell metacharacters.
  System::Call 'kernel32::SetEnvironmentVariableW(w "ISLAND_DIR", w "$INSTDIR") i.r0'
  StrCmp $0 1 0 island_busy
  nsExec::ExecToLog '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "\
    $$ErrorActionPreference = $\'Stop$\'; \
    try { \
      foreach ($$rel in @($\'dynamic-island.exe$\',$\'island-cli.exe$\',$\'island-spectrum.exe$\',$\'sensors\island-sensors.exe$\')) { \
        $$file = [IO.Path]::Combine($$env:ISLAND_DIR, $$rel); \
        foreach ($$p in [Diagnostics.Process]::GetProcessesByName([IO.Path]::GetFileNameWithoutExtension($$file))) { \
          if ($$p.HasExited) { continue }; \
          if ([string]::Equals($$p.MainModule.FileName, $$file, [StringComparison]::OrdinalIgnoreCase)) { \
            $$p.Kill(); if (!$$p.WaitForExit(10000)) { exit 1 } \
          } \
        }; \
      } \
    } catch { Write-Output $$_.Exception.Message; exit 1 }; exit 0"'
  Pop $0
  StrCmp $0 0 0 island_busy
  ; Share a 12 s retry budget. Check the first file extracted last.
  StrCpy $0 60
  island_probe:
    !insertmacro IslandCheckWritable "island-cli.exe"
    !insertmacro IslandCheckWritable "island-spectrum.exe"
    !insertmacro IslandCheckWritable "sensors\island-sensors.exe"
    !insertmacro IslandCheckWritable "dynamic-island.exe"
    Goto island_ready
  island_wait:
    IntCmp $0 0 island_locked
    IntOp $0 $0 - 1
    Sleep 200
    Goto island_probe
  island_locked:
    MessageBox MB_ICONSTOP|MB_RETRYCANCEL "Cannot write $2 (Windows error $3). Close the application using this file, then retry." /SD IDCANCEL IDRETRY island_retry
    Abort
  island_busy:
    MessageBox MB_ICONSTOP|MB_RETRYCANCEL "Cannot verify or release files in $INSTDIR. Close Dynamic Island and island-cli. In Task Scheduler, verify that \DynamicIsland\HardwareSensors points to $INSTDIR\sensors\island-sensors.exe before ending it as administrator. Retry installation." /SD IDCANCEL IDRETRY island_retry
    Abort
  island_ready:
    Pop $3
    Pop $2
    Pop $1
    Pop $0
!macroend
