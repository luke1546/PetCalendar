; The installer. build.ps1 passes VERSION, APP_DIRECTORY, OUTPUT_FILE and, for other builds than the
; official one, PREVIEW or QA_BUILD. The names must match app/src/identity.rs.
Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!include WordFunc.nsh
!ifdef QA_BUILD
  !define PRODUCT "PetCalendarDesktopQA"
  !define LINK "펫 캘린더 QA"
  !define OLD_LINK "업무 캘린더 QA"
  !define FOLDER "PetCalendar-5-qa"
!else ifdef PREVIEW
  !define PRODUCT "PetCalendarPreview5"
  !define LINK "펫 캘린더 5.0.0 시제품"
  !define FOLDER "PetCalendar-5-preview"
!else
  !define OFFICIAL
  !define PRODUCT "PetCalendarDesktop"
  !define LINK "펫 캘린더"
  !define OLD_LINK "업무 캘린더"
  !define FOLDER "PetCalendar"
!endif
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"
!define LEGACY_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\WorkCalendarDesktop"
OutFile "${OUTPUT_FILE}"
Name "${LINK}"
InstallDir "$LOCALAPPDATA\Programs\${FOLDER}"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
BrandingText "${LINK}"
Icon "..\..\calendar.ico"
!define MUI_ICON "..\..\calendar.ico"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1042 "ProductName" "펫 캘린더"
VIAddVersionKey /LANG=1042 "FileDescription" "펫 캘린더 설치"
VIAddVersionKey /LANG=1042 "FileVersion" "${VERSION}.0"
VIAddVersionKey /LANG=1042 "LegalCopyright" "PetCalendar"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\PetCalendar.exe"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchCalendar
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowShortcutOptions
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE SaveShortcutOptions
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "Korean"
Var DataDir
Var Staged
Var Previous
Var AutoStart
Var DesktopShortcut
Var AutoStartCheck
Var DesktopShortcutCheck
Var Updating
Var UpdateRestart

!macro CleanStaging
  Delete "$Staged\PetCalendar.exe"
  Delete "$Staged\EMOJI-LICENSE.md"
  Delete "$Staged\FONT-LICENSE.md"
  Delete "$Staged\LIBRARY-LICENSES.md"
  SetOutPath "$TEMP"
  RMDir "$Staged"
!macroend
; What only 4.x and earlier had.
!macro CleanEarlier
  Delete "$INSTDIR\PetCalendar.exe.config"
  Delete "$INSTDIR\RemovePetCalendar.exe"
  Delete "$INSTDIR\calendar.ico"
  Delete "$INSTDIR\notification.wav"
  Delete "$INSTDIR\public\index.html"
  Delete "$INSTDIR\public\app.mjs"
  Delete "$INSTDIR\public\model.mjs"
  Delete "$INSTDIR\public\styles.css"
  Delete "$INSTDIR\public\icon.svg"
  Delete "$INSTDIR\public\holidays.json"
  Delete "$INSTDIR\public\tour-cat.png"
  Delete "$INSTDIR\webview2\Microsoft.Web.WebView2.Core.dll"
  Delete "$INSTDIR\webview2\Microsoft.Web.WebView2.WinForms.dll"
  Delete "$INSTDIR\webview2\WebView2Loader.dll"
  Delete "$INSTDIR\webview2\LICENSE.txt"
  Delete "$INSTDIR\webview2\source.json"
  RMDir "$INSTDIR\public"
  RMDir "$INSTDIR\webview2"
!macroend

Function LaunchCalendar
  Exec '"$INSTDIR\PetCalendar.exe" --data-dir "$DataDir"'
FunctionEnd
Function ShowShortcutOptions
  IfRebootFlag done
  ${NSD_CreateCheckbox} 120u 110u 195u 12u "시작프로그램에 등록하기"
  Pop $AutoStartCheck
  SetCtlColors $AutoStartCheck "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
  ${NSD_SetState} $AutoStartCheck $AutoStart
  ${NSD_CreateCheckbox} 120u 130u 195u 12u "바탕화면에 바로가기 만들기"
  Pop $DesktopShortcutCheck
  SetCtlColors $DesktopShortcutCheck "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
  ${NSD_Check} $DesktopShortcutCheck
done:
FunctionEnd
Function SaveShortcutOptions
  IfRebootFlag done
  ${NSD_GetState} $AutoStartCheck $AutoStart
  ${NSD_GetState} $DesktopShortcutCheck $DesktopShortcut
  Call ApplyShortcuts
done:
FunctionEnd
Function ApplyShortcuts
  ${If} $DesktopShortcut == ${BST_CHECKED}
    CreateShortcut "$DESKTOP\${LINK}.lnk" "$INSTDIR\PetCalendar.exe" '--data-dir "$DataDir"' "$INSTDIR\PetCalendar.exe" 0
  ${Else}
    Delete "$DESKTOP\${LINK}.lnk"
  ${EndIf}
  ${If} $AutoStart == ${BST_CHECKED}
    CreateShortcut "$SMSTARTUP\${LINK}.lnk" "$INSTDIR\PetCalendar.exe" '--data-dir "$DataDir"' "$INSTDIR\PetCalendar.exe" 0
  ${Else}
    Delete "$SMSTARTUP\${LINK}.lnk"
  ${EndIf}
FunctionEnd

Function .onInit
  SetShellVarContext current
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\PetCalendarInstaller-${PRODUCT}") p.r0 ?e'
  Pop $R1
  ${If} $0 = 0
  ${OrIf} $R1 = 183
    MessageBox MB_OK|MB_ICONEXCLAMATION "다른 펫 캘린더 설치가 진행 중입니다." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${GetParameters} $R0
  ${GetOptions} $R0 "/UPDATE=" $Updating
  ${If} $Updating == 1
    ReadRegStr $INSTDIR HKCU "${KEY}" "InstallLocation"
    ReadRegStr $DataDir HKCU "${KEY}" "DataDir"
    ReadRegStr $R1 HKCU "${KEY}" "DisplayVersion"
    ${VersionCompare} "${VERSION}" "$R1" $R2
    ${If} $R1 == ""
    ${OrIf} $R2 != 1
    ${OrIf} $DataDir == ""
    ${OrIf} $INSTDIR == ""
    ${OrIfNot} ${FileExists} "$INSTDIR\PetCalendar.exe"
      SetErrorLevel 1
      Abort
    ${EndIf}
    SetSilent silent
    Return
  ${EndIf}
  ; A first installation starts with Windows; later ones keep what was chosen.
  StrCpy $AutoStart ${BST_CHECKED}
  StrCpy $DesktopShortcut ${BST_CHECKED}
  ReadRegStr $R0 HKCU "${KEY}" "InstallLocation"
!ifdef OFFICIAL
  ${If} $R0 == ""
    ReadRegStr $R0 HKCU "${LEGACY_KEY}" "InstallLocation"
  ${EndIf}
!endif
  ${If} $R0 != ""
  ${OrIf} ${FileExists} "$DESKTOP\${LINK}.lnk"
    StrCpy $AutoStart ${BST_UNCHECKED}
    ${If} ${FileExists} "$SMSTARTUP\${LINK}.lnk"
      StrCpy $AutoStart ${BST_CHECKED}
    ${EndIf}
!ifdef OLD_LINK
    ${If} ${FileExists} "$SMSTARTUP\${OLD_LINK}.lnk"
      StrCpy $AutoStart ${BST_CHECKED}
    ${EndIf}
!endif
  ${EndIf}
  StrCpy $DataDir "$LOCALAPPDATA\${FOLDER}\data"
  ReadRegStr $R1 HKCU "${KEY}" "DataDir"
!ifdef OFFICIAL
  ${If} $R1 == ""
    ReadRegStr $R1 HKCU "${LEGACY_KEY}" "DataDir"
    ; The default folder of version 2 is moved to the new one.
    ${If} $R1 == "$LOCALAPPDATA\WorkCalendar\data"
      StrCpy $R1 ""
    ${EndIf}
  ${EndIf}
!endif
  ${If} $R1 != ""
    StrCpy $DataDir $R1
  ${EndIf}
  ${GetParameters} $R0
  StrCpy $R1 ""
  ${GetOptions} $R0 "/DATA=" $R1
  ${If} $R1 != ""
    StrCpy $DataDir $R1
  ${EndIf}
FunctionEnd

Section "펫 캘린더" Main
  InitPluginsDir
  ; Calendars removed earlier; see step_aside in setup.rs.
  Delete "$TEMP\PetCalendar-removed-*.exe"
  StrCpy $Staged "$INSTDIR\.install-staging"
  SetOutPath "$Staged"
  ClearErrors
  File /r "${APP_DIRECTORY}\*.*"
  IfErrors staging_failed
  ExecWait '"$Staged\PetCalendar.exe" --data-dir "$DataDir" --validate-install --silent' $0
  IfErrors staging_failed
  StrCmp $0 0 staging_ok
staging_failed:
  StrCmp $Updating 1 update_failed
  !insertmacro CleanStaging
  MessageBox MB_OK|MB_ICONSTOP "설치 파일을 풀지 못했습니다. 디스크 공간과 백신 프로그램을 확인해 주세요." /SD IDOK
  SetErrorLevel 1
  Abort
staging_ok:
  StrCpy $UpdateRestart 1
  ExecWait '"$Staged\PetCalendar.exe" --data-dir "$DataDir" --prepare-install --silent' $0
  ${If} ${Errors}
  ${OrIf} $0 != 0
    StrCmp $Updating 1 update_failed
    !insertmacro CleanStaging
    MessageBox MB_OK|MB_ICONSTOP "기존 캘린더의 저장·종료를 완료하지 못했습니다. 기존 기록은 보존했습니다." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  StrCpy $Previous "$PLUGINSDIR\previous"
  CreateDirectory "$Previous"
  ${If} ${FileExists} "$INSTDIR\PetCalendar.exe"
    ClearErrors
    CopyFiles /SILENT /FILESONLY "$INSTDIR\*.*" "$Previous"
    ${If} ${Errors}
      StrCmp $Updating 1 update_failed
      !insertmacro CleanStaging
      MessageBox MB_OK|MB_ICONSTOP "기존 설치 파일을 백업하지 못했습니다." /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}
  CreateDirectory "$INSTDIR"
  SetOutPath "$INSTDIR"
  ClearErrors
  File /r "${APP_DIRECTORY}\*.*"
  IfErrors install_failed
  ExecWait '"$INSTDIR\PetCalendar.exe" --data-dir "$DataDir" --validate-install --silent' $0
  IfErrors install_failed
  StrCmp $0 0 install_ok
install_failed:
  CopyFiles /SILENT "$Previous\*.*" "$INSTDIR"
  ExecWait '"$Staged\PetCalendar.exe" --data-dir "$DataDir" --rollback-install --silent'
  StrCmp $Updating 1 update_failed
  !insertmacro CleanStaging
  MessageBox MB_OK|MB_ICONSTOP "설치하지 못했습니다. 기존 기록과 바로가기를 복원했습니다." /SD IDOK
  SetErrorLevel 1
  Abort
install_ok:
  !insertmacro CleanStaging
  !insertmacro CleanEarlier
  SetOutPath "$INSTDIR"
  ${If} $Updating != 1
    CreateDirectory "$SMPROGRAMS\${LINK}"
    CreateShortcut "$SMPROGRAMS\${LINK}\${LINK}.lnk" "$INSTDIR\PetCalendar.exe" '--data-dir "$DataDir"' "$INSTDIR\PetCalendar.exe" 0
    ${If} ${Silent}
      Call ApplyShortcuts
    ${EndIf}
  ${EndIf}
  WriteRegStr HKCU "${KEY}" "DisplayName" "${LINK}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "PetCalendar"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\PetCalendar.exe,0"
  WriteRegStr HKCU "${KEY}" "UninstallString" '$\"$INSTDIR\PetCalendar.exe$\" --uninstall'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '$\"$INSTDIR\PetCalendar.exe$\" --uninstall /S'
  WriteRegStr HKCU "${KEY}" "DataDir" "$DataDir"
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" "$0"
!ifdef OLD_LINK
  ExecWait '"$INSTDIR\PetCalendar.exe" --data-dir "$DataDir" --finish-display-rename "${OLD_LINK}" --silent' $0
!endif
!ifdef OFFICIAL
  ExecWait '"$INSTDIR\PetCalendar.exe" --data-dir "$DataDir" --finish-brand-upgrade --silent' $0
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "새 캘린더는 설치했지만 이전 설치 파일을 정리하지 못했습니다. 사용자 기록은 보존했습니다." /SD IDOK
  ${EndIf}
!endif
  ${If} $Updating == 1
    Call LaunchCalendar
  ${EndIf}
  Goto done
update_failed:
  !insertmacro CleanStaging
  ${If} $UpdateRestart == 1
    Call LaunchCalendar
    MessageBox MB_OK|MB_ICONEXCLAMATION "펫 캘린더를 업데이트하지 못했습니다. 기존 설치로 다시 열었습니다."
  ${EndIf}
  SetErrorLevel 1
  Abort
done:
SectionEnd
