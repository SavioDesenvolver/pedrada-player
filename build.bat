@echo off
rem Gera o binário de release do Pedrada Player (Windows).
setlocal
cd /d "%~dp0"
set PATH=%USERPROFILE%\.cargo\bin;%PATH%

set "ASSET=pedrada-player-windows-x86_64.exe"

cargo build --release -p pedrada-app || exit /b 1
if not exist dist mkdir dist
copy /y target\release\pedrada-app.exe "dist\%ASSET%" >nul || exit /b 1

powershell -NoProfile -Command "$hash = (Get-FileHash -Algorithm SHA256 -Path 'dist\%ASSET%').Hash.ToLower(); Set-Content -NoNewline -Encoding ascii 'dist\%ASSET%.sha256' ($hash + '  %ASSET%')" || exit /b 1

echo.
echo Pronto: %cd%\dist\%ASSET%
echo O atualizador usa o nome acima e o checksum %ASSET%.sha256.
echo Publique os dois arquivos na release do GitHub.
