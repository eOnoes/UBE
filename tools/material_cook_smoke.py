"""Real standalone material cook/cache/export/check with independent runtime-only resource root."""
import argparse
import hashlib
import json
import shutil
import struct
import subprocess
from pathlib import Path
from PIL import Image


def run(exe, out):
    out.mkdir(parents=True, exist_ok=False)
    root = out / 'game-data'
    root.mkdir()
    shutil.copyfile('assets/budgets.toml', root / 'budgets.toml')
    image = Image.new('RGBA', (8, 8))
    image.putdata([(x*32, y*32, (x+y)*16, 64+(x+y)*12) for y in range(8) for x in range(8)])
    image.save(root / 'albedo.png')
    binding = {'asset': {'id': '33333333333333333333333333333333', 'path': 'stale-hint.png'},
               'tex_coord': 1, 'sampler': {'wrap_u': 'mirror', 'wrap_v': 'clamp', 'mag': 'nearest', 'min': 'linear', 'mip': None}}
    doc = {'version': 1, 'base_color_factor': [.25, .5, .75, .9], 'base_color_texture': binding,
           'alpha_mode': 'mask', 'alpha_cutoff': .4, 'double_sided': True,
           'emissive_factor': [.8, .4, .2], 'emissive_texture': binding,
           'metallic_factor': .3, 'roughness_factor': .7, 'metallic_roughness_texture': binding,
           'normal_texture': binding, 'normal_scale': 2, 'occlusion_texture': binding, 'occlusion_strength': .6}
    source = root / 'surface.material.json'
    source.write_text(json.dumps(doc, separators=(',', ':')), encoding='utf-8')
    rows = []

    def command(args, success=True, failed_json=False):
        p = subprocess.run([str(exe)] + [str(a) for a in args], capture_output=True,
                           text=True, encoding='utf-8', timeout=30)
        rows.append({'arguments': [str(a) for a in args], 'exit_code': p.returncode,
                     'expected_success': success, 'stdout': p.stdout, 'stderr': p.stderr})
        (out / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
        assert p.returncode == (0 if success else 1), rows[-1]
        return json.loads(p.stdout) if success or failed_json else p.stderr

    command(['new-meta', '--root', root, '--json'])
    for name, identity in [('albedo.png', '3'*32), ('surface.material.json', '4'*32)]:
        path = root / (name + '.meta')
        meta = json.loads(path.read_text())
        meta['id'] = identity
        path.write_text(json.dumps(meta, separators=(',', ':')), encoding='utf-8')
    base = ['cook', '--root', root, '--cache', out / 'cache', '--json', 'surface.material.json']
    first = command(base + ['--output', root / 'surface.ubemat'])
    assert first['format'] == 'ubemat-v1' and first['images'] == 1 and first['required_uv_sets'] == 2
    assert first['producer_ran'] and first['cache_status'] == 'built'
    original = (root / 'surface.ubemat').read_bytes()
    assert original[:8] == b'UBEMAT\0\0'
    version, n, size = struct.unpack_from('<IIQ', original, 8)
    assert version == 1 and len(original) == 88+n+size
    assert hashlib.sha256(original[88:]).hexdigest().encode() == original[24:88]
    command(['new-meta', '--root', root, '--json'])
    hit = command(base)
    assert hit['key'] == first['key'] and hit['cache_status'] == 'hit' and not hit['producer_ran']
    assert command(['check', '--root', root, '--json', 'surface.ubemat'])['passed']
    command(base + ['--output', root / 'surface.ubemat'], False)
    assert (root / 'surface.ubemat').read_bytes() == original
    command(base + ['--output', root / 'surface.ubemat', '--force'])
    assert (root / 'surface.ubemat').read_bytes() == original
    bad = bytearray(Path(first['cache_object']).read_bytes()); bad[-1] ^= 1
    Path(first['cache_object']).write_bytes(bad)
    repaired = command(base)
    assert repaired['cache_status'] == 'rebuilt_corrupt' and repaired['producer_ran']
    assert Path(repaired['cache_object']).read_bytes()[-len(original):] == original
    runtime = out / 'runtime'
    runtime.mkdir()
    (runtime / 'surface.ubemat').write_bytes(original)
    shutil.copyfile(root / 'budgets.toml', runtime / 'budgets.toml')
    command(['new-meta', '--root', runtime, '--json'])
    assert command(['check', '--root', runtime, '--json', 'surface.ubemat'])['passed']
    assert set(p.name for p in runtime.iterdir()) == {'surface.ubemat', 'surface.ubemat.meta', 'budgets.toml'}
    Image.new('RGBA', (8, 8), (32, 64, 128, 255)).save(root / 'albedo.png')
    changed = command(base)
    assert changed['key'] != first['key'] and changed['producer_ran']
    path = root / 'surface.material.json.meta'
    meta = json.loads(path.read_text());meta['settings']['cook'] = {'unsupported': True}
    path.write_text(json.dumps(meta), encoding='utf-8')
    assert 'unsupported material' in command(base, False)
    meta['settings']['cook'] = {};path.write_text(json.dumps(meta), encoding='utf-8')
    doc['version'] = 2;source.write_text(json.dumps(doc), encoding='utf-8')
    assert 'version' in command(base, False)
    (root / 'surface.ubemat').write_bytes(b'bad material')
    assert not command(['check', '--root', root, '--json', 'surface.ubemat'], False, True)['passed']
    (root / 'surface.ubemat').write_bytes(original)
    result = {'passed': True, 'commands_passed': len(rows), 'cold_key': first['key'],
              'payload_sha256': hashlib.sha256(original).hexdigest(), 'runtime_export': str(runtime / 'surface.ubemat'),
              'shared_images': 1, 'image_bytes': first['stored_image_bytes'], 'id_first': True,
              'cache_hit_skips_producer': True, 'cache_repaired': True, 'source_invalidation': True,
              'source_free_runtime': True, 'protected_export_unchanged': True, 'window_created': False}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(json.dumps(result), flush=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('--executable', type=Path, required=True)
    p.add_argument('--output-dir', type=Path, required=True)
    a = p.parse_args()
    run(a.executable.resolve(), a.output_dir.resolve())
