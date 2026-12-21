; Деинсталлятор завершает программу принудительно, и она не успевает вернуть настройки Windows.
; Поэтому сначала просим её закрыться самой. При обновлении настройки должны остаться.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall'
  ${EndIf}
!macroend
