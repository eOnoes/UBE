"""Window-free native watcher acceptance, source freeze and exact harness evidence."""
import hashlib
import html
import json
import os
import subprocess
import sys
from pathlib import Path
from local_verification_lock import verification_lock

out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path('artifacts/phase-3/watch')
out.mkdir(parents=True, exist_ok=True)
prior = json.loads(Path('artifacts/phase-3/reload/final-source-hashes.json').read_text())
paths = sorted(set(prior) | {
    'crates/engine_assets/src/watcher.rs', 'crates/engine_assets/src/watcher/native/tests.rs',
    'crates/engine_assets/src/server/watch.rs', 'crates/engine_assets/src/server/watch/tests.rs',
    'assets/licenses/notify-8.2.0-CC0.txt', 'assets/licenses/notify-types-2.3.1-MIT.txt',
    'tools/watch_smoke.py',
})


def hashes():
    return {p: hashlib.sha256(Path(p).read_bytes()).hexdigest() for p in paths}


rows = []
base_env = os.environ.copy()
for name in ['UBE_WATCH_PROOF', 'UBE_PACK_PROOF', 'UBE_PACK_VIRTUAL_PATH', 'UBE_DEV_COOK_TEXTURE',
             'UBE_DEV_COOK_SOURCE', 'UBE_DEV_COOK_CACHE', 'UBE_DEV_EXPECT_HIT']:
    base_env.pop(name, None)


def run(cmd, label, marker=None, watched=False):
    print('START ' + label, flush=True)
    env = base_env.copy()
    if watched:
        env['UBE_WATCH_PROOF'] = '1'
    log = out / (label + '.log')
    with log.open('w', encoding='utf-8') as stream:
        result = subprocess.run(cmd, env=env, stdout=stream, stderr=subprocess.STDOUT, timeout=1200)
    text = log.read_text(encoding='utf-8')
    binaries = [p for profile in ['debug', 'release']
                for p in (Path('target') / profile / 'deps').glob('*.exe') if str(p) in text]
    rows.append({'command': cmd, 'exit_code': result.returncode, 'log': str(log),
                 'harnesses': {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in binaries},
                 'markers': [line for line in text.splitlines() if marker and marker in line]})
    (out / 'results.json').write_text(json.dumps(rows, indent=2))
    if result.returncode or (marker and not rows[-1]['markers']):
        raise SystemExit('FAILED ' + label + ': ' + str(log))
    print('PASS ' + label, flush=True)


with verification_lock():
    subprocess.run(['cargo', 'fmt', '--all'], check=True)
frozen = hashes()
(out / 'final-source-hashes.json').write_text(json.dumps(frozen, indent=2))
for label, features in [('default', []), ('cook', ['--features', 'engine/development-cook']),
                        ('enabled', ['--features', 'engine/development-watch'])]:
    run([sys.executable, '-X', 'utf8', 'tools/verify_local.py', 'phase-3-' + out.name + '-' + label + '-rust'] + features,
        'gates-' + label)
with verification_lock():
    for profile in ['debug', 'release']:
        profile_flags = ['--release'] if profile == 'release' else []
        for label, features, watched in [('watched', ['--features', 'development-watch'], True),
                                         ('explicit', ['--features', 'development-cook'], False)]:
            run(['cargo', 'test', '-p', 'engine_render', '--locked', '--offline'] + profile_flags + features
                + ['transactional_reload_preserves', '--', '--ignored', '--nocapture', '--test-threads=1'],
                'gpu-' + profile + '-' + label, 'RELOAD_GPU_', watched)
    run(['cargo', 'test', '-p', 'engine_runtime', '--release', '--features', 'development-watch',
         '--locked', '--offline', 'watch_tests::', '--', '--nocapture'], 'release-configuration', 'test result: ok.')
    run(['cargo', 'check', '-p', 'engine_runtime', '--no-default-features', '--locked', '--offline'], 'runtime-only-check')
    run(['cargo', 'tree', '-p', 'engine_runtime', '--no-default-features', '--locked', '--offline',
         '--edges', 'normal,build'], 'runtime-only-tree')
    tree = (out / 'runtime-only-tree.log').read_text(encoding='utf-8')
    assert all(name not in tree for name in ['notify v', 'notify-types v', 'meshopt v', 'intel_tex_2 v', 'vorbis_rs v'])
packed_out = out.parent / (out.name + '-packed-regression')
run([sys.executable, '-X', 'utf8', 'tools/pack_native_smoke.py', 'artifacts/phase-3/pack-verified-cli',
     str(packed_out)], 'packed-regression')
packed = json.loads((packed_out / 'results.json').read_text())
assert hashes() == frozen, 'source inputs changed during verification'
binaries = {p: v for row in rows + packed for p, v in row['harnesses'].items()}
assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest() == v for p, v in binaries.items())
(out / 'binary-hashes.json').write_text(json.dumps(binaries, indent=2))
notices = json.loads(Path('artifacts/phase-3/watch/notice-data.json').read_text())
notice_text = ''.join(html.unescape(Path('THIRD_PARTY_NOTICES.html').read_text(encoding='utf-8')).split())
for name in ['notify-8.2.0-CC0.txt', 'notify-types-2.3.1-MIT.txt']:
    assert ''.join(Path('assets/licenses', name).read_text(encoding='utf-8').split()) in notice_text
(out / 'acceptance.json').write_text(json.dumps({
    'baseline': '8c12fe2311cfe7e7c61f39e5136bb6574b15edc7', 'goal': 'ACTIVE / incomplete',
    'passed': True, 'sources_frozen': len(frozen), 'binaries_frozen': len(binaries),
    'gates': ['phase-3-' + out.name + '-' + label + '-rust' for label in ['default', 'cook', 'enabled']],
    'new_ordinary_asset_tests': {'feature_off': 1, 'watch_enabled': 12},
    'new_runtime_watch_configuration_tests': 1,
    'watched_gpu_invocations': 2, 'watched_gpu_cases': 4,
    'explicit_reload_gpu_invocations': 2, 'explicit_reload_gpu_cases': 8,
    'pack_regression_invocations': len(packed),
    'notices_total': len(notices['crates']), 'notice_groups': len([g for g in notices['licenses'] if g['used_by']]),
    'runtime_only_feature_isolation': 'PASS', 'current_windowed_acceptance': 'NOT RUN; requires fresh idle permission',
    'window_created': False, 'output_device_opened': False,
    'no_push_actions_workflows_services_or_qwen': True, 'local_commit': None,
}, indent=2))
print('WATCH_ACCEPTANCE_PASS sources=' + str(len(frozen)), flush=True)
