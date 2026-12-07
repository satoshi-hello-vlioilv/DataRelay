@echo off
setlocal EnableExtensions
chcp 65001 >nul
rem 並べて比べる（実機での確かめ）を、この利用者の PC で入れる。DataRelay を開き直すと効く。
rem Rust が答えた読み取りの問い合わせを、Python にも聞いて、食い違いだけを記録（app.log）に残す。画面は遅くならない。
rem 止めるときは shadow_off.cmd。集計は: python desktop\tools\fallback_report.py <このPCの logs\app.log>
setx DATARELAY_SHADOW 1 >nul
echo 並べて比べるを入れました。DataRelay を開き直してください（終了してから、もう一度開く）。
pause
