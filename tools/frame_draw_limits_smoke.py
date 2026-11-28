"""Actual bounded graph expansion, steady storage reuse and once-per-episode warning."""
import argparse
import json
import re
import subprocess
import time
from pathlib import Path
from asset_root_smoke import changed
from generate_model_graph_fixture import generate
from input_smoke import post_message
from native_env import native_env
from render_smoke import wait_for_window, WM_CLOSE
from window_capture import capture_client_image


def run(exe: Path, out: Path) -> dict:
    generate(exe.parent.parent.parent)
    out.mkdir(parents=True, exist_ok=True)
    for name in ['request.signal', 'recover.signal', 'repeat.signal', 'view.txt']:
        (out / name).unlink(missing_ok=True)
    stdout, stderr = out / 'stdout.log', out / 'stderr.log'
    with stdout.open('wb') as so, stderr.open('wb') as se:
        child = subprocess.Popen([str(exe), 'graph-limits', str(out)], cwd=exe.parent.parent.parent, env=native_env(), stdout=so, stderr=se)
        def wait(marker):
            deadline = time.monotonic() + 25
            while marker not in stderr.read_text(encoding='utf-8'):
                if child.poll() is not None:
                    raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic() > deadline:
                    raise TimeoutError(marker)
                time.sleep(.01)
        try:
            hwnd = wait_for_window('UBE Model Graph Check', child, 20)
            wait('GRAPH_BOOTSTRAP')
            (out / 'request.signal').touch()
            wait('LIMITS_READY')
            time.sleep(.2)
            capture_client_image(hwnd).save(out / 'limited.png')
            (out / 'recover.signal').touch()
            wait('LIMITS_RECOVERED')
            time.sleep(.2)
            capture_client_image(hwnd).save(out / 'recovered.png')
            difference = changed(out / 'limited.png', out / 'recovered.png')
            assert difference < .002, difference
            (out / 'repeat.signal').touch()
            wait('LIMITS_REPEATED')
            time.sleep(.15)
            text = stderr.read_text(encoding='utf-8')
            assert 'panicked at' not in text and 'GRAPH_ERROR' not in text
            warnings = [x for x in stdout.read_text(encoding='utf-8').splitlines() if 'frame draw staging limited;' in x]
            assert len(warnings) == 2, warnings
            rows = re.findall(r'LIMITS_(READY|RECOVERED|REPEATED) draws=(\d+) limit=(\d+) examined=(\d+) cpu=(\d+) uniform=(\d+) gpu=(\d+) growths=(\d+)/(\d+)', text)
            assert len(rows) == 3, text
            for row in rows:
                _, draws, limit, examined, cpu, uniform, gpu, grows, uniform_grows = row
                assert 6 <= int(limit) < 384 and int(draws) <= int(limit) and int(examined) <= int(limit)
                assert int(cpu) <= 2048 and int(uniform) <= 4096 and int(gpu) <= 4096
                assert int(grows) == int(uniform_grows) == 0
            post_message(hwnd, WM_CLOSE)
            assert child.wait(timeout=8) == 0
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
    result = {'passed': True, 'requested_graph_instances': 384, 'bounded_records': rows,
        'configured_staging_budget_bytes': 2048, 'configured_uniform_budget_bytes': 4096,
        'steady_staging_and_uniform_growths': 0, 'limit_episode_warnings': len(warnings),
        'recovery_pixel_difference': difference, 'clean_exit': True}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


def run_facade(exe: Path, out: Path) -> dict:
    out.mkdir(parents=True, exist_ok=True)
    stdout, stderr = out / 'stdout.log', out / 'stderr.log'
    with stdout.open('wb') as so, stderr.open('wb') as se:
        child = subprocess.Popen([str(exe), 'frame-limits'], cwd=exe.parent.parent.parent, env=native_env(), stdout=so, stderr=se)
        try:
            hwnd = wait_for_window('UBE Frame Limits Facade', child, 20)
            deadline = time.monotonic() + 20
            while 'FACADE_LIMITS_READY' not in stderr.read_text(encoding='utf-8'):
                if child.poll() is not None:
                    raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic() > deadline:
                    raise TimeoutError('missing facade render stats')
                time.sleep(.01)
            text = stderr.read_text(encoding='utf-8')
            match = re.search(r'FACADE_LIMITS_READY draws=(\d+) limit=(\d+) cpu=(\d+) uniform=(\d+) gpu=(\d+) growths=0/0', text)
            assert match, text
            draws, limit, cpu, uniform, gpu = map(int, match.groups())
            assert 0 < draws == limit < 64 and cpu <= 1024 and uniform <= 4096 and gpu <= 4096
            image = capture_client_image(hwnd).convert('RGB')
            image.save(out / 'bounded.png')
            assert sum(p[1] > 40 and p[1] > p[0] * 1.15 and p[1] > p[2] * 1.1 for p in image.get_flattened_data()) > 100
            assert 'panicked at' not in text
            post_message(hwnd, WM_CLOSE)
            assert child.wait(timeout=8) == 0
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
    result = {'passed': True, 'app_config_budget_reaches_renderer': True, 'game_plugin_post_render_callback': True,
        'requested_scene_models': 64, 'staged_draws': draws, 'draw_limit': limit, 'retained_staging_bytes': cpu,
        'retained_uniform_bytes': uniform, 'gpu_uniform_bytes': gpu, 'warm_growths': 0, 'clean_exit': True}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    args = parser.parse_args()
    exe, out = args.executable.resolve(), args.output_dir.resolve()
    results = {'low_level': run(exe, out), 'facade': run_facade(exe.with_name('engine-mutation-check.exe'), out / 'facade')}
    (out / 'combined-results.json').write_text(json.dumps(results, indent=2), encoding='utf-8')
    print(json.dumps(results, indent=2))
