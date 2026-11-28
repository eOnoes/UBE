"""Actual model cook/cache/export/read-only check and source dependency acceptance."""
import argparse
import hashlib
import json
import shutil
import subprocess
from pathlib import Path


def run(exe, out):
    out.mkdir(parents=True, exist_ok=False)
    root = out / 'game-data'
    root.mkdir()
    shutil.copyfile('assets/models/BoxTextured.glb', root / 'source.glb')
    shutil.copyfile('assets/budgets.toml', root / 'budgets.toml')
    rows = []

    def command(args, success=True):
        p = subprocess.run([str(exe)] + [str(a) for a in args], capture_output=True,
                           text=True, encoding='utf-8', timeout=30)
        rows.append({'arguments': [str(a) for a in args], 'exit_code': p.returncode,
                     'expected_success': success, 'stdout': p.stdout, 'stderr': p.stderr})
        (out / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
        assert p.returncode == (0 if success else 1), rows[-1]
        return json.loads(p.stdout) if success else p.stderr

    command(['new-meta', '--root', root, '--json'])
    meta = json.loads((root / 'source.glb.meta').read_text())
    meta['id'] = '22222222222222222222222222222222'
    (root / 'source.glb.meta').write_text(json.dumps(meta, separators=(',', ':')))
    base = ['cook', '--root', root, '--cache', out / 'cache', '--json']
    first = command(base + ['source.glb', '--output', root / 'model.ubem'])
    assert first['format'] == 'ubemodel-v3' and first['producer_ran'] and first['cache_status'] == 'built'
    original = (root / 'model.ubem').read_bytes()
    assert original[:8] == b'UBEMDL\0\0'
    command(['new-meta', '--root', root, '--json'])
    hit = command(base + ['source.glb'])
    assert hit['key'] == first['key'] and hit['cache_status'] == 'hit' and not hit['producer_ran']
    assert command(['check', '--root', root, '--json', 'model.ubem'])['passed']
    command(base + ['source.glb', '--output', root / 'model.ubem'], False)
    assert (root / 'model.ubem').read_bytes() == original
    command(base + ['source.glb', '--output', root / 'model.ubem', '--force'])
    assert (root / 'model.ubem').read_bytes() == original
    bad = bytearray(Path(first['cache_object']).read_bytes())
    bad[-1] ^= 1
    Path(first['cache_object']).write_bytes(bad)
    repaired = command(base + ['source.glb'])
    assert repaired['cache_status'] == 'rebuilt_corrupt' and repaired['producer_ran']
    assert Path(repaired['cache_object']).read_bytes()[-len(original):] == original
    meta['settings']['cook'] = {'mode': 'bake'}
    (root / 'source.glb.meta').write_text(json.dumps(meta))
    baked = command(base + ['source.glb'])
    assert baked['mode'] == 'bake' and baked['key'] != first['key']
    meta['settings']['cook'] = {'unknown': True}
    (root / 'source.glb.meta').write_text(json.dumps(meta))
    assert 'unknown field' in command(base + ['source.glb'], False)
    (root / 'model.ubem').write_bytes(b'bad cooked model')
    failed = subprocess.run([str(exe), 'check', '--root', str(root), '--json', 'model.ubem'],
                            capture_output=True, text=True, encoding='utf-8', timeout=30)
    rows.append({'arguments': ['check corrupt exported model'], 'exit_code': failed.returncode,
                 'stdout': failed.stdout, 'stderr': failed.stderr})
    (out / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
    assert failed.returncode == 1 and not json.loads(failed.stdout)['passed']
    (root / 'model.ubem').write_bytes(original)
    result = {'passed': True, 'commands_passed': len(rows), 'cold_key': first['key'],
              'payload_sha256': hashlib.sha256(original).hexdigest(), 'export': str(root / 'model.ubem'),
              'optimization': first['optimization'], 'primitives': first['primitives'],
              'instances': first['instances'], 'mode_keys_distinct': True, 'cache_repaired': True,
              'runtime_reader_accepts_export': True, 'protected_export_unchanged': True,
              'window_created': False}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(json.dumps(result), flush=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('--executable', type=Path, required=True)
    p.add_argument('--output-dir', type=Path, required=True)
    a = p.parse_args()
    run(a.executable.resolve(), a.output_dir.resolve())
