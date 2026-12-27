!macro NSIS_HOOK_POSTINSTALL
  ${If} $INSTDIR != ""
    ; Only claim a directory created by this installer. Existing portable and
    ; shared data folders must survive an uninstall, even with matching names.
    Push $0
    System::Call 'kernel32::CreateDirectory(t "$INSTDIR\data", p 0) i .r0'
    ${If} $0 != 0
      FileOpen $0 "$INSTDIR\data\.lightweight-git-owned" w
      ${IfNot} ${Errors}
        FileClose $0
      ${EndIf}
    ${EndIf}
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
  ${AndIf} $INSTDIR != ""
    Push $0
    ${GetFileAttributes} "$INSTDIR\data" "REPARSE_POINT" $0
    ${If} $0 == "0"
    ${AndIf} ${FileExists} "$INSTDIR\data\.lightweight-git-owned"
      Delete "$INSTDIR\data\state.sqlite3"
      Delete "$INSTDIR\data\state.sqlite3-wal"
      Delete "$INSTDIR\data\state.sqlite3-shm"
      Delete "$INSTDIR\data\credentials.vault"
      Delete "$INSTDIR\data\credentials.vault.lock"
      ${GetFileAttributes} "$INSTDIR\data\diagnostics" "REPARSE_POINT" $0
      ${If} $0 == "0"
        Delete "$INSTDIR\data\diagnostics\Lightweight-Git-diagnostics-*.txt"
        RMDir "$INSTDIR\data\diagnostics"
      ${EndIf}
      ${GetFileAttributes} "$INSTDIR\data\webview" "REPARSE_POINT" $0
      ${If} $0 == "0"
        ${GetFileAttributes} "$INSTDIR\data\webview\EBWebView" "REPARSE_POINT" $0
        ${If} $0 == "0"
          RMDir /r "$INSTDIR\data\webview\EBWebView"
        ${EndIf}
        RMDir "$INSTDIR\data\webview"
      ${EndIf}
      Delete "$INSTDIR\data\.lightweight-git-owned"
      RMDir "$INSTDIR\data"
    ${EndIf}
    Pop $0
    RMDir "$INSTDIR"
  ${EndIf}
!macroend
