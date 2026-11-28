@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "UBE_TEST_EXE=C:\UBE-Install\%~1.exe"
set "UBE_TEST_AUDIO=%~2"
set "UBE_TEST_MENU=%~3"
set "UBE_TEST_DISPLAY=%~4"
set "UBE_TEST_BINDINGS=%~5"
set "UBE_TEST_GRAPHICS=%~6"
call :check > C:\Results\steps.log 2>&1
set "check_result=%errorlevel%"
>C:\Results\code.txt echo %check_result%
if exist C:\UBE-Proof xcopy C:\UBE-Proof C:\Results\proof\ /E /I /Q
>C:\Results\finished.txt echo done
exit /b %check_result%

:check
ver > C:\Results\os.txt
hostname > C:\Results\machine.txt
if exist C:\UBE-Install exit /b 1
mkdir C:\UBE-Install || exit /b 1
mkdir C:\UBE-Launch || exit /b 1
mkdir C:\UBE-Proof\profile || exit /b 1
mkdir C:\UBE-NativeProfile || exit /b 1
xcopy C:\Package C:\UBE-Install\ /E /I /Q || exit /b 1
cd /d C:\UBE-Launch || exit /b 1
set "APPDATA=C:\UBE-NativeProfile"
set "UBE_PERSISTENCE_TEST_TRACE=1"
set "RUST_LOG=info"
if /i "%UBE_TEST_AUDIO%"=="recover" set "RUST_LOG=info,engine_runtime::gameplay_step=debug"
if /i "%UBE_TEST_MENU%"=="settings" set "RUST_LOG=info,engine_runtime=trace"
if defined UBE_TEST_AUDIO call :stop_guest_audio || exit /b 1
if /i "%UBE_TEST_MENU%"=="settings" (
    C:\Check\window.exe settings-first || exit /b 1
    C:\Check\window.exe settings-restore || exit /b 1
    if /i not "%~f0"=="C:\Check\check.cmd" exit /b 1
    if /i not "%USERNAME%"=="WDAGUtilityAccount" exit /b 1
    > C:\UBE-NativeProfile\ube-examples\persistence\settings.toml echo damaged test settings
    C:\Check\window.exe settings-foreign || exit /b 1
    rem Alter a real preference while retaining its original ownership header and checksum.
    powershell.exe -NoProfile -NonInteractive -Command "$s=[IO.File]::ReadAllText('C:\Results\settings-restore.toml'); $changed=[regex]::Replace($s,'(?m)^master = 1[.]0\r?$','master = 0.25'); if ($s -ceq $changed) { throw 'Expected restored master volume' }; [IO.File]::WriteAllText('C:\UBE-NativeProfile\ube-examples\persistence\settings.toml',$changed)" || exit /b 1
    C:\Check\window.exe settings-recovery || exit /b 1
)
if /i "%UBE_TEST_DISPLAY%"=="display" (
    mkdir C:\UBE-DisplayProfile || exit /b 1
    set "APPDATA=C:\UBE-DisplayProfile"
    C:\Check\window.exe display-first || exit /b 1
    C:\Check\window.exe display-fullscreen || exit /b 1
    C:\Check\window.exe display-windowed || exit /b 1
    set "APPDATA=C:\UBE-NativeProfile"
)
if /i "%UBE_TEST_BINDINGS%"=="bindings" (
    mkdir C:\UBE-BindingProfile || exit /b 1
    set "APPDATA=C:\UBE-BindingProfile"
    C:\Check\window.exe bindings-first || exit /b 1
    C:\Check\window.exe bindings-restore || exit /b 1
    set "APPDATA=C:\UBE-NativeProfile"
)
C:\Check\window.exe native || exit /b 1
if defined UBE_TEST_AUDIO (
    copy /b C:\UBE-NativeProfile\ube-examples\persistence\saves\demo.save C:\Results\native-saved.bin || exit /b 1
    C:\Check\window.exe native-restore || exit /b 1
    copy /b C:\UBE-NativeProfile\ube-examples\persistence\saves\demo.save C:\Results\native-resaved.bin || exit /b 1
    copy /b C:\UBE-NativeProfile\ube-examples\persistence\saves\demo.bak1 C:\Results\native-backup.bin || exit /b 1
)
set "APPDATA=C:\UBE-Proof\profile"
set "UBE_PERSISTENCE_TEST_TRACE="
"%UBE_TEST_EXE%" --check-install save C:\UBE-Proof > C:\Results\save.log 2>&1 || exit /b 1
if /i "%UBE_TEST_GRAPHICS%"=="unavailable" (
    C:\Check\window.exe graphics-failure || exit /b 1
    set "UBE_PERSISTENCE_TEST_TRACE=1"
    C:\Check\window.exe graphics-relaunch || exit /b 1
    set "UBE_PERSISTENCE_TEST_TRACE="
)
"%UBE_TEST_EXE%" --check-install restore C:\UBE-Proof > C:\Results\restore.log 2>&1 || exit /b 1
echo Checking portable removal
powershell.exe -NoProfile -NonInteractive -Command ^
 "$ErrorActionPreference='Stop'; $install=(Resolve-Path -LiteralPath 'C:\UBE-Install').Path; if ($install -cne 'C:\UBE-Install') { throw 'Unexpected installation path' }; if (Get-ChildItem -LiteralPath 'C:\UBE-Launch' -Force) { throw 'Game wrote to its working directory' };" ^
 "$profileDir='C:\UBE-Proof\profile\ube-examples\persistence'; $files=@('saves\package-check.save','settings.toml','logs\game-0.log'); function Measure-UserFiles { foreach ($f in $files) { $path=Join-Path $profileDir $f; if ((Get-Item -LiteralPath $path).Length -le 0) { throw ('Empty file: '+$f) }; (Get-FileHash -LiteralPath $path).Hash } }; $before=@(Measure-UserFiles);" ^
 "$root=Get-Item -LiteralPath $install; if ($root.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected installation link' }; $items=@(Get-ChildItem -LiteralPath $install -Recurse -Force); foreach ($i in $items) { if ($i.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected installed link' } }; Remove-Item -LiteralPath $install -Recurse -Force;" ^
 "$after=@(Measure-UserFiles); if ((Test-Path -LiteralPath $install) -or (Compare-Object $before $after -SyncWindow 0)) { throw 'Uninstall changed player files' }; $receipt=[ordered]@{}; for ($i=0;$i -lt $files.Count;$i++) { $receipt[$files[$i]]=$after[$i] }; $receipt | ConvertTo-Json | Set-Content -LiteralPath 'C:\Results\uninstall.json' -Encoding UTF8"
exit /b %errorlevel%

:stop_guest_audio
rem This fixture runs only as the disposable Windows Sandbox desktop user.
if /i not "%~f0"=="C:\Check\check.cmd" exit /b 1
if /i not "%USERNAME%"=="WDAGUtilityAccount" exit /b 1
powershell.exe -NoProfile -NonInteractive -Command ^
 "$ErrorActionPreference='Stop'; $svc=Get-Service -Name Audiosrv; if ($svc.Status -ne 'Stopped') {Stop-Service -Name Audiosrv; $svc.WaitForStatus('Stopped',[TimeSpan]::FromSeconds(10))}; (Get-Service -Name Audiosrv).Status | Out-File -Encoding ascii -LiteralPath 'C:\Results\audio-service.txt'"
exit /b %errorlevel%
