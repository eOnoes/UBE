"""Real CLI quota/recency/cleanup/publication guards and concurrent process checks."""
import argparse
import hashlib
import json
import os
import subprocess
import time
import shutil
from pathlib import Path
from PIL import Image


def run(exe, out):
    out.mkdir(parents=True, exist_ok=False)
    root = out / 'source'; root.mkdir()
    for name, color in [('a.png', (220, 24, 40, 255)), ('b.png', (24, 220, 40, 255)), ('c.png', (24, 40, 220, 255))]:
        Image.new('RGBA', (8, 8), color).save(root / name)
    shutil.copyfile('assets/budgets.toml', root / 'budgets.toml')
    cache = out / 'cache'; rows = []

    def command(args, success=True):
        p = subprocess.run([str(exe)] + list(map(str, args)), capture_output=True, text=True, encoding='utf-8', timeout=45)
        rows.append({'arguments': list(map(str, args)), 'exit_code': p.returncode, 'expected_success': success, 'stdout': p.stdout, 'stderr': p.stderr})
        (out / 'commands.json').write_text(json.dumps(rows, indent=2))
        assert p.returncode == (0 if success else 1), rows[-1]
        return json.loads(p.stdout) if success else p

    def cook(name, extra=(), success=True):
        return command(['cook', '--root', root, '--cache', cache, '--json', *extra, name], success)

    missing = out / 'missing-cache'
    assert not command(['cache-info', '--cache', missing, '--json'])['maintenance']['exists']
    assert not missing.exists()
    command(['new-meta', '--root', root, '--json'])
    for i, p in enumerate(sorted(root.glob('*.meta')), 1):
        meta = json.loads(p.read_text()); meta['id'] = f'{i:032x}'; p.write_text(json.dumps(meta, separators=(',', ':')))
    source_hashes = {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir() if p.is_file()}
    a = cook('a.png'); b = cook('b.png'); a_path = Path(a['cache_object']); b_path = Path(b['cache_object'])
    original = a_path.read_bytes(); os.utime(a_path, (time.time() - 200, time.time() - 200)); os.utime(b_path, (time.time() - 100, time.time() - 100))
    warm = cook('a.png'); assert warm['cache_status'] == 'hit' and not warm['producer_ran'] and a_path.read_bytes() == original
    c = cook('c.png', ['--cache-max-entries', '2']); assert a_path.exists() and not b_path.exists()
    assert c['cache_maintenance']['evicted_objects'] == 1 and c['cache_maintenance']['objects_after'] == 2
    (cache / 'notes.txt').write_text('unrelated data must survive')
    (cache / '.ube-cook-123-456.tmp').write_bytes(b'interrupted publication')
    before = command(['cache-info', '--cache', cache, '--json']); assert before['maintenance']['temporary_files'] == 1
    pruned = command(['cache-prune', '--cache', cache, '--cache-max-entries', '1', '--json'])
    assert pruned['maintenance']['reclaimed_temporaries'] == 1 and pruned['maintenance']['objects_after'] == 1
    assert (cache / 'notes.txt').read_text() == 'unrelated data must survive'
    export = out / 'protected.dds'; export.write_bytes(b'previous protected output'); export_hash = hashlib.sha256(export.read_bytes()).hexdigest()
    failed = cook('b.png', ['--cache-max-bytes', '1', '--output', export, '--force'], False)
    assert 'single cook object' in failed.stderr and hashlib.sha256(export.read_bytes()).hexdigest() == export_hash
    command(['cache-prune', '--cache', missing, '--cache-max-entries', '0', '--json'], False); assert not missing.exists()
    cook('a.png', ['--cache-max-entries', '1', '--cache-max-entries', '2'], False)
    # One shared cache, two independent CLI processes. Exported payloads own their bytes.
    jobs = []
    for name in ['a.png', 'b.png']:
        output = out / (name + '.dds')
        args = ['cook', '--root', root, '--cache', cache, '--cache-max-entries', '1', '--output', output, '--json', name]
        jobs.append((subprocess.Popen([str(exe)] + list(map(str, args)), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding='utf-8'), args, output))
    for job, args, output in jobs:
        stdout, stderr = job.communicate(timeout=45)
        rows.append({'arguments': list(map(str, args)), 'exit_code': job.returncode, 'stdout': stdout, 'stderr': stderr, 'concurrent': True})
        (out / 'commands.json').write_text(json.dumps(rows, indent=2)); assert job.returncode == 0, rows[-1]
        report = json.loads(stdout); assert report['cache_maintenance']['objects_after'] <= 1 and output.read_bytes()[:4] == b'DDS '
    info = command(['cache-info', '--cache', cache, '--cache-max-entries', '1', '--json']); assert info['maintenance']['within_limits']
    # Guarded junction fixture: maintenance must preserve both link and outside contents.
    foreign = out / 'foreign'; foreign.mkdir(); (foreign / 'important.txt').write_text('preserve outside cache')
    junction = cache / ('0' * 64 + '.ubec')
    quote = lambda p: "'" + str(p.resolve()).replace("'", "''") + "'"
    script = 'New-Item -ItemType Junction -Path ' + quote(junction) + ' -Target ' + quote(foreign) + ' | Out-Null'
    p = subprocess.run(['powershell.exe', '-NoProfile', '-NonInteractive', '-Command', script], capture_output=True, text=True, timeout=20, creationflags=subprocess.CREATE_NO_WINDOW)
    assert p.returncode == 0, p.stderr
    failed = command(['cache-prune', '--cache', cache, '--cache-max-entries', '1', '--json'], False)
    assert json.loads(failed.stdout)['maintenance']['unsafe_entries'] == 1
    assert junction.is_dir() and (foreign / 'important.txt').read_text() == 'preserve outside cache'
    # Remove only this verified owned junction, never its target or a directory tree.
    assert junction.parent.resolve() == cache.resolve() and junction.resolve() == foreign.resolve()
    junction.rmdir(); assert (foreign / 'important.txt').exists()
    old_bundle = out / 'assets.pak'; old_bundle.write_bytes(b'protected previous bundle')
    rejected_pack = command(['pack', '--root', root, '--cache', cache, '--cache-max-bytes', '1', '--output', old_bundle, '--force', '--json'], False)
    assert 'single cook object' in rejected_pack.stderr
    assert old_bundle.read_bytes() == b'protected previous bundle'
    command(['pack', '--root', root, '--cache', cache, '--cache-max-entries', '1', '--output', old_bundle, '--force', '--json'])
    command(['check-pack', '--json', old_bundle])
    assert command(['cache-info', '--cache', cache, '--cache-max-entries', '1', '--json'])['maintenance']['objects_after'] == 1
    cleared = command(['cache-prune', '--cache', cache, '--cache-max-idle-secs', '0', '--json']); assert cleared['maintenance']['objects_after'] == 0
    assert {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir() if p.is_file()} == source_hashes
    result = {'passed': True, 'commands': len(rows), 'source_hashes': source_hashes, 'sources_unchanged': True, 'warm_object_bytes_unchanged': True, 'cold_key': a['key'], 'cold_object_sha256': hashlib.sha256(original).hexdigest(),
              'concurrent_processes_bounded': True, 'junction_and_foreign_contents_preserved': True, 'failed_export_and_bundle_preserved': True,
              'bundle_sha256': hashlib.sha256(old_bundle.read_bytes()).hexdigest(), 'window_created': False}
    (out / 'results.json').write_text(json.dumps(result, indent=2)); print(json.dumps(result), flush=True)
    return result


if __name__ == '__main__':
    p = argparse.ArgumentParser(); p.add_argument('exe', type=Path); p.add_argument('output', type=Path); a = p.parse_args()
    run(a.exe.resolve(), a.output.resolve())
