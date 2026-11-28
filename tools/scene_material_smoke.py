"""Normal Scene materials: independent overrides, strict reload and final lease release.

Windowed acceptance only: run while the owner's desktop is idle. Focus loss fails
the check; this script never clicks, moves the cursor or unlocks the desktop.
"""
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import re
import subprocess
import time
from pathlib import Path

from PIL import Image
from asset_root_smoke import changed
from debug_smoke import F3, F5, F9, press
from generate_resource_fixture import generate
from input_smoke import post_message
from model_pose_smoke import half_difference
from native_env import native_env
from render_smoke import SW_RESTORE, WM_CLOSE, user32, wait_for_window
from window_capture import capture_client_image

user32.GetForegroundWindow.restype = wintypes.HWND
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user32.GetWindowThreadProcessId.restype = wintypes.DWORD


def run(exe: Path, out: Path, focus_wait: float = 2) -> dict:
    if not 0 < focus_wait <= 120:
        raise ValueError('focus wait must be greater than zero and at most 120 seconds')
    out.mkdir(parents=True, exist_ok=True)
    root = generate(out / 'game-data', exe.parent / 'ube-asset.exe')
    for name in ['clear.signal', 'incompatible.signal', 'recover.signal', 'drop.signal', 'saved.scene.json']:
        (out / name).unlink(missing_ok=True)
    stdout, stderr = out / 'stdout.log', out / 'stderr.log'
    env = native_env({'UBE_ASSET_ROOT': str(root), 'UBE_SCENE_MATERIAL_SIGNALS': str(out)})
    with stdout.open('wb') as so, stderr.open('wb') as se:
        child = subprocess.Popen([str(exe), 'scene-materials'], cwd=out, env=env, stdout=so, stderr=se)

        def wait(path, marker, after=0):
            deadline = time.monotonic() + 25
            while marker not in path.read_text(encoding='utf-8')[after:]:
                if child.poll() is not None:
                    raise AssertionError(stderr.read_text(encoding='utf-8') + stdout.read_text(encoding='utf-8')[-1500:])
                if time.monotonic() > deadline:
                    raise TimeoutError(marker + ' ' + stdout.read_text(encoding='utf-8')[-1500:])
                time.sleep(.01)

        def require_focus():
            owner = wintypes.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
            if owner.value != child.pid or user32.GetForegroundWindow() != hwnd:
                raise AssertionError('Owned Scene-material window lost focus; repeat during an idle period')

        def key(code, marker):
            require_focus()
            after = len(stdout.read_text(encoding='utf-8'))
            press(hwnd, code)
            wait(stdout, marker, after)

        def inspector(visible):
            key(F3, 'debug inspector visibility changed visible=' + str(visible).lower())

        def capture(name):
            require_focus()
            time.sleep(.25)
            require_focus()
            capture_client_image(hwnd).save(out / (name + '.png'))

        def signal(name, marker):
            require_focus()
            (out / (name + '.signal')).touch()
            wait(stderr, marker)

        try:
            hwnd = wait_for_window('UBE Scene Material Check', child, 20)
            wait(stderr, 'SCENE_MATERIAL_READY')
            # Finding a newly rendered window does not establish foreground ownership.
            # Request normal activation once; do not click or bypass a refused request.
            user32.ShowWindow(hwnd, SW_RESTORE)
            requested = bool(user32.SetForegroundWindow(hwnd))
            if not requested:
                print('WAITING: select UBE Scene Material Check once; leave it in front until it closes', flush=True)
            deadline = time.monotonic() + focus_wait
            while user32.GetForegroundWindow() != hwnd:
                if time.monotonic() > deadline:
                    raise AssertionError(
                        'Windows did not activate the owned Scene-material window '
                        f'(request_accepted={requested}, expected_pid={child.pid}, '
                        f'foreground={user32.GetForegroundWindow()}); no input sent'
                    )
                time.sleep(.01)
            require_focus()
            time.sleep(3)
            capture('before')
            capture('settled')
            assert changed(out / 'before.png', out / 'settled.png') < .0005
            inspector(True)
            key(F5, 'debug scene saved')
            saved = out / 'saved.scene.json'
            good = saved.read_bytes()
            doc = json.loads(good)
            assert doc['version'] == 5
            overrides = [e for e in doc['entities'] if e.get('material')]
            assert len(overrides) == 1 and overrides[0].get('material_id')
            inspector(False)
            rejected = {}
            for path, diagnostic in [('uv.material.json', 'requires UV mask'),
                                     ('missing.material.json', 'missing.material.json')]:
                candidate = json.loads(good)
                override = next(e for e in candidate['entities'] if e.get('material'))
                override['material'] = path
                if path == 'uv.material.json':
                    override['material_id'] = json.loads((root / (path + '.meta')).read_text())['id']
                else:
                    override.pop('material_id', None)
                saved.write_text(json.dumps(candidate), encoding='utf-8')
                inspector(True)
                key(F9, diagnostic)
                assert 'SCENE_MATERIAL_RELOADED' not in stderr.read_text(encoding='utf-8')
                inspector(False)
                label = 'rejected-' + path.split('.')[0]
                capture(label)
                rejected[path] = changed(out / 'before.png', out / (label + '.png'))
                assert rejected[path] < .002, rejected
            saved.write_bytes(good)
            signal('clear', 'SCENE_MATERIAL_CLEARED')
            capture('cleared')
            cleared_left = half_difference(out / 'before.png', out / 'cleared.png', False)
            cleared_right = half_difference(out / 'before.png', out / 'cleared.png', True)
            assert cleared_left > .005 and cleared_right < .0005, (cleared_left, cleared_right)
            inspector(True)
            key(F9, 'debug scene loaded')
            wait(stderr, 'SCENE_MATERIAL_RELOADED')
            inspector(False)
            capture('reloaded')
            reloaded = changed(out / 'before.png', out / 'reloaded.png')
            assert reloaded < .002, reloaded
            signal('incompatible', 'SCENE_MATERIAL_INCOMPATIBLE')
            capture('incompatible')
            bad_left = half_difference(out / 'before.png', out / 'incompatible.png', False)
            bad_right = half_difference(out / 'before.png', out / 'incompatible.png', True)
            image = Image.open(out / 'incompatible.png').convert('RGB')
            magenta = sum(r > 150 and b > 150 and g < 50
                          for r, g, b in image.crop((0, 0, image.width // 2, image.height)).get_flattened_data())
            assert bad_left > .005 and bad_right < .0005 and magenta > 100, (bad_left, bad_right, magenta)
            signal('recover', 'SCENE_MATERIAL_RECOVERED')
            capture('recovered')
            recovered = changed(out / 'before.png', out / 'recovered.png')
            assert recovered < .002, recovered
            signal('drop', 'SCENE_MATERIAL_RELEASED')
            post_message(hwnd, WM_CLOSE)
            assert child.wait(timeout=8) == 0
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
    text = stderr.read_text(encoding='utf-8')
    assert 'panicked at' not in text
    final = re.search(r'SCENE_MATERIAL_RELEASED cpu=0 gpu=0 max_upload=(\d+)', text)
    assert final and int(final.group(1)) <= 128, text
    image = Image.open(out / 'before.png').convert('RGB')
    lp = image.getpixel((round(image.width * .33), image.height // 2))
    rp = image.getpixel((round(image.width * .67), image.height // 2))
    assert lp[1] > 190 and lp[0] < 100 and rp[0] > 190 and rp[1] < 100, (lp, rp)
    result = {'passed': True, 'scene_version': 5, 'saved_material_id': overrides[0]['material_id'],
              'rejected_candidates_difference': rejected, 'clear_left_difference': cleared_left,
              'clear_right_difference': cleared_right, 'reload_difference': reloaded,
              'incompatible_left_difference': bad_left, 'incompatible_right_difference': bad_right,
              'fallback_magenta_pixels': magenta, 'recovery_difference': recovered,
              'pending_observed': True, 'final_cpu_gpu_zero': True,
              'max_payload_bytes_per_frame': int(final.group(1)), 'clean_exit': True,
              'fixture_hashes': {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
                                 for p in root.iterdir() if p.is_file()}, 'markers': text.splitlines()}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    parser.add_argument('--focus-wait', type=float, default=2,
                        help='seconds to await normal/manual foreground ownership (maximum 120)')
    args = parser.parse_args()
    print(json.dumps(run(args.executable.resolve(), args.output_dir.resolve(), args.focus_wait), indent=2))
