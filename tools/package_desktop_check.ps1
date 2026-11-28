# Launch the portable persistence example twice, using only its package and a new profile.
param(
    [Parameter(Mandatory=$true)][string]$Package,
    [Parameter(Mandatory=$true)][string]$Evidence
)
$ErrorActionPreference = "Stop"
$packagePath = (Resolve-Path -LiteralPath $Package).Path
$output = [IO.Path]::GetFullPath($Evidence)
if (Test-Path -LiteralPath $output) { throw "Choose a new evidence directory." }
[IO.Directory]::CreateDirectory($output) | Out-Null
$parent = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$work = Join-Path $parent ("ube-package-" + [Guid]::NewGuid().ToString("N"))
$install = Join-Path $work "install"
$cwd = Join-Path $work "launch"
$profilePath = Join-Path $output "profile"
$result = [ordered]@{ passed=$false; install=$install; platform=[Environment]::OSVersion.VersionString }
$envNames = @("APPDATA","UBE_PERSISTENCE_TEST_TRACE","UBE_ASSET_ROOT","RUST_LOG")
$prior = @{}
foreach ($key in $envNames) { $prior[$key]=[Environment]::GetEnvironmentVariable($key,"Process") }
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class DepotWindow {
    private delegate bool EnumProc(IntPtr h, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc callback, IntPtr data);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
    [DllImport("user32.dll",SetLastError=true)] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
    public static IntPtr Find(int pid) {
        IntPtr found=IntPtr.Zero;
        EnumWindows(delegate(IntPtr h,IntPtr unused) {
            uint p; GetWindowThreadProcessId(h,out p);
            if (p==pid) {
                var text=new StringBuilder(256); GetWindowText(h,text,256);
                if(text.ToString()=="UBE persistence example") {found=h; return false;}
            } return true;
        },IntPtr.Zero);
        return found;
    }
}
"@
function Wait-Game([Diagnostics.Process]$process,[scriptblock]$test,[string]$message) {
    $clock=[Diagnostics.Stopwatch]::StartNew()
    while ($clock.Elapsed.TotalSeconds -lt 35) {
        if ($process.HasExited) { throw "$message (game exited $($process.ExitCode))" }
        if (& $test) { return }
        Start-Sleep -Milliseconds 100
    }
    throw $message
}
function Measure-Package([string]$directory) {
    @(Get-ChildItem -LiteralPath $directory -File -Recurse | Sort-Object FullName | ForEach-Object {
        $_.FullName.Substring($directory.Length) + " " + (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash
    }) -join "`n"
}
try {
    [IO.Directory]::CreateDirectory($cwd) | Out-Null
    [IO.Directory]::CreateDirectory($profilePath) | Out-Null
    Copy-Item -LiteralPath $packagePath -Destination $install -Recurse
    $before = Measure-Package $install
    $meta=Get-Content -Raw -LiteralPath (Join-Path $install "version.json") | ConvertFrom-Json
    $exe=Join-Path $install ($meta.game + ".exe")
    $env:APPDATA=$profilePath
    $env:UBE_PERSISTENCE_TEST_TRACE="1"
    $env:RUST_LOG="info"
    Remove-Item Env:UBE_ASSET_ROOT -ErrorAction SilentlyContinue
    $nativeProfile=Join-Path $output "native-profile"
    [IO.Directory]::CreateDirectory($nativeProfile) | Out-Null
    $env:APPDATA=$nativeProfile
    $err=Join-Path $output "native.stderr.log"
    $p=Start-Process -FilePath $exe -WorkingDirectory $cwd -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $output "native.stdout.log") -RedirectStandardError $err
    try {
        Wait-Game $p { [DepotWindow]::Find($p.Id) -ne [IntPtr]::Zero -and (Select-String -Quiet -Path $err -SimpleMatch 'PERSISTENCE_INPUT') } "First gameplay frame unavailable"
        if (![DepotWindow]::PostMessage([DepotWindow]::Find($p.Id),0x10,[IntPtr]::Zero,[IntPtr]::Zero)) { throw "Could not close native window" }
        if (!$p.WaitForExit(15000) -or $p.ExitCode -ne 0) { throw "Native game did not exit normally" }
        $result.nativeWindow=$true
    } finally {
        if (!$p.HasExited) { $p.Kill(); $p.WaitForExit() }
        $p.Dispose()
    }
    $env:APPDATA=$profilePath
    foreach ($phase in @("save","restore")) {
        $p=Start-Process -FilePath $exe -ArgumentList @("--check-install",$phase,('"'+$output+'"')) -WorkingDirectory $cwd -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $output "$phase.stdout.log") -RedirectStandardError (Join-Path $output "$phase.stderr.log")
        try {
            if (!$p.WaitForExit(90000) -or $p.ExitCode -ne 0) { throw "Game check $phase failed (see stderr)" }
        } finally {
            if (!$p.HasExited) { $p.Kill(); $p.WaitForExit() }
            $p.Dispose()
        }
        $proof=Get-Content -Raw -LiteralPath (Join-Path $output "$phase.json") | ConvertFrom-Json
        if (!$proof.passed -or !$proof.game.open -or $proof.game.carried -ne 1 -or $proof.triangles -le 0) {throw "Invalid $phase result"}
        $result[$phase]=$proof
    }
    $slot=Get-Item -LiteralPath (Join-Path $profilePath "ube-examples/persistence/saves/package-check.save")
    if ($before -ne (Measure-Package $install)) { throw "Installed files changed during play" }
    if (Get-ChildItem -LiteralPath $cwd -Force) { throw "Game wrote to its launch directory" }
    $log=Join-Path $profilePath "ube-examples/persistence/logs/game-0.log"
    if (!(Test-Path -LiteralPath $log) -or (Get-Item -LiteralPath $log).Length -eq 0) { throw "Game log missing" }
    if ((Resolve-Path -LiteralPath $install).Path -ne (Join-Path $work "install") -or [IO.Path]::GetDirectoryName($work) -ne $parent.TrimEnd('\')) { throw "Unexpected temporary install path" }
    Remove-Item -LiteralPath $install -Recurse -Force
    if (!(Test-Path -LiteralPath $slot.FullName) -or !(Test-Path -LiteralPath $log)) { throw "Removing the portable install affected user data" }
    [IO.Directory]::Delete($cwd)
    [IO.Directory]::Delete($work)
    $result.passed=$true
} catch {
    $result.error=$_.Exception.Message
    throw
} finally {
    foreach ($key in $envNames) {
        if ($null -eq $prior[$key]) { Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue }
        else { [Environment]::SetEnvironmentVariable($key,$prior[$key],"Process") }
    }
    $result | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 -LiteralPath (Join-Path $output "result.json")
}
