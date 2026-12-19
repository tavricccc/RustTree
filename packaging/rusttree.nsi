; Installer for all users. Build it with build-installer.ps1, which passes
; VERSION, SOURCE_EXE, SOURCE_ICON and OUT_FILE.
; /DPER_USER builds one for the current user only, to try the script without administrator rights.
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\RustTree"

!macro SelectScope
  SetRegView 64
  !ifdef PER_USER
    SetShellVarContext current
  !else
    SetShellVarContext all
  !endif
!macroend

!ifdef PER_USER
  RequestExecutionLevel user
!else
  RequestExecutionLevel admin
!endif

Name "RustTree"
OutFile "${OUT_FILE}"
Icon "${SOURCE_ICON}"
UninstallIcon "${SOURCE_ICON}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "RustTree"
VIAddVersionKey /LANG=1033 "FileDescription" "RustTree installer"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Apache-2.0"

!define MUI_ICON "${SOURCE_ICON}"
!define MUI_UNICON "${SOURCE_ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\RustTree.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
; The first language is used where Windows runs in any other.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "TradChinese"

LangString ContextMenuSection ${LANG_ENGLISH} "Explorer context menu"
LangString ContextMenuSection ${LANG_TRADCHINESE} "檔案總管右鍵選單"
LangString DesktopSection ${LANG_ENGLISH} "Desktop shortcut"
LangString DesktopSection ${LANG_TRADCHINESE} "桌面捷徑"
LangString AnalyzeVerb ${LANG_ENGLISH} "Analyze with RustTree"
LangString AnalyzeVerb ${LANG_TRADCHINESE} "用 RustTree 分析"
LangString AppRunning ${LANG_ENGLISH} "RustTree is running. Close it and try again."
LangString AppRunning ${LANG_TRADCHINESE} "RustTree 正在執行。請關閉後再試一次。"
LangString Needs64Bit ${LANG_ENGLISH} "RustTree needs 64-bit Windows."
LangString Needs64Bit ${LANG_TRADCHINESE} "RustTree 需要 64 位元的 Windows。"

; Windows keeps a running program's file from being written, which tells that it runs.
!macro WaitUntilClosed
  ${Do}
    ClearErrors
    ${IfNot} ${FileExists} "$INSTDIR\RustTree.exe"
      ${Break}
    ${EndIf}
    FileOpen $0 "$INSTDIR\RustTree.exe" a
    ${IfNot} ${Errors}
      FileClose $0
      ${Break}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(AppRunning)" /SD IDCANCEL IDRETRY +3
      SetErrorLevel 2
      Abort
  ${Loop}
!macroend

; On a drive, a folder, and the empty space inside a folder; %V is the path in each case.
!macro RegisterVerb Key
  WriteRegStr SHCTX "Software\Classes\${Key}\shell\RustTree" "" "$(AnalyzeVerb)"
  WriteRegStr SHCTX "Software\Classes\${Key}\shell\RustTree" "Icon" "$INSTDIR\RustTree.exe,0"
  WriteRegStr SHCTX "Software\Classes\${Key}\shell\RustTree\command" "" '"$INSTDIR\RustTree.exe" "%V"'
!macroend

!macro UnregisterVerbs
  DeleteRegKey SHCTX "Software\Classes\Drive\shell\RustTree"
  DeleteRegKey SHCTX "Software\Classes\Directory\shell\RustTree"
  DeleteRegKey SHCTX "Software\Classes\Directory\Background\shell\RustTree"
!macroend

; Hides the entry when several items are selected. Never set it on Directory\Background: nothing is
; selected there, so Windows would always hide the entry.
!macro SingleSelectionOnly Key
  WriteRegStr SHCTX "Software\Classes\${Key}\shell\RustTree" "MultiSelectModel" "Single"
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(Needs64Bit)" /SD IDOK
    Abort
  ${EndIf}
  !insertmacro SelectScope
  ; A folder given with /D wins, then the one of an earlier installation.
  ${If} $INSTDIR == ""
    ReadRegStr $INSTDIR SHCTX "${UNINSTALL_KEY}" "InstallLocation"
  ${EndIf}
  ${If} $INSTDIR == ""
    !ifdef PER_USER
      StrCpy $INSTDIR "$LOCALAPPDATA\Programs\RustTree"
    !else
      StrCpy $INSTDIR "$PROGRAMFILES64\RustTree"
    !endif
  ${EndIf}
FunctionEnd

Section "RustTree"
  SectionIn RO
  !insertmacro WaitUntilClosed
  SetOutPath "$INSTDIR"
  File "/oname=RustTree.exe" "${SOURCE_EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\RustTree.lnk" "$INSTDIR\RustTree.exe"

  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayName" "RustTree"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\RustTree.exe"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "Publisher" "tavricccc"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "EstimatedSize" $0

  ; Set again below if still wanted, so that installing over an old version can turn it off.
  !insertmacro UnregisterVerbs
SectionEnd

Section "$(ContextMenuSection)"
  !insertmacro RegisterVerb "Drive"
  !insertmacro RegisterVerb "Directory"
  !insertmacro RegisterVerb "Directory\Background"
  !insertmacro SingleSelectionOnly "Drive"
  !insertmacro SingleSelectionOnly "Directory"
SectionEnd

Section /o "$(DesktopSection)"
  CreateShortcut "$DESKTOP\RustTree.lnk" "$INSTDIR\RustTree.exe"
SectionEnd

Function un.onInit
  !insertmacro SelectScope
FunctionEnd

Section "Uninstall"
  !insertmacro WaitUntilClosed
  !insertmacro UnregisterVerbs
  DeleteRegKey SHCTX "${UNINSTALL_KEY}"
  Delete "$SMPROGRAMS\RustTree.lnk"
  Delete "$DESKTOP\RustTree.lnk"
  Delete "$INSTDIR\RustTree.exe"
  Delete "$INSTDIR\uninstall.exe"
  ; Only when empty: the user may have chosen a folder that holds other things.
  RMDir "$INSTDIR"
SectionEnd
