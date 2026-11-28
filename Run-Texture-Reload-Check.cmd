@echo off
cd /d "%~dp0" || exit /b 1
".venv\Scripts\python.exe" -X utf8 "tools\gallery_watch_smoke.py" --run-prepared
if errorlevel 1 echo The focused gallery check failed. Codex has the saved log.
pause
