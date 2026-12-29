; 安装程序。由 tools/pack.sh 调用：makensis -DVER=版本 -DDIR=绿色版文件夹 -DOUT=输出文件 tools/setup.nsi
; 只装给当前用户，不用管理员。存档不放在这里，见 src/home.rs，更新和卸载都碰不到。
Target amd64-unicode
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh

!define NAME "灰湾岛"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\HuiwanIsland"
; 和 src/home.rs 里的 NAME 一致
!define DATA "$LOCALAPPDATA\灰湾岛"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
BrandingText "${NAME} ${VER}"
VIProductVersion "${VER}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} 安装程序"
VIAddVersionKey "FileVersion" "${VER}"
VIAddVersionKey "ProductVersion" "${VER}"
VIAddVersionKey "LegalCopyright" ""

!define MUI_ICON "island.ico"
!define MUI_UNICON "island.ico"
; 游戏画面裁的一条，164×314
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "安装灰湾岛 ${VER}"
!define MUI_WELCOMEPAGE_TEXT "装好以后从桌面或开始菜单打开。$\r$\n$\r$\n以前玩过的进度会自动带过来，原来那份不动。装过旧版的，直接装就是更新，进度也留着。$\r$\n$\r$\n点“下一步”继续。"
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE Usable
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "装好了"
!define MUI_FINISHPAGE_TEXT "以后想卸载，在开始菜单的“灰湾岛”里，或者 Windows 设置的“应用”里。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\lulu.exe"
!define MUI_FINISHPAGE_RUN_TEXT "现在就玩"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "在桌面放一个图标"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION Desktop
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "灰湾岛要 Windows 10 或 11 才能玩，这台电脑装不了。" /SD IDOK
    Quit
  ${EndIf}
FunctionEnd

; 选的文件夹能不能写。不能写就留在这一页
Function Usable
  CreateDirectory "$INSTDIR"
  ClearErrors
  FileOpen $0 "$INSTDIR\lulu.tmp" w
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONEXCLAMATION "这个文件夹不让写东西，请换一个。一般用原来填好的那个就行。"
    Abort
  ${EndIf}
  FileClose $0
  Delete "$INSTDIR\lulu.tmp"
FunctionEnd

Function Desktop
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\lulu.exe"
FunctionEnd

; 游戏开着时换不了程序，也删不掉。请玩家先退出
!macro Closed UN
Function ${UN}Closed
  again:
  ${IfNot} ${FileExists} "$INSTDIR\lulu.exe"
    Return
  ${EndIf}
  ClearErrors
  FileOpen $0 "$INSTDIR\lulu.exe" a
  ${If} ${Errors}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "灰湾岛还开着。退出游戏以后点“重试”。" /SD IDCANCEL IDRETRY again
    SetErrorLevel 2
    Quit
  ${EndIf}
  FileClose $0
FunctionEnd
!macroend
; 正开着的程序删不掉、盖不掉，但可以改名。旧的让开，新的放进来，开着的游戏看到新版会自己换过去
!macro Aside FILE
  Delete "$INSTDIR\${FILE}-old.exe"
  ${If} ${FileExists} "$INSTDIR\${FILE}.exe"
    ClearErrors
    Rename "$INSTDIR\${FILE}.exe" "$INSTDIR\${FILE}-old.exe"
    ${If} ${Errors}
      MessageBox MB_OK|MB_ICONEXCLAMATION "灰湾岛还开着，换不了。退出游戏以后再装一次。" /SD IDOK
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${EndIf}
!macroend
!macro Back FILE
  ${IfNot} ${FileExists} "$INSTDIR\${FILE}.exe"
    Rename "$INSTDIR\${FILE}-old.exe" "$INSTDIR\${FILE}.exe"
  ${EndIf}
!macroend
!insertmacro Closed "un."

Section
  SetOutPath "$INSTDIR"
  !insertmacro Aside lulu-ai
  !insertmacro Aside lulu
  ; 内容文件夹玩家可能改过：更新时把旧的改名留着，新版用新的
  ReadRegStr $1 HKCU "${KEY}" "DisplayVersion"
  ${If} $1 != ""
  ${AndIf} $1 != "${VER}"
  ${AndIfNot} ${FileExists} "$INSTDIR\content-$1\*.*"
    Rename "$INSTDIR\content" "$INSTDIR\content-$1"
  ${EndIf}
  ClearErrors
  ; 游戏本身最后放：开着的游戏一看到它就会换过去，那时别的都要齐了
  File /r /x lulu.exe "${DIR}\*.*"
  File "${DIR}\lulu.exe"
  ; 有它在，程序就把存档放到用户文件夹
  FileOpen $0 "$INSTDIR\installed.txt" w
  FileWriteUTF16LE /BOM $0 "这是安装版。存档、设置和日志在 ${DATA}$\r$\n"
  FileClose $0
  WriteUninstaller "$INSTDIR\卸载.exe"
  ${If} ${Errors}
    !insertmacro Back lulu-ai
    !insertmacro Back lulu
    MessageBox MB_OK|MB_ICONSTOP "有文件没装进去，可能是硬盘满了，或者杀毒软件拦住了。处理好以后再装一次。" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}

  ; 还开着的这时删不掉，游戏换过去以后自己删，或者下次安装时删
  Delete "$INSTDIR\lulu-old.exe"
  Delete "$INSTDIR\lulu-ai-old.exe"

  CreateDirectory "${DATA}"
  CreateDirectory "$SMPROGRAMS\${NAME}"
  CreateShortcut "$SMPROGRAMS\${NAME}\${NAME}.lnk" "$INSTDIR\lulu.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}\存档和日志.lnk" "${DATA}"
  CreateShortcut "$SMPROGRAMS\${NAME}\说明.lnk" "$INSTDIR\说明.txt"
  CreateShortcut "$SMPROGRAMS\${NAME}\卸载${NAME}.lnk" "$INSTDIR\卸载.exe"
  ${If} ${Silent}
    Call Desktop
  ${EndIf}

  WriteRegStr HKCU "${KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VER}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\lulu.exe"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\卸载.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\卸载.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
SectionEnd

Section Uninstall
  Call un.Closed
  ; 只删自己装进去的，文件夹里别的东西不动
  Delete "$INSTDIR\lulu.exe"
  Delete "$INSTDIR\lulu-ai.exe"
  Delete "$INSTDIR\lulu-old.exe"
  Delete "$INSTDIR\lulu-ai-old.exe"
  Delete "$INSTDIR\说明.txt"
  Delete "$INSTDIR\换一种显示方式.bat"
  Delete "$INSTDIR\installed.txt"
  RMDir /r "$INSTDIR\content"
  FindFirst $0 $1 "$INSTDIR\content-*"
  ${DoWhile} $1 != ""
    RMDir /r "$INSTDIR\$1"
    FindNext $0 $1
  ${Loop}
  FindClose $0
  Delete "$INSTDIR\卸载.exe"
  RMDir "$INSTDIR"
  Delete "$DESKTOP\${NAME}.lnk"
  Delete "$SMPROGRAMS\${NAME}\*.lnk"
  RMDir "$SMPROGRAMS\${NAME}"
  DeleteRegKey HKCU "${KEY}"

  RMDir /r "${DATA}\cache"
  Delete "${DATA}\lulu-*.log"
  Delete "${DATA}\lulu-*.log.old"
  Delete "${DATA}\lulu-scene.txt"
  ${If} ${FileExists} "${DATA}\save\*.*"
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "玩过的进度也一起删掉吗？$\r$\n$\r$\n选“否”会留着，以后重装可以接着玩。" /SD IDNO IDNO keep
    RMDir /r "${DATA}\save"
    keep:
  ${EndIf}
  RMDir "${DATA}"
SectionEnd
