@echo off
setlocal EnableExtensions
chcp 65001 >nul
rem 実機チェック。登録してある対象を 1 件ずつ、Python のワーカーと Rust のワーカーの両方で流し、出力の中身を比べて、結果を日本語で出す。
rem 1 回押して待つだけ（数分かかることがあります）。本番の出力・設定は書き換えません（出力は手元の一時のフォルダーへ出します）。
rem 結果は、このウィンドウと、既定のブラウザー（結果のページ）に出ます。「次にすること」の 1 行を読んでください。
rem   jikki_check.cmd                 いつもの DataRelay.exe（手元の bin、無ければこの隣の target）で流す
rem   jikki_check.cmd <DataRelay.exe> 使う exe を指定する
rem 窓の右下（通知領域）のアイコンの右クリック「実機チェック」でも同じことができます（DataRelay を開いているとき）。
rem
rem このファイルは UTF-8・CRLF で保存する（.gitattributes で変換しない）。日本語は echo と rem の行にだけ書く。
set "EXE=%~1"
if not defined EXE if exist "%LOCALAPPDATA%\DataRelay\bin\DataRelay.exe" set "EXE=%LOCALAPPDATA%\DataRelay\bin\DataRelay.exe"
if not defined EXE if exist "%~dp0..\target\release\DataRelay.exe" set "EXE=%~dp0..\target\release\DataRelay.exe"
if not defined EXE if exist "%~dp0..\target\debug\DataRelay.exe" set "EXE=%~dp0..\target\debug\DataRelay.exe"
if not defined EXE if exist "%~dp0..\..\DataRelay.exe" set "EXE=%~dp0..\..\DataRelay.exe"
if not defined EXE goto no_exe
if not exist "%EXE%" goto no_exe

set "OUT=%LOCALAPPDATA%\DataRelay\jikki_check"
if defined NAVI_LOCAL_ROOT set "OUT=%NAVI_LOCAL_ROOT%\jikki_check"
if exist "%OUT%\last.txt" del /f /q "%OUT%\last.txt" >nul 2>&1

echo 実機チェックを始めます。登録した対象を Python と Rust の両方で流して比べます。
echo 使う exe: %EXE%
echo 数分かかることがあります。終わると結果が出て、結果のページが開きます。そのままお待ちください。
rem DataRelay.exe は窓の無い作りなので、start /wait で終わりを待つ
start "" /wait "%EXE%" --jikki-check
echo.
if not exist "%OUT%\last.txt" goto no_result
type "%OUT%\last.txt"
echo.
echo ここまでが結果です（同じ内容が %OUT%\last.html にもあります）。
pause
exit /b 0

:no_exe
echo DataRelay.exe が見つかりません。次のどれかで、exe を指定してください。
echo   jikki_check.cmd "C:\...\DataRelay.exe"
pause
exit /b 1

:no_result
echo 結果のファイルができませんでした。DataRelay.exe の版が古い（実機チェックを持たない）可能性があります。
echo DataRelay を最新の版にしてから、もう一度流してください。
pause
exit /b 1
