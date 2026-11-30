@echo off
setlocal
chcp 65001 >nul
cd /d "%~dp0.."

set "PY="
if defined RUSTLOADER_PYTHON set "PY=%RUSTLOADER_PYTHON%"
if not defined PY (
    where py >nul 2>nul
    if not errorlevel 1 (
        py -3 -c "import sys" >nul 2>nul
        if not errorlevel 1 set "PY=py -3"
    )
)
if not defined PY (
    where python >nul 2>nul
    if not errorlevel 1 (
        python -c "import sys" >nul 2>nul
        if not errorlevel 1 set "PY=python"
    )
)
if not defined PY (
    where python3 >nul 2>nul
    if not errorlevel 1 set "PY=python3"
)
if not defined PY (
    echo.
    echo 没有找到可用的 Python 3。
    echo 请先安装 Python 3（安装时勾选 Add to PATH），或改用 PowerShell 运行 tools\check.ps1。
    echo.
    pause
    exit /b 1
)

%PY% tools\status.py %*
echo.
pause
