Unicode true
RequestExecutionLevel user

!include "MUI2.nsh"
!include "x64.nsh"

!ifndef APP_EXE
  !error "APP_EXE must be the actual x64 MSVC AniLib native binary."
!endif
!ifndef OUTFILE
  !error "OUTFILE must be defined."
!endif
!ifndef APP_VERSION
  !error "APP_VERSION must be defined."
!endif

!define PRODUCT_NAME "AniLib GPUI Nightly"
!define INSTALL_KEY "Software\AniLib\GPUI Nightly"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\AniLibGPUI-Nightly"
!define APP_FILE "AniLib-GPUI-Nightly.exe"
!ifndef NIGHTLY_ICON
  !define NIGHTLY_ICON "anilib-nightly.ico"
!endif
!define MUI_ICON "${NIGHTLY_ICON}"
!define MUI_UNICON "${NIGHTLY_ICON}"

Name "${PRODUCT_NAME}"
Caption "${PRODUCT_NAME} Setup"
BrandingText "AniLib / GPUI experimental"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT_NAME}"
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    IfSilent +2
    MessageBox MB_OK|MB_ICONSTOP "This preview requires 64-bit Windows."
    SetErrorLevel 1
    Abort
  ${EndIf}
  SetShellVarContext current
  SetRegView 64
  ; Do not let an interactive directory selection or a /D override target stable.
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${PRODUCT_NAME}"
FunctionEnd

Section "Application"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "/oname=${APP_FILE}" "${APP_EXE}"
  File "/oname=anilib-nightly.ico" "${NIGHTLY_ICON}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${PRODUCT_NAME}"
  CreateShortCut "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\${APP_FILE}" "" "$INSTDIR\anilib-nightly.ico" 0
  WriteRegStr HKCU "${INSTALL_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "AniLib"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\anilib-nightly.ico,0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '$\"$INSTDIR\Uninstall.exe$\" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  SetRegView 64
  Delete "$SMPROGRAMS\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  RMDir "$SMPROGRAMS\${PRODUCT_NAME}"
  Delete "$INSTDIR\${APP_FILE}"
  Delete "$INSTDIR\anilib-nightly.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${INSTALL_KEY}"
  ; Deliberately leave native settings and public cache. No other AniLib version is touched.
SectionEnd
