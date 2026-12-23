; Сторож (airoute-guard.exe) может ещё работать: после сбоя он отдаёт PAC вместо программы, а пока она жива —
; держит замороженные программы. Работающий exe нельзя перезаписать, но можно переименовать: прежний сторож доживает
; со старым файлом (и не запускает программу посреди замены), а новая программа просит его уйти.
; Имя каждый раз новое: прежнее может ещё держать работающий сторож. Крючок идёт раньше проверки, запущена ли программа.
!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\airoute-guard.exe"
    System::Call 'kernel32::GetTickCount() i .R9'
    Rename "$INSTDIR\airoute-guard.exe" "$INSTDIR\airoute-guard.$R9.old"
    ; копия под прежним именем: если установку отменят, программе будет чем запустить сторожа
    CopyFiles /SILENT "$INSTDIR\airoute-guard.$R9.old" "$INSTDIR\airoute-guard.exe"
  ${EndIf}
  ; неработающие уходят сразу, работающие — при следующей установке или удалении
  Delete "$INSTDIR\airoute-guard.*.old"
  ClearErrors
!macroend

; Деинсталлятор завершает программу принудительно, и она не успевает вернуть настройки Windows.
; Поэтому сначала просим её закрыться самой. При обновлении настройки должны остаться.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$INSTDIR\airoute-guard.*.old"
  ClearErrors
  RMDir "$INSTDIR"
!macroend
