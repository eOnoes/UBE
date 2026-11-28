"""Structural startup errors are fatal; model/sound asset failures remain responsive."""

from __future__ import annotations
from native_env import native_env

import argparse
import json
from pathlib import Path
import subprocess
import time
from render_smoke import wait_for_window,WM_CLOSE
from input_smoke import post_message
from window_capture import capture_client_image


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--executable", type=Path, default=Path("target/release/engine-sandbox.exe"))
    parser.add_argument("--output-dir", type=Path, default=Path("artifacts/startup-failure-smoke"))
    args = parser.parse_args()

    executable = args.executable.resolve()
    root = executable.parent.parent.parent
    output_dir = args.output_dir.resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    transform = {
        "translation": [0.0, 1.0, 0.0],
        "rotation": [0.0, 0.0, 0.0, 1.0],
        "scale": 1.0,
    }
    cases = {
        "missing-model": (
            {
                "version": 1,
                "entities": [
                    {
                        "id": 0,
                        "parent": None,
                        "transform": transform,
                        "model": "artifacts/startup-failure-smoke/does-not-exist.glb",
                    }
                ],
            },
            "does-not-exist.glb",
        ),
        "unsupported-version": (
            {
                "version": 999,
                "entities": [
                    {"id": 0, "parent": None, "transform": transform, "model": None}
                ],
            },
            "unsupported scene format version 999",
        ),
    }

    for name, (document, expected_error) in cases.items():
        scene_path = output_dir / f"{name}.scene.json"
        scene_path.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
        if name=="missing-model":
            stdout=output_dir/f"{name}-stdout.log";stderr=output_dir/f"{name}-stderr.log"
            with stdout.open('wb') as so,stderr.open('wb') as se:
                child=subprocess.Popen([str(executable),str(scene_path)],cwd=root,stdout=so,stderr=se,env=native_env())
                try:
                    hwnd=wait_for_window("Unbiased Bob Engine Sandbox — nerd 0.1",child,15);deadline=time.monotonic()+15
                    while expected_error not in stdout.read_text(encoding='utf-8') or 'renderer initialized' not in stdout.read_text(encoding='utf-8'):
                        if child.poll() is not None:raise AssertionError('Missing model killed runtime')
                        if time.monotonic()>deadline:raise TimeoutError('Missing contextual model failure')
                        time.sleep(.01)
                    time.sleep(.25);image=capture_client_image(hwnd).convert('RGB');image.save(output_dir/'missing-model-placeholder.png')
                    if sum(p[0]>100 and p[2]>100 and p[1]<60 for p in image.get_flattened_data())<100:raise AssertionError('Missing startup model has no visible checker')
                    if 'panicked at' in stderr.read_text(encoding='utf-8'):raise AssertionError('Missing model panicked')
                    post_message(hwnd,WM_CLOSE)
                    if child.wait(timeout=8)!=0:raise AssertionError('Placeholder runtime did not close cleanly')
                finally:
                    if child.poll() is None:child.kill();child.wait(timeout=5)
            print('missing-model: contextual failure, visible checker, runtime remains responsive and exits cleanly')
            continue
        result = subprocess.run(
            [str(executable), str(scene_path)],
            cwd=root,
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
         env=native_env())
        (output_dir / f"{name}-stdout.log").write_text(result.stdout, encoding="utf-8")
        (output_dir / f"{name}-stderr.log").write_text(result.stderr, encoding="utf-8")
        combined = result.stdout + result.stderr
        if result.returncode == 0:
            raise AssertionError(f"{name} unexpectedly started successfully")
        if expected_error not in combined:
            raise AssertionError(f"{name} did not report {expected_error!r}: {combined}")
        if "renderer initialized" in combined:
            raise AssertionError(f"{name} initialized a renderer before failing")
        print(f"{name}: contextual startup failure, no renderer initialized")

    invalid_audio = root / "assets/test/generated/invalid.wav"
    invalid_audio.parent.mkdir(parents=True,exist_ok=True)
    invalid_audio.write_bytes(b"not a wave file")
    audio_cases = {
        "missing-audio": (Path("test/generated/not-present.wav"), "not-present.wav"),
        "invalid-audio": (Path("test/generated/invalid.wav"), "invalid audio container"),
    }
    for name,(audio_path,expected_error) in audio_cases.items():
        stdout=output_dir/f"{name}-stdout.log";stderr=output_dir/f"{name}-stderr.log"
        with stdout.open('wb') as so,stderr.open('wb') as se:
            child=subprocess.Popen([str(executable),str(root/"assets/scenes/orbit.scene.json"),str(audio_path)],cwd=root,stdout=so,stderr=se,env=native_env())
            try:
                hwnd=wait_for_window("Unbiased Bob Engine Sandbox — nerd 0.1",child,15);deadline=time.monotonic()+15
                while expected_error not in stdout.read_text(encoding='utf-8') or 'renderer initialized' not in stdout.read_text(encoding='utf-8'):
                    if child.poll() is not None:raise AssertionError(f'{name} killed the runtime')
                    if time.monotonic()>deadline:raise TimeoutError(f'{name} has no expected contextual failure: '+stdout.read_text(encoding='utf-8')[-1200:])
                    time.sleep(.01)
                time.sleep(.2);image=capture_client_image(hwnd).convert('RGB');image.save(output_dir/f'{name}-responsive.png')
                green=sum(p[1]>40 and p[1]>p[0]*1.15 and p[1]>p[2]*1.1 for p in image.get_flattened_data())
                if green<100:raise AssertionError(f'{name} lost visible scene geometry')
                log=stdout.read_text(encoding='utf-8');err=stderr.read_text(encoding='utf-8')
                if 'panicked at' in err or 'footstep playback requested' in log:raise AssertionError(f'{name} did not remain silent')
                failures=[line for line in log.splitlines() if 'asset request failed' in line]
                if len(failures)!=1:raise AssertionError(f'{name} should report one asset failure, got {len(failures)}')
                if expected_error not in failures[0] or audio_path.as_posix() not in failures[0] or 'engine_audio::AudioClip' not in failures[0]:
                    raise AssertionError(f'{name} did not identify its expected audio resource failure: {failures[0]}')
                post_message(hwnd,WM_CLOSE)
                if child.wait(timeout=8)!=0:raise AssertionError(f'{name} failed clean shutdown')
            finally:
                if child.poll() is None:child.kill();child.wait(timeout=5)
        print(f'{name}: contextual silent asset failure, visible responsive scene, clean close')

    print(f"Evidence written to {output_dir}")


if __name__ == "__main__":
    main()
