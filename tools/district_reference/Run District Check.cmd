@echo off
setlocal
pushd "%~dp0" || exit /b 1
set "PYTHONNOUSERSITE=1"
set "PYTHONDONTWRITEBYTECODE=1"
set "PYTHONPATH="
set "seconds=900"
if /i "%~1"=="rehearsal" set "seconds=45"
if exist "runtime\python.exe" goto embedded
where py.exe >nul 2>&1
if errorlevel 1 goto python
py -3 -c "import sys; sys.exit(sys.version_info < (3, 11))" >nul 2>&1
if errorlevel 1 goto python
py -3 tools\benchmark.py --native-district-soak %seconds% --executable "UBE District Benchmark.exe"
goto done
:python
python.exe -c "import sys; sys.exit(sys.version_info < (3, 11))" >nul 2>&1
if errorlevel 1 goto missing
python.exe tools\benchmark.py --native-district-soak %seconds% --executable "UBE District Benchmark.exe"
goto done
:embedded
set "PATH=%CD%\runtime;%PATH%"
"runtime\python.exe" -B -c "import runpy,sys;sys.path.insert(0,'tools');runpy.run_module('benchmark',run_name='__main__')" --native-district-soak %seconds% --executable "UBE District Benchmark.exe"
goto done
:missing
echo This check needs Python 3.11 or newer on this Windows PC.
set "status=2"
goto finish
:done
set "status=%errorlevel%"
echo Results are in "%~dp0artifacts\bench".
:finish
popd
if /i "%~2"=="batch" exit /b %status%
pause
exit /b %status%
