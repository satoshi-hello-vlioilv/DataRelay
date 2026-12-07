@echo off
setlocal EnableExtensions
chcp 65001 >nul
rem 並べて比べるを止める。DataRelay を開き直すと効く。
reg delete "HKCU\Environment" /v DATARELAY_SHADOW /f >nul 2>&1
echo 並べて比べるを止めました。DataRelay を開き直してください。
pause
