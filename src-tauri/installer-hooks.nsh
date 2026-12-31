; Kraft Launcher clean-install / downgrade-safe NSIS hooks
; Removes stale launcher config, WebView cache, and conflicting mod folders from
; any older OR newer previous build, while preserving skins, Java runtimes, and worlds.

!macro NSIS_HOOK_PREINSTALL
  Push $0
  Push $1

  ; Clean stale WebView2 frontend cache so old UI never conflicts with new build
  RMDir /r "$LOCALAPPDATA\com.kraft.launcher\EBWebView\Default\Cache"
  RMDir /r "$LOCALAPPDATA\com.kraft.launcher\EBWebView\Default\Code Cache"

  ; Clean stale launcher config & updater staging from previous/newer version
  Delete "$APPDATA\KraftLauncher\config.json"
  RMDir /r "$APPDATA\KraftLauncher\updates"
  RMDir /r "$APPDATA\KraftLauncher\shared_skins"

  ; Clean stale mods/logs in managed instances so old/newer MC mods cannot collide
  ; (Preserves skins/, runtimes/, saves/, shaderpacks/, resourcepacks/, options.txt!)
  IfFileExists "$APPDATA\KraftLauncher\instances\*.*" 0 kraft_clean_inst_skip
  FindFirst $0 $1 "$APPDATA\KraftLauncher\instances\*"
  kraft_clean_inst_loop:
    StrCmp $1 "" kraft_clean_inst_done
    StrCmp $1 "." kraft_clean_inst_next
    StrCmp $1 ".." kraft_clean_inst_next
    RMDir /r "$APPDATA\KraftLauncher\instances\$1\mods"
    RMDir /r "$APPDATA\KraftLauncher\instances\$1\logs"
    RMDir /r "$APPDATA\KraftLauncher\instances\$1\crash-reports"
  kraft_clean_inst_next:
    FindNext $0 $1
    Goto kraft_clean_inst_loop
  kraft_clean_inst_done:
  FindClose $0
  kraft_clean_inst_skip:

  Pop $1
  Pop $0
!macroend
