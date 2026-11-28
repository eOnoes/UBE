"""Exercise jumping, stances, and stamina sprinting in the Windows release."""

from __future__ import annotations
from native_env import native_env

import argparse
import ctypes
from ctypes import wintypes
import json
from pathlib import Path
import subprocess
import sys
import time

from input_smoke import WM_KEYDOWN, WM_KEYUP, post_message
from render_smoke import SWP_NOZORDER, WM_CLOSE, capture_client, user32, wait_for_window


TITLE = "Unbiased Bob Engine Sandbox — nerd 0.1"
VK_SPACE, VK_CONTROL, VK_Z, VK_SHIFT, VK_W = 0x20, 0x11, 0x5A, 0x10, 0x57


def key(hwnd: int, virtual_key: int, scan_code: int, pressed: bool) -> None:
    key_data = 1 | (scan_code << 16) | (0 if pressed else 0xC0000000)
    post_message(hwnd, WM_KEYDOWN if pressed else WM_KEYUP, virtual_key, key_data)


def tap(hwnd: int, virtual_key: int, scan_code: int) -> None:
    key(hwnd, virtual_key, scan_code, True)
    time.sleep(0.1)
    key(hwnd, virtual_key, scan_code, False)
    time.sleep(0.4)


def require_focus(hwnd: int, pid: int, output: Path, stage: str) -> None:
    foreground = user32.GetForegroundWindow()
    owner, foreground_owner = wintypes.DWORD(), wintypes.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    user32.GetWindowThreadProcessId(foreground, ctypes.byref(foreground_owner))
    if owner.value != pid or foreground != hwnd:
        log = output / 'stdout.log'
        native_focus = [line for line in log.read_text(encoding='utf-8').splitlines()
                        if 'window focus changed' in line] if log.exists() else []
        diagnostic = dict(time_unix_s=time.time(),stage=stage,owned_hwnd=hwnd,expected_pid=pid,
                          owned_pid=owner.value,foreground_hwnd=foreground,foreground_pid=foreground_owner.value,
                          last_native_focus_event=native_focus[-1] if native_focus else None)
        (output / 'focus-loss.json').write_text(json.dumps(diagnostic,indent=2),encoding='utf-8')
        raise AssertionError(f'Desktop focus lost during {stage}; no further movement input sent. See focus-loss.json')


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--executable", type=Path, default=Path("target/release/engine-sandbox.exe"))
    parser.add_argument("--output-dir", type=Path, default=Path("artifacts/movement-smoke"))
    args = parser.parse_args()
    executable = args.executable.resolve()
    workspace = executable.parent.parent.parent
    output_dir = args.output_dir.resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    stdout_path = output_dir / "stdout.log"
    stderr_path = output_dir / "stderr.log"

    with stdout_path.open("wb") as stdout, stderr_path.open("wb") as stderr:
        process = subprocess.Popen(
            [str(executable)], cwd=workspace, stdout=stdout, stderr=stderr
        , env=native_env())
        try:
            hwnd = wait_for_window(TITLE, process, timeout=20)

            def guard(stage):
                if process.poll() is not None:
                    raise AssertionError('Movement test process exited during '+stage)
                require_focus(hwnd,process.pid,output_dir,stage)

            def pause(seconds,stage):
                deadline=time.monotonic()+seconds
                while time.monotonic()<deadline:
                    guard(stage)
                    time.sleep(min(.01,max(0,deadline-time.monotonic())))
                guard(stage)

            def press(virtual_key,scan_code,pressed):
                guard('key-'+str(virtual_key)+'-'+str(pressed))
                key(hwnd,virtual_key,scan_code,pressed)

            def wait_marker(marker,before=0):
                deadline=time.monotonic()+5
                while stdout_path.read_text(encoding='utf-8').count(marker)<=before:
                    guard('await-'+marker)
                    if time.monotonic()>deadline:
                        raise TimeoutError('Movement command not acknowledged: '+marker)
                    time.sleep(.01)

            def stance(virtual_key,scan_code,name):
                marker='character stance changed stance='+name
                before=stdout_path.read_text(encoding='utf-8').count(marker)
                press(virtual_key,scan_code,True)
                wait_marker(marker,before)
                pause(.1,'stance-'+name)
                press(virtual_key,scan_code,False)
                pause(.4,'settle-'+name)

            def capture(name,initial=False):
                if not initial:guard('before-capture-'+name)
                with (output_dir/'stages.jsonl').open('a',encoding='utf-8') as events:
                    events.write(json.dumps(dict(time_unix_s=time.time(),stage='capture-start',name=name))+'\n')
                capture_client(hwnd,output_dir/(name+'.png'),'textured',activate=initial)
                guard('after-capture-'+name)
                with (output_dir/'stages.jsonl').open('a',encoding='utf-8') as events:
                    events.write(json.dumps(dict(time_unix_s=time.time(),stage='capture-end',name=name))+'\n')

            time.sleep(1.5)
            if not user32.SetWindowPos(hwnd, 0, 180, 120, 960, 640, SWP_NOZORDER):
                raise OSError("Could not resize the UBE sandbox window")
            time.sleep(0.4)
            capture('standing',initial=True)

            stance(VK_CONTROL,0x1D,'Crouching')
            capture('crouching')
            stance(VK_Z,0x2C,'Prone')
            capture('prone')
            stance(VK_Z,0x2C,'Standing')

            press(VK_SPACE,0x39,True)
            wait_marker('character jumped')
            pause(.12,'jump-hold')
            press(VK_SPACE,0x39,False)
            capture('jumping')
            pause(1.,'jump-land')

            press(VK_W,0x11,True)
            press(VK_SHIFT,0x2A,True)
            wait_marker('character sprint state changed sprinting=true')
            pause(.7,'sprint-hold')
            capture('sprinting')
            press(VK_SHIFT,0x2A,False)
            press(VK_W,0x11,False)
            wait_marker('character sprint state changed sprinting=false')
            pause(.4,'sprint-stop')

            guard('close')
            post_message(hwnd, WM_CLOSE)
            return_code = process.wait(timeout=8)
            if return_code != 0:
                raise RuntimeError(f"UBE sandbox returned exit code {return_code}")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5)

    diagnostics = stdout_path.read_text(encoding="utf-8")
    for stance in ("Crouching", "Prone", "Standing"):
        expected = f"stance={stance}"
        if expected not in diagnostics:
            raise AssertionError(f"Movement diagnostics did not include {expected!r}")
    if diagnostics.count("character stance changed") != 3:
        raise AssertionError("Ctrl/Z did not produce exactly three stance transitions")
    if diagnostics.count("character jumped") != 1:
        raise AssertionError("Space did not produce exactly one grounded jump")
    if "character sprint state changed" not in diagnostics:
        raise AssertionError("Shift+W did not start a sprint")
    if "sprinting=true" not in diagnostics or "sprinting=false" not in diagnostics:
        raise AssertionError("Sprint start/stop diagnostics are incomplete")
    if stderr_path.read_text(encoding="utf-8").strip():
        raise AssertionError("UBE sandbox wrote to standard error")
    print("Windows input: Ctrl crouch, Z prone/stand, Space jump, Shift+W sprint/stop")
    print("Movement diagnostics and five gameplay captures verified")
    print("Clean shutdown: exit code 0")
    print(f"Evidence written to {output_dir}")
    subprocess.run([
        sys.executable, str(Path(__file__).with_name("interpolation_smoke.py")),
        "--executable", str(executable.with_name("engine-mutation-check.exe")),
        "--output-dir", str(output_dir / "interpolation"),
    ], check=True)



if __name__ == "__main__":
    main()
