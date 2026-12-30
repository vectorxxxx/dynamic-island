!macro NSIS_HOOK_PREINSTALL
  ; Pass the directory as data, including when it contains PowerShell metacharacters.
  System::Call 'kernel32::SetEnvironmentVariableW(w "ISLAND_DIR", w "$INSTDIR") i.r0'
  StrCmp $0 1 0 island_busy
  nsExec::ExecToLog '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "\
    $$ErrorActionPreference = $\'Stop$\'; \
    try { \
      foreach ($$rel in @($\'dynamic-island.exe$\',$\'island-cli.exe$\',$\'sensors\island-sensors.exe$\')) { \
        $$file = [IO.Path]::Combine($$env:ISLAND_DIR, $$rel); \
        foreach ($$p in [Diagnostics.Process]::GetProcessesByName([IO.Path]::GetFileNameWithoutExtension($$file))) { \
          if ($$p.HasExited) { continue }; \
          if ([string]::Equals($$p.MainModule.FileName, $$file, [StringComparison]::OrdinalIgnoreCase)) { \
            $$p.Kill(); if (!$$p.WaitForExit(10000)) { exit 1 } \
          } \
        }; \
        if ([IO.File]::Exists($$file)) { [IO.File]::Open($$file, $\'Open$\', $\'Read$\', $\'None$\').Dispose() } \
      } \
    } catch { Write-Output $$_.Exception.Message; exit 1 }; exit 0"'
  Pop $0
  StrCmp $0 0 island_ready
  island_busy:
    MessageBox MB_ICONSTOP|MB_OK "Cannot verify or release files in $INSTDIR. Close Dynamic Island and island-cli. In Task Scheduler, verify that \DynamicIsland\HardwareSensors points to $INSTDIR\sensors\island-sensors.exe before ending it as administrator. Retry installation."
    Abort
  island_ready:
!macroend
