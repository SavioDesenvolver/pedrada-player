@echo off
rem Gera rust\dist\PedradaPlayer.exe a partir do código Rust.
setlocal
cd /d "%~dp0"
set PATH=%USERPROFILE%\.cargo\bin;%PATH%

cargo build --release -p pedrada-app || exit /b 1
if not exist dist mkdir dist
copy /y target\release\pedrada-app.exe dist\PedradaPlayer.exe >nul || exit /b 1

echo.
echo Pronto: %cd%\dist\PedradaPlayer.exe
