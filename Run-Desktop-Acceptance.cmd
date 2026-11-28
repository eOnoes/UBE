@echo off
cd /d "%~dp0" || exit /b 1
".venv\Scripts\python.exe" -X utf8 "tools\desktop_acceptance.py" --run-prepared
if errorlevel 1 echo A check failed or could not start. Keep this window's message for Codex.
pause
