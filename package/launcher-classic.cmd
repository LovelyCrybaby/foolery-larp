@echo off
rem The plain launcher of earlier versions (Windows Forms), kept in case the new one does not start.
start "" powershell -NoProfile -ExecutionPolicy Bypass -STA -File "%~dp0bin\launcher-classic.ps1"
