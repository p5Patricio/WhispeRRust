; Builds before 2.0.0 were installed under the publisher "whisperkey". The installer
; reads the previous install folder from a registry key named after the publisher, so
; without this migration it runs the old uninstaller with an empty path, which fails
; with "Error launching installer".
!define LEGACYMANUKEY "Software\whisperkey"
!define LEGACYMANUPRODUCTKEY "${LEGACYMANUKEY}\WhispeRRust"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"

; "Start with Windows" entry found when the installer opened. Uninstalling the previous
; version deletes the entry, so it is written back after an upgrade.
Var PreviousAutostart

; This macro expands at script level, after the product defines and before
; MUI_LANGUAGE, which is what MUI_CUSTOMFUNCTION_GUIINIT needs.
!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_CUSTOMFUNCTION_GUIINIT CapturePreviousInstall

  Function CapturePreviousInstall
    ReadRegStr $PreviousAutostart HKCU "${RUNKEY}" "${PRODUCTNAME}"

    Push $0
    ReadRegStr $0 SHCTX "${MANUPRODUCTKEY}" ""
    ${If} $0 == ""
      ReadRegStr $0 SHCTX "${LEGACYMANUPRODUCTKEY}" ""
      ${If} $0 != ""
      ${AndIf} ${FileExists} "$0\uninstall.exe"
        WriteRegStr SHCTX "${MANUPRODUCTKEY}" "" $0
        Call RestorePreviousInstallLocation
      ${EndIf}
    ${EndIf}
    Pop $0
  FunctionEnd
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DeleteRegKey SHCTX "${LEGACYMANUPRODUCTKEY}"
  DeleteRegKey /ifempty SHCTX "${LEGACYMANUKEY}"

  ${If} $PreviousAutostart != ""
    WriteRegStr HKCU "${RUNKEY}" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe"'
  ${EndIf}
!macroend
