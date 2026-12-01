; NSIS pre-install hook for seamless Electron -> Tauri v2 (Rust) migration on Windows.
; Silently uninstalls the legacy electron-builder installation (default or custom directory)
; so users do not end up with duplicate "Gens Launcher" entries or stale Electron shortcuts.
!macro NSIS_HOOK_PREINSTALL
  ; 1. Default electron-builder per-user installation path
  IfFileExists "$LOCALAPPDATA\Programs\gens-launcher\Uninstall Gens Launcher.exe" 0 +2
    ExecWait '"$LOCALAPPDATA\Programs\gens-launcher\Uninstall Gens Launcher.exe" /S'

  ; 2. Alternate product-name folder
  IfFileExists "$LOCALAPPDATA\Programs\Gens Launcher\Uninstall Gens Launcher.exe" 0 +2
    ExecWait '"$LOCALAPPDATA\Programs\Gens Launcher\Uninstall Gens Launcher.exe" /S'

  ; 3. Custom installation path registered by electron-builder in HKCU Uninstall registry
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\com.gens.launcher" "UninstallString"
  StrCmp $0 "" +3 0
    ; Run silently only if it is the legacy Electron uninstaller (not our own Tauri uninstaller)
    IfFileExists "$0" 0 +2
      ExecWait '$0 /S'
!macroend
