"""Real CLI failure fixtures for every validation rule; checker must never write its root."""
import argparse
import hashlib
import json
import os
import struct
import subprocess
from pathlib import Path
from PIL import Image


def run(exe, out):
    out.mkdir(parents=True, exist_ok=False)
    rows = []
    cases = []
    budgets = Path('assets/budgets.toml').read_text(encoding='utf-8')

    def command(args, success, parse=True):
        p = subprocess.run([str(exe)] + [str(a) for a in args], capture_output=True,
                           text=True, encoding='utf-8', timeout=30)
        rows.append({'arguments': [str(a) for a in args], 'exit_code': p.returncode,
                     'expected_success': success, 'stdout': p.stdout, 'stderr': p.stderr})
        (out / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
        assert p.returncode == (0 if success else 1), rows[-1]
        return json.loads(p.stdout) if parse else p.stdout

    def hashes(root):
        return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
                for p in root.rglob('*') if p.is_file()}

    def meta(root, name, importer):
        (root / (name + '.meta')).write_text(json.dumps({'id': os.urandom(16).hex(),
                         'importer': importer, 'settings': {}}), encoding='utf-8')

    def fixture(name):
        root = out / name
        root.mkdir()
        values = [-.5, 0, 0, .5, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1]
        data = struct.pack('<24f3H', *values, 0, 1, 2) + b'\0\0'
        doc = {'asset': {'version': '2.0'}, 'scene': 0, 'scenes': [{'nodes': [0]}],
               'nodes': [{'mesh': 0}], 'buffers': [{'uri': 'mesh.bin', 'byteLength': 104}],
               'bufferViews': [{'buffer': 0, 'byteOffset': o, 'byteLength': n}
                               for o, n in [(0, 36), (36, 36), (72, 24), (96, 6)]],
               'accessors': [{'bufferView': 0, 'componentType': 5126, 'count': 3, 'type': 'VEC3',
                              'min': [-.5, 0, 0], 'max': [.5, 1, 0]},
                             {'bufferView': 1, 'componentType': 5126, 'count': 3, 'type': 'VEC3'},
                             {'bufferView': 2, 'componentType': 5126, 'count': 3, 'type': 'VEC2'},
                             {'bufferView': 3, 'componentType': 5123, 'count': 3, 'type': 'SCALAR'}],
               'meshes': [{'primitives': [{'attributes': {'POSITION': 0, 'NORMAL': 1, 'TEXCOORD_0': 2}, 'indices': 3}]}]}
        (root / 'mesh.bin').write_bytes(data)
        (root / 'model.gltf').write_text(json.dumps(doc), encoding='utf-8')
        Image.new('RGBA', (8, 8), (128, 64, 32, 255)).save(root / 'image.png')
        (root / 'budgets.toml').write_text(budgets, encoding='utf-8')
        meta(root, 'model.gltf', 'gltf')
        meta(root, 'image.png', 'image')
        return root, doc

    def check(name, root, paths, rule=None, human=False):
        before = hashes(root)
        report = command(['check', '--root', root, *([] if human else ['--json']), *paths],
                         rule is None, parse=not human)
        assert hashes(root) == before, ('checker wrote input root', name)
        if not human:
            assert report['passed'] == (rule is None), report
            if rule:
                assert any(i['rule'] == rule for i in report['issues']), report
        else:
            assert 'PASS' in report
        cases.append({'case': name, 'expected_rule': rule, 'passed': True, 'source_unchanged': True})

    root, _ = fixture('positive')
    check('positive', root, ['model.gltf'])
    check('inventory', root, [])
    check('human', root, ['model.gltf'], human=True)
    (root / 'bad.ktx2').write_bytes(b'unsupported')
    meta(root, 'bad.ktx2', 'image')
    check('unsupported-image', root, ['bad.ktx2'], 'invalid_asset')
    (root / 'note.scene.json').write_text('content not checked here')
    meta(root, 'note.scene.json', 'scene')
    check('metadata-only', root, ['note.scene.json'])
    coverage = command(['check', '--root', root, '--json', 'note.scene.json'], True)
    assert not coverage['content_coverage_complete']
    assert coverage['assets'][0]['coverage'] == 'metadata_only'
    for rule in ['missing_normals', 'missing_uv', 'primitive_type', 'unapplied_scale',
                 'degenerate_triangles', 'triangle_budget', 'texture_size', 'texture_budget',
                 'missing_mips', 'missing_metadata', 'duplicate_id', 'metadata', 'category',
                 'budget_config', 'invalid_asset', 'validation_limit']:
        root, doc = fixture(rule)
        path = 'model.gltf'
        primitive = doc['meshes'][0]['primitives'][0]
        if rule == 'missing_normals':
            del primitive['attributes']['NORMAL']
        elif rule == 'missing_uv':
            del primitive['attributes']['TEXCOORD_0']
            doc['images'] = [{'uri': 'image.png'}]
            doc['textures'] = [{'source': 0}]
            doc['materials'] = [{'pbrMetallicRoughness': {'baseColorTexture': {'index': 0}}}]
            primitive['material'] = 0
        elif rule == 'primitive_type':
            primitive['mode'] = 1
        elif rule == 'unapplied_scale':
            doc['nodes'][0]['scale'] = [2, 1, 1]
        elif rule == 'degenerate_triangles':
            data = bytearray((root / 'mesh.bin').read_bytes())
            data[24:36] = data[:12]
            (root / 'mesh.bin').write_bytes(data)
        elif rule == 'triangle_budget':
            (root / 'budgets.toml').write_text(budgets.replace('max_triangles = 50000', 'max_triangles = 0'))
        elif rule == 'texture_size':
            path = 'image.png'
            (root / 'budgets.toml').write_text(budgets.replace('max_texture_side = 2048', 'max_texture_side = 4'))
        elif rule == 'texture_budget':
            path = 'image.png'
            (root / 'budgets.toml').write_text(budgets.replace('33554432', '339'))
        elif rule == 'missing_mips':
            path = 'image.png'
            Image.new('RGBA', (5, 3), (128, 64, 32, 255)).save(root / path)
        elif rule == 'missing_metadata':
            (root / 'image.png.meta').unlink()
        elif rule == 'duplicate_id':
            m = json.loads((root / 'image.png.meta').read_text())
            m['id'] = json.loads((root / 'model.gltf.meta').read_text())['id']
            (root / 'image.png.meta').write_text(json.dumps(m))
        elif rule == 'metadata':
            (root / 'image.png.meta').write_text('invalid metadata')
        elif rule == 'category':
            m = json.loads((root / 'model.gltf.meta').read_text())
            m['settings']['category'] = 'hero'
            (root / 'model.gltf.meta').write_text(json.dumps(m))
        elif rule == 'budget_config':
            (root / 'budgets.toml').write_text('version=2')
        elif rule == 'invalid_asset':
            path = 'image.png'
            (root / path).write_bytes(b'invalid image')
        (root / 'model.gltf').write_text(json.dumps(doc), encoding='utf-8')
        paths = [f'a{i}' for i in range(4097)] if rule == 'validation_limit' else [path]
        check(rule, root, paths, rule)
    root, _ = fixture('material')
    (root / 'surface.material.json').write_text(json.dumps({'version': 1,
              'base_color_texture': {'asset': {'path': 'image.png'}},
              'emissive_texture': {'asset': {'path': 'image.png'}}}))
    meta(root, 'surface.material.json', 'material')
    check('material-shared', root, ['surface.material.json'])
    root, _ = fixture('dds')
    Image.new('RGBA', (5, 3), (128, 64, 32, 255)).save(root / 'image.png')
    command(['cook-texture', '--root', root, '--format', 'rgba8', '--output', root / 'cooked.dds', 'image.png'], True)
    command(['new-meta', '--root', root, '--json'], True)
    check('full-npot-dds', root, ['cooked.dds'])
    data = bytearray((root / 'cooked.dds').read_bytes()[:208])
    struct.pack_into('<I', data, 28, 1)
    (root / 'cooked.dds').write_bytes(data)
    check('base-only-npot-dds', root, ['cooked.dds'], 'missing_mips')
    result = {'passed': True, 'window_created': False, 'commands_passed': len(rows),
              'check_cases_passed': len(cases), 'all_16_rules_have_failure_fixture': True,
              'read_only_root_verified': True, 'cases': cases}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(json.dumps({k: v for k, v in result.items() if k != 'cases'}), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    args = parser.parse_args()
    run(args.executable.resolve(), args.output_dir.resolve())
