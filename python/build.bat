@echo off
REM Gera dist\PedradaPlayer.exe (Windows) a partir do play.py.
cd /d "%~dp0"

python -m pip install -r requirements-build.txt || exit /b 1
python -m PyInstaller --noconfirm --clean pedrada-player.spec || exit /b 1

echo.
echo Pronto: %CD%\dist\PedradaPlayer.exe
