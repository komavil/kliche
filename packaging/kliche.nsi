; SPDX-License-Identifier: AGPL-3.0-or-later
; kliche : installateur Windows pour l'utilisateur courant (sans droits administrateur). Silencieux : /S.
; Variables données par scripts/package.sh : VERSION (texte), VERSION4 (quatre nombres), SRC, OUT, ICO.
Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
Name "kliche"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\kliche"
Icon "${ICO}"
UninstallIcon "${ICO}"
VIProductVersion "${VERSION4}"
VIFileVersion "${VERSION4}"
VIAddVersionKey "ProductName" "kliche"
VIAddVersionKey "FileDescription" "kliche setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Gregory Roche and Claude Code, AGPL-3.0-or-later"
!include "MUI2.nsh"
!include "x64.nsh"
!define MUI_ICON "${ICO}"
!define MUI_UNICON "${ICO}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\kliche.exe"
!insertmacro MUI_PAGE_LICENSE "${SRC}\LICENSE.txt"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\kliche"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "kliche: Windows x64" /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  ; exécutable en service : renommé (Windows le permet), supprimé au prochain démarrage de kliche
  IfFileExists "$INSTDIR\kliche.exe" 0 +3
    Delete "$INSTDIR\kliche.exe.old"
    Rename "$INSTDIR\kliche.exe" "$INSTDIR\kliche.exe.old"
  ClearErrors
  File "${SRC}\kliche.exe"
  File "${SRC}\LICENSE.txt"
  File "${SRC}\README.md"
  SetOutPath "$INSTDIR\modeles"
  File "${SRC}\modeles\text-detection.onnx"
  File "${SRC}\modeles\text-recognition.onnx"
  File "${SRC}\modeles\LICENSE-models.txt"
  SetOutPath "$INSTDIR"
  IfErrors 0 +3
    SetErrorLevel 2
    Abort
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\kliche.lnk" "$INSTDIR\kliche.exe"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "kliche"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Gregory Roche"
  WriteRegStr HKCU "${UNINST}" "URLInfoAbout" "https://github.com/komavil/kliche"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\kliche.exe"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
SectionEnd

; les données de l'utilisateur (dossier de profil) sont gardées
Section "Uninstall"
  Delete "$INSTDIR\kliche.exe"
  Delete "$INSTDIR\kliche.exe.old"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\modeles\text-detection.onnx"
  Delete "$INSTDIR\modeles\text-recognition.onnx"
  Delete "$INSTDIR\modeles\LICENSE-models.txt"
  RMDir "$INSTDIR\modeles"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\kliche.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "kliche"
  DeleteRegKey HKCU "${UNINST}"
SectionEnd
