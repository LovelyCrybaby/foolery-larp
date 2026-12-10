@echo off
title Thanos Larp
powershell.exe -NoProfile -ExecutionPolicy Bypass -STA -WindowStyle Hidden -File "%~dp0bin\Thanos Larp.ps1"
if errorlevel 1 (
    echo.
    echo Thanos Larp exited with error %errorlevel%.
    pause
)
