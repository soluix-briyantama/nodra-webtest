; NSIS installer hooks: register $INSTDIR in per-user PATH so bundled noj-cli.exe
; is immediately available in PowerShell, CMD, and Git Bash after install, and
; remove it cleanly on uninstall. Uses .NET [Environment] via PowerShell to avoid
; NSIS's 1024-char string limit and automatically broadcast WM_SETTINGCHANGE.

!macro NSIS_HOOK_POSTINSTALL
  System::Call 'Kernel32::SetEnvironmentVariable(t "NOJ_INSTDIR", t "$INSTDIR")'
  nsExec::ExecToLog `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -Command "$$d=$$env:NOJ_INSTDIR.TrimEnd('\');$$p=[Environment]::GetEnvironmentVariable('Path','User');$$a=@();if($$p){$$a=$$p.Split(';',[StringSplitOptions]::RemoveEmptyEntries)};if(-not($$a|Where-Object{$$_.TrimEnd('\') -ieq $$d})){$$a+=$$d;[Environment]::SetEnvironmentVariable('Path',($$a -join ';'),'User')}"`
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  System::Call 'Kernel32::SetEnvironmentVariable(t "NOJ_INSTDIR", t "$INSTDIR")'
  nsExec::ExecToLog `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -Command "$$d=$$env:NOJ_INSTDIR.TrimEnd('\');$$p=[Environment]::GetEnvironmentVariable('Path','User');if($$p){$$a=$$p.Split(';',[StringSplitOptions]::RemoveEmptyEntries)|Where-Object{$$_.TrimEnd('\') -ine $$d};[Environment]::SetEnvironmentVariable('Path',($$a -join ';'),'User')}"`
!macroend
