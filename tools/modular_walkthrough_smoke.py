"""Foreground-only modular kit input, door/collider save/reload and camera evidence.

Run from the owner-started desktop acceptance launcher while the PC is idle.
--validate-fixture performs no window or input operations.
"""
import argparse
import copy
import ctypes
from ctypes import wintypes
import json
import math
from pathlib import Path
import subprocess
import time

from PIL import Image, ImageStat
from input_smoke import WM_KEYDOWN, WM_KEYUP, post_message
from native_env import native_env
from render_smoke import SW_RESTORE, WM_CLOSE, user32, wait_for_window
from window_capture import capture_client_image

ROOT = Path(__file__).resolve().parent.parent
TITLE = 'UBE modular building kit'
SCANS = {0x72: 0x3D, 0x74: 0x3F, 0x78: 0x43, 0x45: 0x12, 0x44: 0x20, 0x56: 0x2F}
user32.GetForegroundWindow.restype = wintypes.HWND
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user32.GetWindowThreadProcessId.restype = wintypes.DWORD


def near(actual, expected):
    if isinstance(expected, list):
        assert isinstance(actual, list) and len(actual) == len(expected), (actual, expected)
        for a, b in zip(actual, expected):
            near(a, b)
    else:
        assert math.isfinite(actual) and abs(actual - expected) < 1e-5, (actual, expected)


def door_pairs(doc):
    assert doc['version'] == 5 and len(doc['entities']) == 348
    assert sum(bool(e.get('collider')) for e in doc['entities']) == 343
    roots = [e for e in doc['entities'] if e.get('model') == 'models/ModularBuilding.glb']
    assert len(roots) == 2
    pairs = []
    for root in roots:
        hinges = [e for e in doc['entities'] if e.get('parent') == root['id']
                  and not e.get('model') and not e.get('collider')]
        assert len(hinges) == 1
        colliders = [e for e in doc['entities'] if e.get('parent') == hinges[0]['id'] and e.get('collider')]
        assert len(colliders) == 1
        near(colliders[0]['collider']['half_extents'], [.55, 1.15, .04])
        near(colliders[0]['transform']['translation'], [.55, 1.15, 0])
        pairs.append((root, hinges[0]))
    return pairs


def check_doors(doc, opened):
    angle = -math.pi / 2 if opened else 0
    c, s = math.cos(angle), math.sin(angle)
    for root, hinge in door_pairs(doc):
        pose = root['model_pose']
        assert len(pose) == 1 and pose[0]['node'] == {'by': 'name', 'value': 'door_hinge'}
        near(pose[0]['local'], [[c, 0, -s, 0], [0, 1, 0, 0], [s, 0, c, 0], [-.55, .05, 0, 1]])
        near(hinge['transform']['translation'], [-.55, .05, 3])
        near(hinge['transform']['rotation'], [0, math.sin(angle / 2), 0, math.cos(angle / 2)])
        near(hinge['transform']['scale'], [1, 1, 1])


def difference(a, b):
    # Lower scene area excludes the game's changing door-status HUD.
    with Image.open(a) as first, Image.open(b) as second:
        assert first.size == second.size
        box = (0, first.height // 2, first.width, first.height)
        aa, bb = first.convert('RGB').crop(box), second.convert('RGB').crop(box)
        return sum(max(abs(x - y) for x, y in zip(p, q)) > 12
                   for p, q in zip(aa.get_flattened_data(), bb.get_flattened_data())) / (aa.width * aa.height)


def run(exe, out):
    out.mkdir(parents=True, exist_ok=True)
    scene = ROOT / 'artifacts/runtime/modular-kit.scene.json'
    # The owner-started launcher backs up and restores pre-existing runtime scenes.
    if scene.exists():
        raise AssertionError('Workspace scene must be backed up by desktop_acceptance.py before this check')
    stdout, stderr = out / 'stdout.log', out / 'stderr.log'
    with stdout.open('wb') as so, stderr.open('wb') as se:
        child = subprocess.Popen([str(exe)], cwd=ROOT, env=native_env(), stdout=so, stderr=se)

        def focus():
            pid = wintypes.DWORD()
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
            assert child.poll() is None and pid.value == child.pid and user32.GetForegroundWindow() == hwnd, \
                'Owned modular-kit window lost focus; no further input is allowed'

        def key(code, duration=.06, marker=None):
            focus()
            before = stdout.read_text(encoding='utf-8').count(marker) if marker else 0
            data = 1 | (SCANS[code] << 16)
            post_message(hwnd, WM_KEYDOWN, code, data)
            try:
                deadline = time.monotonic() + duration
                while time.monotonic() < deadline:
                    time.sleep(.01)
                    focus()
            finally:
                # Release only in this owned window, even when its focus was lost.
                post_message(hwnd, WM_KEYUP, code, data | 0xC0000000)
            if marker:
                deadline = time.monotonic() + 8
                while stdout.read_text(encoding='utf-8').count(marker) <= before:
                    focus()
                    if time.monotonic() > deadline:
                        raise TimeoutError('Modular kit did not acknowledge ' + marker)
                    time.sleep(.01)
            time.sleep(.25)
            focus()

        def save(label, opened):
            key(0x72)  # Inspector visible. INFO-only sample does not emit DEBUG visibility markers.
            key(0x74, marker='debug scene saved')
            doc = json.loads(scene.read_text(encoding='utf-8'))
            check_doors(doc, opened)
            (out / (label + '.scene.json')).write_bytes(scene.read_bytes())
            key(0x72)
            return doc

        def capture(label):
            time.sleep(.4)
            focus()
            image = capture_client_image(hwnd).convert('RGB')
            assert min(image.size) >= 200 and max(ImageStat.Stat(image).stddev) > 10
            magenta = sum(r > 180 and b > 180 and g < 60 for r, g, b in image.get_flattened_data())
            assert magenta < 100, 'Visible missing-resource placeholder in kit'
            image.save(out / (label + '.png'))

        try:
            hwnd = wait_for_window(TITLE, child, 20)
            user32.ShowWindow(hwnd, SW_RESTORE)
            user32.SetForegroundWindow(hwnd)  # One ordinary request; never force/click around a refusal.
            time.sleep(3)
            focus()
            save('closed', False)
            capture('closed')
            key(0x45)
            save('open', True)
            capture('open')
            key(0x72)
            key(0x78, marker='debug scene loaded')
            key(0x72)
            save('reloaded-closed', False)  # Plugin deliberately closes/rebinds both doors on reload.
            capture('reloaded-closed')
            closed_difference = difference(out / 'closed.png', out / 'reloaded-closed.png')
            assert closed_difference < .003, closed_difference
            # Exercise the real third-person movement and camera toggle after the fixed-view comparisons.
            key(0x44, duration=.5)
            capture('moved-third-person')
            movement_difference = difference(out / 'reloaded-closed.png', out / 'moved-third-person.png')
            assert movement_difference > .005, movement_difference
            key(0x56)  # Stable V cycle: ThirdPerson -> TopDown -> FirstPerson.
            capture('top-down')
            camera_difference = difference(out / 'moved-third-person.png', out / 'top-down.png')
            assert camera_difference > .005, camera_difference
            post_message(hwnd, WM_CLOSE)
            assert child.wait(timeout=8) == 0
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
            if scene.exists():
                assert scene.resolve().parent == (ROOT / 'artifacts/runtime').resolve() and not scene.is_symlink()
                (out / 'runtime-final.scene.json').write_bytes(scene.read_bytes())
                scene.unlink()  # This check admitted only an absent path before starting its own child.
    logs = stdout.read_text(encoding='utf-8') + stderr.read_text(encoding='utf-8')
    assert 'panicked at' not in logs and 'debug scene load failed' not in logs
    result = dict(passed=True, entities=348, colliders=343, saved_both_visual_and_collision_hinges=True,
                  reload_rebound_and_closed_both=True, closed_image_difference=closed_difference,
                  third_person_movement_difference=movement_difference, camera_difference=camera_difference,
                  clean_exit=True, physical_controller_and_owner_acceptance=False)
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


def validate_fixture():
    doc = json.loads((ROOT / 'assets/scenes/modular-kit.scene.json').read_text(encoding='utf-8'))
    # The authored fixture remains v4; the guard checks current saved v5 output.
    doc['version'] = 5
    for entity in doc['entities']:
        scale=entity['transform']['scale']
        if isinstance(scale,(int,float)):
            entity['transform']['scale']=[scale]*3
    pairs = door_pairs(doc)
    for root, _ in pairs:
        root['model_pose'] = [{'node': {'by': 'name', 'value': 'door_hinge'},
                               'local': [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [-.55, .05, 0, 1]]}]
    check_doors(doc, False)
    bad = copy.deepcopy(doc)
    door_pairs(bad)[0][1]['transform']['translation'][0] += 1
    try:
        check_doors(bad, False)
    except AssertionError:
        pass
    else:
        raise AssertionError('Validator accepted a mismatched collision hinge')
    print(json.dumps(dict(fixture_validator_passed=True, mismatched_hinge_rejected=True, native_windows_opened=False)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path)
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--validate-fixture', action='store_true')
    args = parser.parse_args()
    if args.validate_fixture:
        validate_fixture()
    else:
        if not args.executable or not args.output_dir:
            parser.error('--executable and --output-dir required for native execution')
        print(json.dumps(run(args.executable.resolve(), args.output_dir.resolve()), indent=2))
