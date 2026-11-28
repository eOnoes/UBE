"""Real native resource churn, fixed-duration release run; never opens a window/audio device."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time
from local_verification_lock import verification_lock


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inputs():
    names = subprocess.check_output(
        ['git', 'ls-files', '--cached', '--others', '--exclude-standard'], text=True
    ).splitlines()
    return {name: digest(Path(name)) for name in names
            if Path(name).suffix in {'.rs', '.wgsl', '.toml', '.lock', '.py'}
            and not name.startswith('.github/')}


def run(output):
    output.mkdir(parents=True, exist_ok=False)
    env = {k: v for k, v in os.environ.items() if not k.startswith('UBE_')}
    with verification_lock():
        frozen = inputs()
        (output / 'inputs.json').write_text(json.dumps(frozen, indent=2))
        rows = []
        for label, profile, seconds, warmup in [('debug-short', 'debug', 5, 2),
                                                ('release-short', 'release', 5, 2),
                                                ('release-600', 'release', 600, 20)]:
            exe = Path('target', profile, 'engine-stress.exe').resolve()
            before = digest(exe)
            report = output / (label + '.json')
            command = [str(exe), '--churn-seconds', str(seconds), '--churn-warmup',
                       str(warmup), '--churn-root', str(output / label), '--output', str(report)]
            print('START ' + label, flush=True)
            start = time.monotonic()
            with (output / (label + '.log')).open('w', encoding='utf-8') as log:
                child = subprocess.Popen(command, env=env, stdout=subprocess.PIPE,
                                         stderr=subprocess.STDOUT, text=True)
                try:
                    for line in child.stdout:
                        log.write(line)
                        log.flush()
                        if 'CHURN_HEARTBEAT' in line:
                            print(label + ' ' + line.strip(), flush=True)
                    code = child.wait(timeout=30)
                finally:
                    if child.poll() is None:
                        child.terminate()
                        child.wait(timeout=30)
            row = {'label': label, 'command': command, 'exit_code': code,
                   'wall_seconds': time.monotonic() - start, 'executable_sha256': before}
            rows.append(row)
            (output / 'results.json').write_text(json.dumps(rows, indent=2))
            assert code == 0, (label, output / (label + '.log'))
            data = json.loads(report.read_text())
            assert data['passed'] and data['measured_seconds'] >= seconds
            assert data['measured_cycles'] > 0 and data['final_cpu_gpu_bytes'] == [0, 0]
            assert data['max_cache_objects'] <= 8 and data['max_cache_bytes'] <= 128 * 1024
            assert data['cache_hits'] > 0 and data['cache_evictions'] > 0
            assert data['watched_recoveries'] > 0 and data['failed_reload_preservations'] > 0
            assert data['partial_commits'] > 0 and data['cancelled_leases'] > 0
            assert data['reused_payload_bytes'] > 0
            assert not data['window_created'] and not data['output_device_opened']
            assert data['physical_trend_evaluated'] == (seconds >= 180)
            assert data['ten_minute_run'] == (seconds >= 600)
            assert digest(exe) == before and inputs() == frozen
            print(label + ' PASS cycles=' + str(data['measured_cycles']), flush=True)
        (output / 'acceptance.json').write_text(json.dumps({
            'passed': True, 'native_runs': 3, 'measured_release_seconds': 600,
            'unchanged_inputs': len(frozen), 'window_created': False,
            'output_device_opened': False, 'minimum_pc_certified': False}, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('output', type=Path)
    run(parser.parse_args().output.resolve())
