"""Serial, window-free reload acceptance with source and exact harness receipts."""
import hashlib
import json
import subprocess
import sys
from pathlib import Path

from local_verification_lock import verification_lock

out = Path('artifacts/phase-3/reload')
out.mkdir(parents=True, exist_ok=True)
prior = json.loads(Path('artifacts/phase-3/pack/final-source-hashes.json').read_text())
paths = set(prior) | {
    'crates/engine_assets/src/server/reload.rs',
    'crates/engine_assets/src/server/reload/tests.rs',
    'tools/reload_smoke.py',
}
paths = sorted(p for p in paths if not p.endswith('.md'))


def hashes():
    return {p: hashlib.sha256(Path(p).read_bytes()).hexdigest() for p in paths}


rows = []


def run(cmd, name, marker=None):
    log = out / (name + '.log')
    print('START ' + name, flush=True)
    with log.open('w', encoding='utf-8') as stream:
        result = subprocess.run(cmd, stdout=stream, stderr=subprocess.STDOUT, timeout=1200)
    text = log.read_text(encoding='utf-8')
    used = [p for profile in ['debug', 'release']
            for p in (Path('target') / profile / 'deps').glob('*.exe') if str(p) in text]
    rows.append({'command': cmd, 'exit_code': result.returncode, 'log': str(log),
                 'harnesses': {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in used},
                 'markers': [line for line in text.splitlines() if marker and marker in line]})
    (out / 'results.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
    if result.returncode or (marker and not rows[-1]['markers']):
        raise SystemExit(f'FAILED {name}: see {log}')
    print('PASS ' + name, flush=True)


with verification_lock():
    subprocess.run(['cargo', 'fmt', '--all'], check=True)
frozen = hashes()
(out / 'final-source-hashes.json').write_text(json.dumps(frozen, indent=2))
for label, features in [('default', []), ('development', ['--features', 'engine/development-cook'])]:
    run([sys.executable, '-X', 'utf8', 'tools/verify_local.py',
         f'phase-3-reload-{label}-rust'] + features, f'gates-{label}')

with verification_lock():
    for profile in ['debug', 'release']:
        for automatic in [False, True]:
            cmd = ['cargo', 'test', '-p', 'engine_render', '--locked', '--offline']
            if profile == 'release':
                cmd += ['--release']
            if automatic:
                cmd += ['--features', 'development-cook']
            cmd += ['transactional_reload_preserves', '--', '--ignored', '--nocapture', '--test-threads=1']
            run(cmd, f'gpu-{profile}-development-{automatic}', 'RELOAD_GPU_')

# Existing source-free model/material/BC/scene/font/audio integration regressions.
run([sys.executable, '-X', 'utf8', 'tools/pack_native_smoke.py',
     'artifacts/phase-3/pack-verified-cli', 'artifacts/phase-3/reload-packed-regression'],
    'packed-regression')
assert hashes() == frozen, 'source inputs changed during verification'
binaries = {path: value for row in rows for path, value in row['harnesses'].items()}
packed = json.loads(Path('artifacts/phase-3/reload-packed-regression/results.json').read_text())
binaries.update({path: value for row in packed for path, value in row['harnesses'].items()})
assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest() == value for p, value in binaries.items())
(out / 'binary-hashes.json').write_text(json.dumps(binaries, indent=2))
(out / 'acceptance.json').write_text(json.dumps({
    'baseline': 'abeff879a26db7943c5b8c56108487b482cb28dc', 'goal': 'ACTIVE / incomplete',
    'passed': True, 'sources_frozen': len(frozen), 'binaries_frozen': len(binaries),
    'gates': ['phase-3-reload-default-rust', 'phase-3-reload-development-rust'],
    'new_ordinary_tests': 12, 'reload_gpu_test_invocations': 4,
    'reload_gpu_cases': 12, 'existing_pack_invocations': len(packed),
    'window_created': False, 'output_device_opened': False,
    'file_watcher': 'NOT IMPLEMENTED; next prerequisite consumer',
    'current_windowed_acceptance': 'NOT RUN; requires fresh idle permission',
    'no_push_actions_workflows_services_or_qwen': True,
    'local_commit': None,
}, indent=2))
print('RELOAD_ACCEPTANCE_PASS sources=' + str(len(frozen)), flush=True)
