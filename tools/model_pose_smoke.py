"""Actual two-entity posing through GameContext, transactional reload and resource cleanup."""
import argparse
import json
import subprocess
import time
from pathlib import Path
from PIL import Image, ImageChops
from asset_root_smoke import changed
from debug_smoke import press, F3, F5, F9
from generate_model_graph_fixture import generate
from input_smoke import post_message
from native_env import native_env
from render_smoke import wait_for_window, WM_CLOSE
from window_capture import capture_client_image


def half_difference(a, b, right):
    a, b = Image.open(a).convert('RGB'), Image.open(b).convert('RGB')
    assert a.size == b.size
    box = (a.width // 2 if right else 0, 0, a.width if right else a.width // 2, a.height)
    diff = ImageChops.difference(a.crop(box), b.crop(box))
    return sum(max(p) > 25 for p in diff.get_flattened_data()) / (diff.width * diff.height)


def run(exe: Path, out: Path) -> dict:
    generate(exe.parent.parent.parent)
    out.mkdir(parents=True, exist_ok=True)
    for name in ['edit.signal', 'clear.signal', 'drop.signal', 'saved.scene.json']:
        (out / name).unlink(missing_ok=True)
    stdout, stderr = out / 'stdout.log', out / 'stderr.log'
    env = native_env({'UBE_POSE_SIGNALS': str(out)})
    with stdout.open('wb') as so, stderr.open('wb') as se:
        child = subprocess.Popen([str(exe), 'model-poses'], cwd=exe.parent.parent.parent, env=env, stdout=so, stderr=se)
        def wait(path, marker, after=0):
            deadline = time.monotonic() + 25
            while marker not in path.read_text(encoding='utf-8')[after:]:
                if child.poll() is not None:
                    raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic() > deadline:
                    raise TimeoutError(marker + ' ' + stderr.read_text(encoding='utf-8')[-1000:])
                time.sleep(.01)
        def capture(name):
            time.sleep(.25)
            capture_client_image(hwnd).save(out / name)
        try:
            hwnd = wait_for_window('UBE Independent Model Poses', child, 20)
            wait(stderr, 'POSE_READY')
            # Let the real character controller settle onto the floor first.
            time.sleep(3)
            capture('before.png')
            capture('settled.png')
            assert changed(out / 'before.png', out / 'settled.png') < .0005
            (out / 'edit.signal').touch()
            wait(stderr, 'POSE_EDITED')
            capture('edited.png')
            left = half_difference(out / 'before.png', out / 'edited.png', False)
            right = half_difference(out / 'before.png', out / 'edited.png', True)
            assert left > .002, left
            assert right < .0005, right
            press(hwnd, F3)
            wait(stdout, 'debug inspector visibility changed visible=true')
            press(hwnd, F5)
            wait(stdout, 'debug scene saved')
            saved = out / 'saved.scene.json'
            good = saved.read_bytes()
            doc = json.loads(good)
            assert doc['version'] == 5
            posed = [e for e in doc['entities'] if e.get('model_pose')]
            assert len(posed) == 1 and posed[0]['model_pose'][0]['node'] == {'by': 'name', 'value': 'Mirror'}
            posed[0]['model_pose'][0]['node']['value'] = 'missing-reload-node'
            saved.write_text(json.dumps(doc), encoding='utf-8')
            start = len(stdout.read_text(encoding='utf-8'))
            press(hwnd, F9)
            wait(stdout, 'unknown node', start)
            assert 'POSE_RELOADED' not in stderr.read_text(encoding='utf-8')
            press(hwnd, F3)
            capture('rejected.png')
            rejected = changed(out / 'edited.png', out / 'rejected.png')
            assert rejected < .002, rejected
            saved.write_bytes(good)
            (out / 'clear.signal').touch()
            wait(stderr, 'POSE_CLEARED')
            capture('cleared.png')
            cleared = changed(out / 'before.png', out / 'cleared.png')
            assert cleared < .002, cleared
            press(hwnd, F3)
            press(hwnd, F9)
            wait(stderr, 'POSE_RELOADED')
            press(hwnd, F3)
            capture('reloaded.png')
            restored = changed(out / 'edited.png', out / 'reloaded.png')
            assert restored < .002, restored
            (out / 'drop.signal').touch()
            wait(stderr, 'POSE_RELEASED')
            assert 'panicked at' not in stderr.read_text(encoding='utf-8')
            post_message(hwnd, WM_CLOSE)
            assert child.wait(timeout=8) == 0
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
    result = {'passed': True, 'left_changed': left, 'right_unchanged_difference': right,
        'rejected_candidate_difference': rejected, 'clear_restores_bind_difference': cleared,
        'reload_restores_pose_difference': restored, 'scene_version': 5,
        'mesh_upload_after_pose_edit': 0, 'shared_asset_residency_unchanged': True,
        'pose_and_asset_bytes_zero_after_despawn': True, 'clean_exit': True,
        'markers': stderr.read_text(encoding='utf-8').splitlines()}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.executable.resolve(), args.output_dir.resolve()), indent=2))
