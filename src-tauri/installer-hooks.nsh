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
; $AIRouteReturned = 0 — всё возвращено. Иначе программа записала, что осталось: русский текст идёт из файла,
; поэтому здесь его нет.
!macro NSIS_HOOK_PREUNINSTALL
  Var /GLOBAL AIRouteReturned
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    Delete "$TEMP\AIRoute-uninstall.txt"
    ClearErrors
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall "$TEMP\AIRoute-uninstall.txt"' $AIRouteReturned
    ${IfNot} ${Silent}
    ${AndIf} ${FileExists} "$TEMP\AIRoute-uninstall.txt"
      StrCpy $R1 ""
      FileOpen $R0 "$TEMP\AIRoute-uninstall.txt" r
      ${Do}
        ClearErrors
        FileReadUTF16LE $R0 $R2
        ${If} ${Errors}
          ${ExitDo}
        ${EndIf}
        StrCpy $R1 "$R1$R2"
      ${Loop}
      FileClose $R0
      MessageBox MB_OK|MB_ICONEXCLAMATION "$R1" /SD IDOK
    ${EndIf}
    Delete "$TEMP\AIRoute-uninstall.txt"
    ClearErrors
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ; запуск после перезагрузки (на случай, если сама программа убрать запись не смогла)
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\RunOnce" "AIRoute"
    ; «удалить данные приложения»: шаблон убирает только папки по идентификатору, наша называется иначе.
    ; Пока не всё возвращено, в ней лежит учёт, по которому это можно доделать.
    ${If} $DeleteAppDataCheckboxState = 1
    ${AndIf} $AIRouteReturned == "0"
      SetShellVarContext current
      RMDir /r "$APPDATA\AIRoute"
    ${EndIf}
  ${EndIf}
  Delete "$INSTDIR\airoute-guard.*.old"
  ClearErrors
  RMDir "$INSTDIR"
!macroend
