"""Real CLI collision modes/cache/legacy checks; never creates a native window."""
import argparse, base64, hashlib, json, shutil, struct, subprocess
from pathlib import Path

GOLDEN_V2 = 'b6eaba5a496b20f4a64f12046aed7f7cd61080c55203d8d15cfbe76a9bdad134'
GOLDEN_V3 = 'e418570e1a809b16aadc23b7e7bedd16ef1b7b8dd0f604fd22bfa210d865c17e'
GOLDEN_V1 = '9dcb6922ef03e289cd1cc71349b4e993fabcdda3d6c59347c53b555be06ef80e'


def run(exe, out):
    out.mkdir(parents=True, exist_ok=False)
    root = out / 'sources'; root.mkdir(); rows = []
    shutil.copyfile('assets/models/BoxTextured.glb', root / 'cube.glb')
    shutil.copyfile('crates/engine_assets/tests/fixtures/model-v2.ubem', root / 'legacy-v2.ubem')
    shutil.copyfile('assets/budgets.toml', root / 'budgets.toml')
    shutil.copyfile('crates/engine_assets/tests/fixtures/model-v1.ubem', root / 'legacy.ubem')
    points = [(0., 0., 0.), (1., 0., 0.), (0., 1., 0.)]
    payload = b''.join(struct.pack('<fff', *v) for v in points + [(0., 0., 1.)] * 3) + struct.pack('<HHH', 0, 1, 2)
    doc = {'asset': {'version': '2.0'}, 'scene': 0, 'scenes': [{'nodes': [0]}],
           'nodes': [{'mesh': 0}], 'meshes': [{'primitives': [{'attributes': {'POSITION': 0, 'NORMAL': 1}, 'indices': 2}]}],
           'buffers': [{'byteLength': len(payload), 'uri': 'data:application/octet-stream;base64,' + base64.b64encode(payload).decode()}],
           'bufferViews': [{'buffer': 0, 'byteOffset': 0, 'byteLength': 36}, {'buffer': 0, 'byteOffset': 36, 'byteLength': 36}, {'buffer': 0, 'byteOffset': 72, 'byteLength': 6}],
           'accessors': [{'bufferView': 0, 'componentType': 5126, 'count': 3, 'type': 'VEC3', 'min': [0, 0, 0], 'max': [1, 1, 0]},
                         {'bufferView': 1, 'componentType': 5126, 'count': 3, 'type': 'VEC3'},
                         {'bufferView': 2, 'componentType': 5123, 'count': 3, 'type': 'SCALAR'}]}
    (root / 'plane.gltf').write_text(json.dumps(doc), encoding='utf-8')
    source_hashes = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir()}

    def command(args, success=True):
        r = subprocess.run([str(exe)] + list(map(str, args)), capture_output=True,
                           text=True, encoding='utf-8', timeout=45)
        rows.append({'arguments': list(map(str, args)), 'exit_code': r.returncode,
                     'expected_success': success, 'stdout': r.stdout, 'stderr': r.stderr})
        (out / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
        assert r.returncode == (0 if success else 1), rows[-1]
        return json.loads(r.stdout) if success else r.stderr

    command(['new-meta', '--root', root, '--json'])
    metas = {name: json.loads((root / (name + '.meta')).read_text()) for name in ['cube.glb', 'plane.gltf']}
    for i, (name, meta) in enumerate(metas.items()):
        meta['id'] = str(i + 1) * 32
        (root / (name + '.meta')).write_text(json.dumps(meta), encoding='utf-8')
    original_metas = {name: (root / (name + '.meta')).read_bytes() for name in metas}
    base = ['cook', '--root', root, '--cache', out / 'cache', '--json']
    target = out / 'cube.ubem'
    cold = command(base + ['cube.glb', '--output', target])
    data = target.read_bytes()
    assert struct.unpack_from('<I', data, 8)[0] == 3
    assert hashlib.sha256(data).hexdigest() == GOLDEN_V3
    assert cold['collision_primitives'] == cold['collision_trimeshes'] == cold['collision_hulls'] == 1
    assert cold['collision_status'] == [{'triangle': 'ready', 'hull': 'ready'}]
    warm = command(base + ['cube.glb'])
    assert warm['key'] == cold['key'] and warm['cache_status'] == 'hit' and not warm['producer_ran']
    independent = command(['cook', '--root', root, '--cache', out / 'independent-cache', '--json', 'cube.glb', '--output', out / 'independent.ubem'])
    assert independent['producer_ran'] and (out / 'independent.ubem').read_bytes() == data
    command(base + ['cube.glb', '--output', target], False)
    assert target.read_bytes() == data
    assert command(['check', '--root', root, '--json', 'legacy.ubem'])['passed']
    assert hashlib.sha256((root / 'legacy.ubem').read_bytes()).hexdigest() == GOLDEN_V1
    assert command(['check', '--root', root, '--json', 'legacy-v2.ubem'])['passed']
    assert hashlib.sha256((root / 'legacy-v2.ubem').read_bytes()).hexdigest() == GOLDEN_V2
    keys = {cold['key']}
    for mode, tri, hull in [('none', 0, 0), ('trimesh', 1, 0), ('convex_hull', 0, 1), ('both', 1, 1)]:
        meta = metas['cube.glb']; meta['settings']['cook'] = {'collision': mode}
        (root / 'cube.glb.meta').write_text(json.dumps(meta), encoding='utf-8')
        report = command(base + ['cube.glb', '--output', out / (mode + '.ubem')])
        assert report['collision_trimeshes'] == tri and report['collision_hulls'] == hull
        assert report['key'] not in keys; keys.add(report['key'])
    plane = command(base + ['plane.gltf'])
    assert plane['collision_trimeshes'] == 1 and plane['collision_hulls'] == 0
    assert plane['collision_status'][0]['hull'] in ['degenerate', 'hull_failed']
    meta = metas['plane.gltf']; meta['settings']['cook'] = {'collision': 'convex_hull'}
    (root / 'plane.gltf.meta').write_text(json.dumps(meta), encoding='utf-8')
    assert 'requested collision unavailable' in command(base + ['plane.gltf', '--output', target, '--force'], False)
    assert target.read_bytes() == data
    assert source_hashes == {name: hashlib.sha256((root / name).read_bytes()).hexdigest() for name in source_hashes}
    for name, original in original_metas.items():
        (root / (name + '.meta')).write_bytes(original)
    result = {'passed': True, 'commands_passed': len(rows), 'v3_sha256': GOLDEN_V3, 'legacy_v2_sha256': GOLDEN_V2, 'v1_sha256': GOLDEN_V1,
              'independent_producers_identical': True, 'distinct_mode_keys': len(keys),
              'planar_auto_status': plane['collision_status'], 'failed_force_preserves_export': True,
              'sources_unchanged': True, 'window_created': False, 'output_device_opened': False}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(json.dumps(result), flush=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser(); p.add_argument('--executable', type=Path, required=True); p.add_argument('--output-dir', type=Path, required=True)
    a = p.parse_args(); run(a.executable.resolve(), a.output_dir.resolve())
