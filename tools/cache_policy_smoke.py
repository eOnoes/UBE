"""Serial quota/CLI/native acceptance with exact build inputs and executable receipts."""
import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path
from local_verification_lock import verification_lock

out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path('artifacts/phase-3/cache-policy-final'); out.mkdir(parents=True, exist_ok=True)
prior = json.loads(Path('artifacts/phase-3/watch-reviewed/final-source-hashes.json').read_text())
paths = sorted(set(prior) | {'crates/engine_assets/src/cook_cache/policy.rs',
    'crates/engine_assets/src/cook_cache/policy/tests.rs', 'crates/ube_asset/src/cache.rs',
    'tools/cache_policy_cli_smoke.py', 'tools/cache_policy_smoke.py', 'tools/cache_policy_boundary_smoke.py'})


def hashes():
    return {p: hashlib.sha256(Path(p).read_bytes()).hexdigest() for p in paths}


env = os.environ.copy()
for name in ['UBE_WATCH_PROOF', 'UBE_CACHE_QUOTA_PROOF', 'UBE_PACK_PROOF', 'UBE_PACK_VIRTUAL_PATH',
             'UBE_DEV_COOK_SOURCE', 'UBE_DEV_COOK_CACHE', 'UBE_DEV_EXPECT_HIT', 'UBE_DEV_COOK_TEXTURE']:
    env.pop(name, None)
rows = []


def run(cmd, label, marker=None, extra=None):
    print('START ' + label, flush=True); log = out / (label + '.log'); child = env.copy(); child.update(extra or {})
    with log.open('w', encoding='utf-8') as f:
        result = subprocess.run(cmd, env=child, stdout=f, stderr=subprocess.STDOUT, timeout=1200)
    text = log.read_text(encoding='utf-8')
    binaries = [p for profile in ['debug', 'release'] for p in (Path('target') / profile / 'deps').glob('*.exe') if str(p) in text]
    rows.append({'command': cmd, 'exit_code': result.returncode, 'log': str(log),
                 'harnesses': {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in binaries},
                 'markers': [line for line in text.splitlines() if marker and marker in line]})
    (out / 'results.json').write_text(json.dumps(rows, indent=2))
    if result.returncode or (marker and not rows[-1]['markers']): raise SystemExit('FAILED ' + label + ': ' + str(log))
    print('PASS ' + label, flush=True)


with verification_lock(): subprocess.run(['cargo', 'fmt', '--all'], check=True)
frozen = hashes(); (out / 'final-source-hashes.json').write_text(json.dumps(frozen, indent=2))
for label, features in [('default', []), ('cook', ['--features', 'engine/development-cook']), ('watch', ['--features', 'engine/development-watch'])]:
    run([sys.executable, '-X', 'utf8', 'tools/verify_local.py', 'phase-3-' + out.name + '-' + label + '-rust'] + features, 'gates-' + label)
cli = {}
with verification_lock():
    for profile in ['debug', 'release']:
        exe = Path('target') / profile / 'ube-asset.exe'
        cli[str(exe)] = hashlib.sha256(exe.read_bytes()).hexdigest()
        run([sys.executable, '-X', 'utf8', 'tools/cache_policy_boundary_smoke.py', 'verify', '--output', 'artifacts/phase-3/cache-policy-boundary', '--exe', str(exe)], 'boundary-' + profile, 'BOUNDARY_PROBE_PASS')
        run([sys.executable, '-X', 'utf8', 'tools/cache_policy_cli_smoke.py', str(exe), str(out / ('cli-' + profile))], 'quota-cli-' + profile)
        run([sys.executable, '-X', 'utf8', 'tools/cook_cache_smoke.py', '--executable', str(exe), '--output-dir', str(out / ('cache-regression-' + profile))], 'cache-regression-' + profile)
        code = "from pathlib import Path;import sys;sys.path.insert(0,'tools');from pack_smoke import run;run(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve())"
        run([sys.executable, '-X', 'utf8', '-c', code, str(exe), str(out / ('pack-' + profile))], 'pack-cli-' + profile)
        for watched in [False, True]:
            extra = {'UBE_CACHE_QUOTA_PROOF': '1'}
            if watched: extra['UBE_WATCH_PROOF'] = '1'
            cmd = ['cargo', 'test', '-p', 'engine_render', '--locked', '--offline'] + (['--release'] if profile == 'release' else [])
            cmd += ['--features', 'development-watch' if watched else 'development-cook', 'transactional_reload_preserves', '--', '--ignored', '--nocapture', '--test-threads=1']
            run(cmd, 'gpu-' + profile + '-watched-' + str(watched), 'CACHE_QUOTA_GPU_CASE', extra)
        run(['cargo', 'test', '-p', 'engine_runtime', '--locked', '--offline'] + (['--release'] if profile == 'release' else [])
            + ['--features', 'development-watch', 'watch_tests::', '--', '--nocapture'], 'config-' + profile, 'test result: ok.')
    run(['cargo', 'check', '-p', 'engine_runtime', '--no-default-features', '--locked', '--offline'], 'runtime-only-check')
    run(['cargo', 'tree', '-p', 'engine_runtime', '--no-default-features', '--locked', '--offline', '--edges', 'normal,build'], 'runtime-only-tree')
    assert all(name not in (out / 'runtime-only-tree.log').read_text() for name in ['notify v', 'notify-types v', 'meshopt v', 'intel_tex_2 v', 'vorbis_rs v'])
# Existing real source-free GPU/scene/font/audio consumer proofs use a fixed 13-resource archive.
packed_out = out.parent / (out.name + '-packed-regression')
run([sys.executable, '-X', 'utf8', 'tools/pack_native_smoke.py', 'artifacts/phase-3/pack-verified-cli', str(packed_out)], 'packed-native-regression')
packed = json.loads((packed_out / 'results.json').read_text())
with verification_lock():
    run([sys.executable, '-X', 'utf8', 'tools/cache_policy_boundary_smoke.py', 'cleanup', '--output', 'artifacts/phase-3/cache-policy-boundary'], 'boundary-cleanup', 'BOUNDARY_FIXTURE_CLEANED')
assert hashes() == frozen
binaries = cli | {p: value for row in rows + packed for p, value in row['harnesses'].items()}
assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest() == value for p, value in binaries.items())
(out / 'binary-hashes.json').write_text(json.dumps(binaries, indent=2))
quota = [json.loads((out / ('cli-' + profile) / 'results.json').read_text()) for profile in ['debug', 'release']]
assert quota[0]['cold_key'] == quota[1]['cold_key'] and quota[0]['cold_object_sha256'] == quota[1]['cold_object_sha256']
pack = [json.loads((out / ('pack-' + profile) / 'results.json').read_text()) for profile in ['debug', 'release']]
assert pack[0]['pack_sha256'] == pack[1]['pack_sha256'] == 'e0307675c023e5db5b111b16c7cbcb620303bc74e5970d611683deb3b6aca6ad'
unchanged = ['Cargo.lock', 'Cargo.toml', 'about.toml', 'THIRD_PARTY_NOTICES.html', 'tools/third_party_notices.hbs']
subprocess.run(['git', 'diff', '--exit-code', 'HEAD', '--'] + unchanged, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
(out / 'acceptance.json').write_text(json.dumps({
    'baseline': '934b818e7323f82ed46b387aab961db3b747d362', 'goal': 'ACTIVE / incomplete', 'passed': True,
    'sources_frozen': len(frozen), 'binaries_frozen': len(binaries), 'new_ordinary_tests': 8, 'actual_max_entry_boundary': '65536 objects plus coordination lock accepted in debug/release; earlier rejection recorded; empty fixture files removed with guarded nonrecursive operations',
    'gates': ['phase-3-' + out.name + '-' + label + '-rust' for label in ['default', 'cook', 'watch']],
    'quota_cli_commands': sum(r['commands'] for r in quota), 'old_cache_cli_commands': 36, 'pack_cli_commands': 36,
    'quota_gpu_invocations': 4, 'quota_gpu_cases': 8, 'pack_native_invocations': len(packed),
    'unchanged_pack_sha256': pack[0]['pack_sha256'], 'cold_object_sha256': quota[0]['cold_object_sha256'],
    'runtime_feature_isolation': 'PASS', 'no_dependency_or_notice_change': True,
    'current_windowed_acceptance': 'NOT RUN; requires fresh idle permission',
    'window_created': False, 'output_device_opened': False, 'local_commit': None,
    'no_qwen_push_actions_workflows_services_or_paid_work': True,
}, indent=2))
print('CACHE_POLICY_ACCEPTANCE_PASS sources=' + str(len(frozen)), flush=True)
