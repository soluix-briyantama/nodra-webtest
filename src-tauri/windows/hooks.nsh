; NSIS installer hooks: register $INSTDIR in per-user PATH so bundled noj-cli.exe
; is immediately available in PowerShell, CMD, and Git Bash after install, and
; remove it cleanly on uninstall. Uses .NET [Environment] via PowerShell to avoid
; NSIS's 1024-char string limit and automatically broadcast WM_SETTINGCHANGE.

!macro NSIS_HOOK_POSTINSTALL
  System::Call 'Kernel32::SetEnvironmentVariable(t "NOJ_INSTDIR", t "$INSTDIR")'
  nsExec::ExecToLog `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -Command "$$d=$$env:NOJ_INSTDIR.TrimEnd('\');$$p=[Environment]::GetEnvironmentVariable('Path','User');$$a=@();if($$p){$$a=$$p.Split(';',[StringSplitOptions]::RemoveEmptyEntries)};if(-not($$a|Where-Object{$$_.TrimEnd('\') -ieq $$d})){$$a+=$$d;[Environment]::SetEnvironmentVariable('Path',($$a -join ';'),'User')}"`
  ; Video recording needs ffmpeg on PATH. Ask only on an interactive first-hand
  ; install: never during silent, passive (/P) or auto-update (/UPDATE) runs.
  ${IfNot} ${Silent}
  ${AndIf} $PassiveMode <> 1
  ${AndIf} $UpdateMode <> 1
    nsExec::Exec 'cmd.exe /c where ffmpeg'
    Pop $0
    ${If} $0 != 0
      MessageBox MB_YESNO|MB_ICONQUESTION "FFmpeg was not found. It is required to record test videos.$\n$\nInstall FFmpeg now with winget (downloads from the internet)?" IDNO noj_ffmpeg_done
      ClearErrors
      ExecWait 'winget install --id Gyan.FFmpeg -e' $0
      ${If} ${Errors}
      ${OrIf} $0 != 0
        MessageBox MB_OK|MB_ICONEXCLAMATION "FFmpeg was not installed. Get it from https://ffmpeg.org/download.html and add its bin folder to PATH."
      ${EndIf}
      noj_ffmpeg_done:
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  System::Call 'Kernel32::SetEnvironmentVariable(t "NOJ_INSTDIR", t "$INSTDIR")'
  nsExec::ExecToLog `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -Command "$$d=$$env:NOJ_INSTDIR.TrimEnd('\');$$p=[Environment]::GetEnvironmentVariable('Path','User');if($$p){$$a=$$p.Split(';',[StringSplitOptions]::RemoveEmptyEntries)|Where-Object{$$_.TrimEnd('\') -ine $$d};[Environment]::SetEnvironmentVariable('Path',($$a -join ';'),'User')}"`
!macroend
