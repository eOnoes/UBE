"""Exercise a game-only public API consumer in an owned native window."""
from __future__ import annotations
from native_env import native_env
import argparse
import json
from pathlib import Path
import subprocess
import time
from PIL import Image
from input_smoke import WM_KEYDOWN, WM_KEYUP, changed_ratio, post_message
from render_smoke import DEFAULT_BACKGROUND, WM_CLOSE, capture_client, user32, wait_for_window

MODES = ["spawn", "swap-model", "missing-model", "churn", "invalid-input", "reload", "oversized-texture"]

def press(hwnd, key, scan):
    post_message(hwnd, WM_KEYDOWN, key, 1 | (scan << 16))
    post_message(hwnd, WM_KEYUP, key, 1 | (scan << 16) | 0xC0000000)
    time.sleep(0.25)

def coverage(path):
    image = Image.open(path).convert("RGB")
    return sum(max(abs(p[c] - DEFAULT_BACKGROUND[c]) for c in range(3)) > 30 for p in image.get_flattened_data()) / (image.width * image.height)

def check(executable, mode, out):
    out.mkdir(parents=True, exist_ok=True)
    root = executable.parent.parent.parent
    if mode == "oversized-texture":
        from generate_oversized_glb import generate
        generate(root / "assets/test/generated/oversized.glb")
    signal = out / "start.signal"
    signal.unlink(missing_ok=True)
    stdout, stderr = out / "stdout.log", out / "stderr.log"
    with stdout.open("wb") as log_out, stderr.open("wb") as log_err:
        process = subprocess.Popen([str(executable), mode, "--start-signal", str(signal)], cwd=root, stdout=log_out, stderr=log_err, env=native_env())
        try:
            hwnd = wait_for_window("UBE Mutation Check - " + mode, process, 20)
            time.sleep(0.3)
            capture_client(hwnd, out / "before.png", "textured")
            signal.touch()
            deadline = time.monotonic() + 30
            captured = False
            reloaded = False
            while time.monotonic() < deadline:
                text = stderr.read_text(encoding="utf-8", errors="replace")
                if process.poll() is not None:
                    raise AssertionError(f"Consumer exited early ({process.returncode}): {text[-1200:]}")
                if "panicked at" in text or "accepted-bad" in text or "step=finished failed" in text:
                    raise AssertionError(text[-1200:])
                if f"mode={mode} step=rendered ok" in text and not captured:
                    capture_client(hwnd, out / "after.png", "geometry" if mode == "oversized-texture" else "textured")
                    captured = True
                if mode == "reload" and captured and not reloaded:
                    press(hwnd, 0x72, 0x3D)
                    press(hwnd, 0x74, 0x3F)
                    press(hwnd, 0x78, 0x43)
                    press(hwnd, 0x72, 0x3D)
                    reloaded = True
                if f"mode={mode} step=finished ok" in text and (mode != "reload" or "step=scene-replaced ok" in text):
                    break
                time.sleep(0.03)
            else:
                raise TimeoutError(f"Missing success markers for {mode}: {stderr.read_text(errors='replace')[-1200:]}")
            if not captured: raise AssertionError("No post-mutation render captured")
            if mode == "spawn":
                difference = changed_ratio(out / "before.png", out / "after.png")
                if difference < 0.01 or coverage(out / "after.png") <= coverage(out / "before.png"):
                    raise AssertionError("Spawn did not increase rendered geometry coverage")
            if mode == "oversized-texture":
                # The HUD must never stand in for surviving render geometry.
                image=Image.open(out / "after.png").convert("RGB")
                roi=image.crop((0,int(image.height*.3),image.width,int(image.height*.85)))
                retained_green=sum(p[1]>40 and p[1]>p[0]*1.15 and p[1]>p[2]*1.1 for p in roi.get_flattened_data())
                if retained_green<100:raise AssertionError(f"No retained textured reference outside HUD: {retained_green}")
                lines=[line for line in stdout.read_text(encoding="utf-8").splitlines() if 'WARN' in line and 'TextureTooLarge' in line]
                if len(lines)!=1:raise AssertionError(f"Expected one texture-limit warning, got {len(lines)}")
            if mode == "missing-model":
                lines = [line for line in stdout.read_text(encoding="utf-8").splitlines() if 'WARN' in line and 'does-not-exist.glb' in line]
                if len(lines) != 1: raise AssertionError(f"Expected one contextual missing-model warning, got {len(lines)}")
            post_message(hwnd, WM_CLOSE)
            code = process.wait(timeout=8)
            if code != 0: raise AssertionError(f"Consumer close exit code {code}")
            return {"mode":mode,"passed":True,"exit_code":code,"captured":captured}
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5)

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--executable',type=Path,default=Path('target/release/engine-mutation-check.exe'))
    parser.add_argument('--mode',choices=MODES,default='spawn')
    parser.add_argument('--all',action='store_true')
    parser.add_argument('--output-dir',type=Path,default=Path('artifacts/mutation-smoke'))
    args=parser.parse_args();exe=args.executable.resolve();results=[]
    for mode in MODES if args.all else [args.mode]:
        folder=args.output_dir.resolve()/exe.parent.name/mode
        try: row=check(exe,mode,folder)
        except Exception as e: row={"mode":mode,"passed":False,"error":str(e)}
        results.append(row);folder.mkdir(parents=True,exist_ok=True);(folder/'result.json').write_text(json.dumps(row,indent=2),encoding='utf-8');print(json.dumps(row),flush=True)
    raise SystemExit(0 if all(r['passed'] for r in results) else 1)
if __name__=='__main__': main()
