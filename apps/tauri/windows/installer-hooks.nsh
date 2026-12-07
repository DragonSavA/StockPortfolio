!macro NSIS_HOOK_POSTINSTALL
  SetShellVarContext current
  IfFileExists "$DESKTOP\Stock Portfolio.lnk" stock_desktop_exists
    CreateShortCut "$DESKTOP\Stock Portfolio.lnk" "$INSTDIR\StockPortfolio.exe"
  stock_desktop_exists:
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Stock Portfolio" '"$INSTDIR\StockPortfolio.exe" --background'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  SetShellVarContext current
  Delete "$DESKTOP\Stock Portfolio.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Stock Portfolio"
!macroend
