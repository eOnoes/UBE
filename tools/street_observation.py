"""Record a person's high-refresh curb and stair walk in the native movement course."""
import argparse
import ctypes
from ctypes import wintypes
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

if __package__:
    from .native_env import native_env
else:
    from native_env import native_env

SAMPLE = re.compile(r"^STREET_SAMPLE z=([-\d.]+) y=([-\d.]+) grounded=(true|false) descent_air=(\d+)$")


class MonitorInfo(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("monitor", wintypes.RECT),
                ("work", wintypes.RECT), ("flags", wintypes.DWORD), ("device", wintypes.WCHAR * 32)]


def foreground_display(pid):
    user, gdi = ctypes.windll.user32, ctypes.windll.gdi32
    user.GetForegroundWindow.restype = wintypes.HWND
    hwnd = user.GetForegroundWindow()
    owner = wintypes.DWORD()
    user.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    if owner.value != pid:
        return None
    user.MonitorFromWindow.argtypes = [wintypes.HWND, wintypes.DWORD]
    user.MonitorFromWindow.restype = wintypes.HANDLE
    monitor = user.MonitorFromWindow(hwnd, 0)
    info = MonitorInfo()
    info.size = ctypes.sizeof(info)
    user.GetMonitorInfoW.argtypes = [wintypes.HANDLE, ctypes.POINTER(MonitorInfo)]
    if not monitor or not user.GetMonitorInfoW(monitor, ctypes.byref(info)):
        return None
    gdi.CreateDCW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.LPCWSTR, ctypes.c_void_p]
    gdi.CreateDCW.restype = wintypes.HDC
    dc = gdi.CreateDCW("DISPLAY", info.device, None, None)
    if not dc:
        return None
    try:
        gdi.GetDeviceCaps.argtypes = [wintypes.HDC, ctypes.c_int]
        return {"device": info.device, "refresh_hz": gdi.GetDeviceCaps(dc, 116)}  # VREFRESH
    finally:
        gdi.DeleteDC.argtypes = [wintypes.HDC]
        gdi.DeleteDC(dc)


def walk(executable, assets, out):
    with tempfile.TemporaryDirectory(prefix="ube-street-") as temporary:
        work = Path(temporary)
        shutil.copytree(assets, work / "assets")
        profile = work / "profile"
        profile.mkdir()
        env = native_env({"UBE_ASSET_ROOT": str(work / "assets"), "LOCALAPPDATA": str(profile),
                          "APPDATA": str(profile), "RUST_LOG": "info,engine_street_blockout=debug"})
        stderr = out / "stderr.log"
        samples = []
        with (out / "stdout.log").open("xb") as stdout, stderr.open("xb") as log:
            process = subprocess.Popen([executable], cwd=work, env=env, stdout=stdout, stderr=log)
            try:
                with stderr.open("rb") as stream:
                    pending = b""
                    while True:
                        done = process.poll() is not None
                        chunk = stream.read()
                        lines = (pending + chunk).split(b"\n")
                        pending = lines.pop()
                        batch = [match for line in lines
                                 if (match := SAMPLE.fullmatch(line.decode("utf-8", errors="replace").strip()))]
                        # Buffered samples may have been produced on a different display.
                        display = foreground_display(process.pid) if len(batch) == 1 and not done else None
                        for sample in batch:
                            samples.append(dict(z=float(sample[1]), y=float(sample[2]),
                                                grounded=sample[3] == "true", descent_air=int(sample[4]),
                                                display=display))
                        if done:
                            break
                        time.sleep(.05)
            finally:
                if process.poll() is None:
                    process.terminate()
                    process.wait(timeout=10)
    events = stderr.read_text(encoding="utf-8", errors="replace").splitlines()
    return process.returncode, samples, events


def assess_route(samples, events):
    # Assess the first traversal only. Closing the window after a successful descent is fine.
    finish = next((i for i, row in enumerate(samples) if row["z"] < -3.8), None)
    approach = next((i for i, row in enumerate(samples)
                     if i and samples[0]["z"] - row["z"] > .02), None)
    if finish is None or approach is None or approach > finish:
        return False, []
    route = samples[approach:finish + 1]
    curb, stairs = "STREET curb-passed", "STREET stairs-passed"
    complete = (samples[0]["z"] > 2.8 and curb in events and stairs in events
                and events.index(curb) < events.index(stairs) and route[-1]["descent_air"] == 0)
    return complete, [row["display"] for row in route]


def assess_observation(rc, complete, displays, remote, answer):
    if rc:
        return "inconclusive", f"The street game exited with code {rc}."
    if not complete:
        return "inconclusive", "The game did not record the full curb, stair and descent route."
    if remote:
        return "inconclusive", "Windows identified this as a remote session."
    if not displays or any(d is None or d != displays[0] for d in displays):
        return "inconclusive", "The foreground display could not be confirmed throughout the walk."
    hz = displays[0]["refresh_hz"]
    if hz not in (119, 120, 143, 144):
        return "inconclusive", f"Windows reported {hz} Hz. The course requires a 120 or 144 Hz mode."
    if answer == "smooth":
        return "passed", f"The observer reported smooth movement at {hz} Hz."
    if answer == "judder":
        return "failed", f"The observer saw judder at {hz} Hz."
    return "inconclusive", "A definite observation on the local physical display is still needed."


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, required=True)
    parser.add_argument("--assets", type=Path, required=True)
    parser.add_argument("--output-root", type=Path, required=True)
    parser.add_argument("--rehearsal", action="store_true", help="record the route without an observer verdict")
    args = parser.parse_args()
    exe = args.executable.resolve(strict=True)
    assets = args.assets.resolve(strict=True)
    out = args.output_root.resolve() / datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    out.mkdir(parents=True)
    print("Hold W to walk straight over the gold curb and stairs. Watch for uneven motion.")
    print("Keep walking for about five seconds, then release W and close the game with X. Evidence:", out, flush=True)
    rc, samples, events = walk(exe, assets, out)
    complete, displays = assess_route(samples, events)
    remote = bool(ctypes.windll.user32.GetSystemMetrics(0x1000))
    answer = "unobserved"
    if not args.rehearsal and rc == 0 and complete and sys.stdin.isatty():
        print("On the local physical PC, did the curb and stairs look smooth? Skip if using a guest or remote desktop.")
        try:
            reply = input("Type smooth, judder, or unsure (Enter skips): ").strip().lower()
        except EOFError:
            reply = ""
        if reply in ("smooth", "judder", "unsure"):
            answer = reply
    verdict, reason = assess_observation(rc, complete, displays, remote, answer)
    with exe.open("rb") as binary:
        digest = hashlib.file_digest(binary, "sha256").hexdigest()
    report = dict(executable_sha256=digest, exit_code=rc, course_complete=complete,
                  remote_session=remote, reason=reason,
                  observer_answer=answer, by_eye=verdict, samples=samples)
    (out / "observation.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("Course completed:", complete, "| By-eye result:", verdict)
    print(reason, "Evidence:", out)
    if args.rehearsal:
        return int(rc != 0 or not complete)
    return int(verdict != "passed")


if __name__ == "__main__":
    sys.exit(main())
