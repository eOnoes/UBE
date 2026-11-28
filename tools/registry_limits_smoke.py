"""Actual default scan depth guard: CLI/startup rejection and transactional F9 recovery."""
from __future__ import annotations
import argparse
import json
import shutil
import subprocess
import time
from pathlib import Path
from asset_root_smoke import prepare, changed
from debug_smoke import press, F3, F9
from input_smoke import post_message
from native_env import native_env
from render_smoke import wait_for_window, WM_CLOSE
from window_capture import capture_client_image


def run(exe: Path, out: Path) -> dict:
    out.mkdir(parents=True, exist_ok=True)
    root = out / 'game-data'
    prepare(root, exe.parent.parent.parent / 'assets')
    save = out / 'reload.scene.json'
    shutil.copy2(root / 'scenes/root.scene.json', save)
    signal = out / 'unused.signal'
    signal.unlink(missing_ok=True)
    env = native_env({'UBE_FIXTURE_ROOT_PROFILE': 'explicit',
        'UBE_FIXTURE_ASSET_ROOT': str(root), 'UBE_FIXTURE_SAVE': str(save),
        'UBE_FIXTURE_SIGNAL': str(signal)})
    deep = root
    for _ in range(65):
        deep = deep / 'd'
    deep.mkdir(parents=True, exist_ok=True)
    before_meta = sorted(str(p.relative_to(root)) for p in root.rglob('*.meta'))
    for name, command in [('cli-limit', [str(exe.parent / 'ube-asset.exe'), 'new-meta', '--root', str(root), '--json']),
                          ('startup-limit', [str(exe), 'asset-root'])]:
        result = subprocess.run(command, cwd=out, env=env, capture_output=True, text=True, encoding='utf-8', timeout=20)
        (out / (name + '-stdout.log')).write_text(result.stdout, encoding='utf-8')
        (out / (name + '-stderr.log')).write_text(result.stderr, encoding='utf-8')
        text = result.stdout + result.stderr
        assert result.returncode != 0 and 'directory depth exceeds 64' in text, text[-1200:]
        assert 'panicked at' not in text and 'native window created' not in text and 'renderer initialized' not in text
        assert sorted(str(p.relative_to(root)) for p in root.rglob('*.meta')) == before_meta
    # Only remove the known empty leaf we just created; no recursive cleanup.
    deep.rmdir()
    stdout, stderr = out / 'stdout.log', out / 'stderr.log'
    with stdout.open('wb') as so, stderr.open('wb') as se:
        child = subprocess.Popen([str(exe), 'asset-root'], cwd=out, env=env, stdout=so, stderr=se)
        def wait(path: Path, marker: str, after: int = 0) -> None:
            deadline = time.monotonic() + 20
            while marker not in path.read_text(encoding='utf-8')[after:]:
                if child.poll() is not None:
                    raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic() > deadline:
                    raise TimeoutError(marker)
                time.sleep(.01)
        def picture(name: str) -> None:
            time.sleep(.3)
            capture_client_image(hwnd).save(out / name)
        try:
            hwnd = wait_for_window('UBE Asset Root Check - explicit', child, 20)
            wait(stdout, 'renderer initialized')
            # Wait for the real character/camera to settle before the strict stillness check.
            time.sleep(3)
            picture('before.png')
            picture('settled.png')
            assert changed(out / 'before.png', out / 'settled.png') < .0005
            deep.mkdir()
            press(hwnd, F3)
            wait(stdout, 'debug inspector visibility changed visible=true')
            start = len(stdout.read_text(encoding='utf-8'))
            press(hwnd, F9)
            wait(stdout, 'directory depth exceeds 64', start)
            assert 'ROOT_RELOADED' not in stderr.read_text(encoding='utf-8')
            press(hwnd, F3)
            wait(stdout, 'debug inspector visibility changed visible=false')
            picture('rejected.png')
            retained = changed(out / 'before.png', out / 'rejected.png')
            assert retained < .002, retained
            deep.rmdir()
            press(hwnd, F3)
            start = len(stderr.read_text(encoding='utf-8'))
            press(hwnd, F9)
            wait(stderr, 'ROOT_RELOADED', start)
            press(hwnd, F3)
            picture('recovered.png')
            recovered = changed(out / 'before.png', out / 'recovered.png')
            assert recovered < .002, recovered
            assert 'panicked at' not in stderr.read_text(encoding='utf-8')
            post_message(hwnd, WM_CLOSE)
            assert child.wait(timeout=8) == 0
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
    result = {'passed': True, 'default_depth': 64, 'cli_and_startup_reject_depth_65': True,
        'cli_failure_creates_no_sidecars': True, 'startup_depth_64_renders': True,
        'failed_registry_refresh_keeps_scene': True, 'repaired_refresh_publishes': True,
        'rejected_pixel_change': retained, 'recovered_pixel_change': recovered, 'clean_exit': True}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.executable.resolve(), args.output_dir.resolve()), indent=2))
