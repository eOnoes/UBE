"""Actual 65536-object inventory boundary; owns only guarded empty fixture files."""
import argparse
import json
import stat
import subprocess
from pathlib import Path

p = argparse.ArgumentParser(); p.add_argument('mode', choices=['prepare', 'verify', 'cleanup'])
p.add_argument('--exe', type=Path); p.add_argument('--output', required=True, type=Path)
p.add_argument('--expect-rejected', action='store_true'); a = p.parse_args()
repo = Path(__file__).resolve().parent.parent
out = a.output.resolve(); assert out.is_relative_to((repo / 'artifacts').resolve()) and out.name.startswith('cache-policy-boundary')
folder = out / 'objects'; count = 65536
if a.mode == 'prepare':
    out.mkdir(parents=True, exist_ok=False); folder.mkdir()
    for i in range(count):
        (folder / (f'{i:064x}' + '.ubec')).touch(exist_ok=False)
        if (i + 1) % 8192 == 0: print('PREPARED ' + str(i + 1), flush=True)
    (out / 'fixture.json').write_text(json.dumps({'objects': count, 'empty_fixture_files': True}))
elif a.mode == 'verify':
    assert a.exe and folder.resolve().parent == out
    r = subprocess.run([str(a.exe.resolve()), 'cache-info', '--cache', str(folder), '--cache-max-entries', str(count), '--json'], capture_output=True, text=True, encoding='utf-8', timeout=90)
    report = {'exit_code': r.returncode, 'stdout': r.stdout, 'stderr': r.stderr, 'expected_rejected': a.expect_rejected}
    (out / ('before-fix.json' if a.expect_rejected else a.exe.parent.name + '-verified.json')).write_text(json.dumps(report, indent=2))
    if a.expect_rejected:
        assert r.returncode == 1 and 'cache inventory exceeds 65536' in r.stderr
    else:
        result = json.loads(r.stdout)['maintenance']
        assert r.returncode == 0 and result['objects_after'] == count and result['within_limits']
    print('BOUNDARY_PROBE_PASS accepted=' + str(not a.expect_rejected), flush=True)
else:
    assert folder.resolve().parent == out and folder.name == 'objects'
    owned = [folder / (f'{i:064x}' + '.ubec') for i in range(count)] + [folder / '.ube-cook.lock']
    assert set(folder.iterdir()) == set(owned)
    for item in owned:
        metadata = item.lstat()
        assert item.parent == folder and stat.S_ISREG(metadata.st_mode) and metadata.st_size == 0
        assert not item.is_symlink() and not (getattr(metadata, 'st_file_attributes', 0) & 0x400)
    for item in owned: item.unlink()
    folder.rmdir()
    (out / 'cleanup.json').write_text(json.dumps({'deleted_empty_owned_fixture_files': len(owned), 'recursive_delete_used': False, 'outside_data_touched': False}))
    print('BOUNDARY_FIXTURE_CLEANED files=' + str(len(owned)), flush=True)
