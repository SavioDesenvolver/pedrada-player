@echo off
rem Gera o binário de release do Pedrada Player (Windows).
setlocal
cd /d "%~dp0"
set PATH=%USERPROFILE%\.cargo\bin;%PATH%

set "ASSET=pedrada-player-windows-x86_64.exe"

cargo build --release -p pedrada-app || exit /b 1
if not exist dist mkdir dist
copy /y target\release\pedrada-app.exe "dist\%ASSET%" >nul || exit /b 1

set "HASH="
for /f "skip=1 delims=" %%H in ('certutil -hashfile "dist\%ASSET%" SHA256') do (
    if not defined HASH set "HASH=%%H"
)
if not defined HASH (
    echo Falha ao gerar o checksum SHA256. 1>&2
    exit /b 1
)
set "HASH=%HASH: =%"
(echo %HASH%  %ASSET%)> "dist\%ASSET%.sha256"

echo.
echo Pronto: %cd%\dist\%ASSET%
echo O atualizador usa o nome acima e o checksum %ASSET%.sha256.
echo Publique os dois arquivos na release do GitHub.
