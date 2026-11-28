@echo off
cd /d "%~dp0" || exit /b 1
".venv\Scripts\python.exe" -X utf8 "tools\persistence_desktop_check.py" --run-prepared
if errorlevel 1 echo The check did not pass. Evidence is saved for Codex.
pause
