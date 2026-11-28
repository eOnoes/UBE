"""Raw/cooked/source-free pack -> real scene workers, renderer and character physics."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from PIL import Image
from generate_modular_kit import generate
from local_verification_lock import verification_lock

FILES = ['models/ModularBuilding.glb', 'models/ModularPavement.glb',
         'scenes/modular-kit.scene.json']


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(output):
    output.mkdir(parents=True, exist_ok=False)
    generated = output / 'generated'
    generation = generate(generated)
    assert generation == {'primitive_count': 7, 'node_count': 87, 'instances_per_building': 85,
                          'scene_entities': 348, 'colliders': 343, 'glb_bytes': 24612}
    assert all((generated / name).read_bytes() == (Path('assets') / name).read_bytes() for name in FILES)
    source_hashes = {str(p): sha(p) for name in FILES for p in
                     [Path('assets', name), Path('assets', name + '.meta')]}
    rows, native = [], []
    with verification_lock():
        for profile in ['debug', 'release']:
            folder = output / profile
            source, cooked = folder / 'sources', folder / 'cooked'
            exe = Path('target', profile, 'ube-asset.exe').resolve()
            cli_hash = sha(exe)
            for name in FILES + [name + '.meta' for name in FILES] + ['budgets.toml']:
                dst = source / name
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(Path('assets', name), dst)

            def command(args):
                child = subprocess.run([str(exe)] + list(map(str, args)), capture_output=True,
                                       text=True, encoding='utf-8', timeout=120)
                rows.append({'profile': profile, 'arguments': list(map(str, args)),
                             'exit_code': child.returncode, 'stdout': child.stdout, 'stderr': child.stderr})
                (output / 'commands.json').write_text(json.dumps(rows, indent=2))
                assert child.returncode == 0, rows[-1]
                return json.loads(child.stdout)

            assert command(['check', '--root', source, '--json'])['passed']
            for name in FILES[:2]:
                target = cooked / Path(name).with_suffix('.ubem')
                target.parent.mkdir(parents=True, exist_ok=True)
                result = command(['cook', '--root', source, '--cache', folder / 'cache',
                                  '--json', name, '--output', target])
                assert result['mode'] == 'hierarchy'
                assert result['instances'] == (85 if 'Building' in name else 100)
                meta = json.loads((source / (name + '.meta')).read_text())
                meta['importer'] = 'model'
                Path(str(target) + '.meta').write_text(json.dumps(meta))
            target = cooked / FILES[2]
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text((source / FILES[2]).read_text().replace('.glb', '.ubem'))
            shutil.copyfile(source / (FILES[2] + '.meta'), Path(str(target) + '.meta'))
            shutil.copyfile(source / 'budgets.toml', cooked / 'budgets.toml')
            assert command(['check', '--root', cooked, '--json'])['passed']
            pack = folder / 'assets.pak'
            result = command(['pack', '--root', source, '--cache', folder / 'cache',
                              '--output', pack, '--json'])
            assert result['source_ids_preserved']
            assert command(['check-pack', '--json', pack])['content_validated']
            second = folder / 'repeat.pak'
            command(['pack', '--root', source, '--cache', folder / 'cache', '--output', second, '--json'])
            assert pack.read_bytes() == second.read_bytes()
            data = pack.read_bytes()
            index_size = int.from_bytes(data[12:16], 'little')
            index = data[-index_size:]
            # Independently validate index hash and the exact three source identities.
            assert hashlib.sha256(index).hexdigest().encode() == data[24:88]
            entries = json.loads(index)['entries']
            assert len(entries) == 3
            assert {e['metadata']['id'] for e in entries} == {
                json.loads((source / (name + '.meta')).read_text())['id'] for name in FILES}

            for mode, root in [('raw', source), ('cooked', cooked), ('packed', pack)]:
                if mode == 'packed':
                    destination = folder / 'sources-offline'
                    assert source.resolve().is_relative_to(output.resolve()) and source.name == 'sources'
                    assert destination.resolve().is_relative_to(output.resolve()) and not destination.exists()
                    source.rename(destination)
                    assert not source.exists()
                proof = folder / ('native-' + mode)
                env = {k: v for k, v in os.environ.items() if not k.startswith('UBE_')}
                env['UBE_KIT_ROOT'], env['UBE_KIT_OUT'] = str(root.resolve()), str(proof.resolve())
                cmd = ['cargo', 'test', '-p', 'engine_runtime', '--features', 'resource-churn',
                       '--locked', '--offline'] + (['--release'] if profile == 'release' else []) + [
                       'modular_kit_workers_pixels_and_collision', '--', '--ignored', '--nocapture', '--test-threads=1']
                with (folder / (mode + '.log')).open('w') as log:
                    result = subprocess.run(cmd, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=180)
                assert result.returncode == 0, (profile, mode, folder / (mode + '.log'))
                report = json.loads((proof / 'report.json').read_text())
                assert report['passed'] and report['packed'] == (mode == 'packed')
                assert report['overview_draw_calls'] == 49 and report['triangles'] == 5304
                assert report['managed_cleanup'] and report['reference_comparisons'] == 4
                for name in ['overview-closed', 'overview-open', 'door-closed', 'door-open']:
                    pixels = (proof / (name + '.rgba')).read_bytes()
                    Image.frombytes('RGBA', (960, 640), pixels).save(proof / (name + '.png'))
                    if mode != 'raw':
                        expected = (folder / 'native-raw' / (name + '.rgba')).read_bytes()
                        assert all(abs(a - b) <= 1 for a, b in zip(pixels, expected)) and len(pixels) == len(expected)
                text = (folder / (mode + '.log')).read_text()
                harnesses = {str(p): sha(p) for p in Path('target', profile, 'deps').glob('engine_runtime-*.exe') if str(p) in text}
                assert len(harnesses) == 1
                native.append({'profile': profile, 'mode': mode, 'command': cmd, 'report': report, 'harnesses': harnesses})
                (output / 'native.json').write_text(json.dumps(native, indent=2))
                print(profile + ' modular ' + mode + ' PASS draws=49 instances=270', flush=True)
            assert sha(exe) == cli_hash
        assert sha(output / 'debug/assets.pak') == sha(output / 'release/assets.pak')
        assert all(sha(Path(path)) == value for path, value in source_hashes.items())
    (output / 'acceptance.json').write_text(json.dumps({'passed': True, 'native_cases': 6,
        'reference_comparisons': 24, 'raw_cooked_packed_pixel_comparisons': 16,
        'source_hashes': source_hashes, 'deterministic_regeneration': generation,
        'identical_both_profile_packs': True, 'window_created': False,
        'output_device_opened': False, 'owner_accepted': False}, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('output', type=Path)
    run(parser.parse_args().output.resolve())
