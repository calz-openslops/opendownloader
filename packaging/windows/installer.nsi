; OpenDownloader Windows NSIS Installer
; Build with: makensis /DVERSION=1.0.3 packaging/windows/installer.nsi

!ifndef VERSION
  !define VERSION "1.0.5"
!endif

!define APP_NAME "OpenDownloader"
!define APP_PUBLISHER "openslops"
!define APP_URL "https://openslops.com"
!define APP_EXE "opendownloader.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"

; Multi-user support: lets administrators choose "All Users" (Program Files) or
; "Current User" (%LOCALAPPDATA%\Programs), and falls back to Current User for
; standard accounts without admin credentials.
!define MULTIUSER_EXECUTIONLEVEL Highest
!define MULTIUSER_MUI
!define MULTIUSER_USE_PROGRAMFILES64
!define MULTIUSER_INSTALLMODE_COMMANDLINE
!define MULTIUSER_INSTALLMODE_INSTDIR "${APP_NAME}"
!define MULTIUSER_INSTALLMODE_INSTDIR_REGISTRY_KEY "Software\${APP_NAME}"
!define MULTIUSER_INSTALLMODE_INSTDIR_REGISTRY_VALUENAME "InstallDir"
!define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_KEY "${UNINSTALL_KEY}"
!define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_VALUENAME "InstallMode"

!include "MultiUser.nsh"
!include "MUI2.nsh"

Name "${APP_NAME} ${VERSION}"
OutFile "..\..\dist\OpenDownloader-${VERSION}-windows-x64-setup.exe"
SetCompressor /SOLID lzma
Unicode true

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 openslops.com"
VIAddVersionKey "FileDescription" "${APP_NAME} Installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define MUI_ICON "..\..\icons\opendownloader.ico"
!define MUI_UNICON "..\..\icons\opendownloader.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP_NAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MULTIUSER_PAGE_INSTALLMODE
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Function .onInit
  !insertmacro MULTIUSER_INIT
FunctionEnd

Function un.onInit
  !insertmacro MULTIUSER_UNINIT
FunctionEnd

Section "OpenDownloader" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"

  ; Give a running OpenDownloader instance a moment to finish closing cleanly
  ; (e.g. during an in-app update), then terminate any lingering process so files
  ; are not locked while overwriting `opendownloader.exe` and bundled binaries.
  nsExec::Exec 'taskkill /IM "${APP_EXE}"'
  Pop $0
  Sleep 600
  nsExec::Exec 'taskkill /F /IM "${APP_EXE}"'
  Pop $0
  Sleep 300

  File "..\..\target\release\${APP_EXE}"
  File "..\..\icons\opendownloader.ico"
  File "..\..\README.md"

  ; Baked-in media engine (yt-dlp, ffmpeg, ffprobe, and Deno JS runtime)
  SetOutPath "$INSTDIR\bin"
  File "..\..\bundled-bin\windows\yt-dlp.exe"
  File "..\..\bundled-bin\windows\ffmpeg.exe"
  File "..\..\bundled-bin\windows\ffprobe.exe"
  File "..\..\bundled-bin\windows\deno.exe"

  ; Restore $INSTDIR as working directory for shortcuts
  SetOutPath "$INSTDIR"

  WriteRegStr SHCTX "Software\${APP_NAME}" "InstallDir" "$INSTDIR"

  ; Start Menu & Desktop shortcuts (All Users or Current User via MultiUser SetShellVarContext)
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\opendownloader.ico"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "/$MultiUser.InstallMode" "$INSTDIR\opendownloader.ico"
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\opendownloader.ico"

  ; Uninstaller & Add/Remove Programs metadata
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "URLInfoAbout" "${APP_URL}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\opendownloader.ico"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "InstallMode" "$MultiUser.InstallMode"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe" /$MultiUser.InstallMode'
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  ; Remove autostart entry if enabled
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_NAME}"

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  Delete "$INSTDIR\bin\yt-dlp.exe"
  Delete "$INSTDIR\bin\ffmpeg.exe"
  Delete "$INSTDIR\bin\ffprobe.exe"
  Delete "$INSTDIR\bin\deno.exe"
  RMDir "$INSTDIR\bin"

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\opendownloader.ico"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey SHCTX "${UNINSTALL_KEY}"
  DeleteRegKey SHCTX "Software\${APP_NAME}"
SectionEnd
