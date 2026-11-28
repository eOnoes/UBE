"""Real CLI cache acceptance; generated original texture and controlled metadata only."""
import argparse
import hashlib
import json
import struct
import subprocess
from pathlib import Path
from PIL import Image


def run(exe, out):
    out.mkdir(parents=True, exist_ok=False)
    root = out / 'game-data'
    root.mkdir()
    source = root / 'urban.png'
    Image.new('RGBA', (8, 8), (192, 64, 32, 255)).save(source)
    cache = out / 'cache'
    rows = []

    def command(args, success=True, json_output=True):
        p = subprocess.run([str(exe)] + args, capture_output=True, text=True,
                           encoding='utf-8', timeout=30)
        rows.append({'arguments': args, 'expected_success': success, 'exit_code': p.returncode,
                     'stdout': p.stdout, 'stderr': p.stderr})
        (out / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
        assert p.returncode == (0 if success else 1), rows[-1]
        return json.loads(p.stdout) if success and json_output else p.stdout + p.stderr

    def cook(extra=(), success=True):
        return command(['cook', '--root', str(root), '--cache', str(cache), '--json',
                        *extra, 'urban.png'], success)

    def payload(report):
        data = Path(report['cache_object']).read_bytes()
        assert data[:8] == b'UBECOOK\0'
        version, n, size = struct.unpack_from('<IIQ', data, 8)
        assert version == 1 and len(data) == 24 + n + size
        manifest = json.loads(data[24:24+n])
        result = data[24+n:]
        assert hashlib.sha256(result).hexdigest() == manifest['payload_sha256']
        recipe = json.dumps(manifest['recipe'], separators=(',', ':'), ensure_ascii=False).encode()
        assert hashlib.sha256(recipe).hexdigest() == report['key']
        assert result[:4] == b'DDS '
        return data, result

    assert 'missing metadata' in cook(success=False)
    command(['new-meta', '--root', str(root), '--json'])
    meta_path = root / 'urban.png.meta'
    meta = json.loads(meta_path.read_text())
    meta['id'] = '11111111111111111111111111111111'
    meta_path.write_text(json.dumps(meta, separators=(',', ':')), encoding='utf-8')
    first = cook()
    assert first['cache_status'] == 'built' and first['producer_ran']
    original_object, original_dds = payload(first)
    hit = cook()
    assert hit['cache_status'] == 'hit' and not hit['producer_ran']
    assert payload(hit)[0] == original_object
    other = command(['cook', '--root', str(root), '--cache', str(out / 'other-cache'), '--json', 'urban.png'])
    assert other['key'] == first['key'] and payload(other)[0] == original_object
    bad = bytearray(original_object)
    bad[-1] ^= 1
    Path(first['cache_object']).write_bytes(bad)
    repaired = cook()
    assert repaired['cache_status'] == 'rebuilt_corrupt' and repaired['producer_ran']
    assert payload(repaired)[0] == original_object
    Image.new('RGBA', (8, 8), (32, 192, 64, 255)).save(source)
    changed = cook()
    assert changed['key'] != first['key'] and changed['cache_status'] == 'built'
    assert not cook()['producer_ran']
    meta['settings']['cook'] = {'format': 'bc5', 'color_space': 'linear'}
    meta_path.write_text(json.dumps(meta, separators=(',', ':')), encoding='utf-8')
    settings = cook()
    assert settings['key'] != changed['key'] and settings['format'] == 'bc5'
    assert settings['color_space'] == 'linear' and not cook()['producer_ran']
    _, bc5_dds = payload(settings)
    before = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in cache.glob('*.ubec')}
    meta['settings']['cook'] = {'format': 'bc4', 'color_space': 'srgb'}
    meta_path.write_text(json.dumps(meta), encoding='utf-8')
    assert 'require linear' in cook(success=False)
    meta['settings']['cook'] = {'unknown': True}
    meta_path.write_text(json.dumps(meta), encoding='utf-8')
    assert 'unknown field' in cook(success=False)
    meta['settings']['cook'] = {'format': 'bc5'}
    meta_path.write_text(json.dumps(meta), encoding='utf-8')
    assert 'duplicate' in cook(['--json'], success=False)
    assert before == {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in cache.glob('*.ubec')}
    Image.new('RGBA', (1, 1)).save(root / 'duplicate.png')
    (root / 'duplicate.png.meta').write_text(json.dumps(meta), encoding='utf-8')
    assert 'duplicate' in cook(success=False).lower()
    (root / 'duplicate.png').unlink()
    (root / 'duplicate.png.meta').unlink()
    # The complete matching DDS producer is lossless: no second compression pass.
    (root / 'import.dds').write_bytes(original_dds)
    (root / 'linear.dds').write_bytes(bc5_dds)
    command(['new-meta', '--root', str(root), '--json'])
    imported = command(['cook', '--root', str(root), '--cache', str(cache), '--json', 'import.dds'])
    assert payload(imported)[1] == original_dds
    linear = command(['cook', '--root', str(root), '--cache', str(cache), '--json', 'linear.dds'])
    assert linear['format'] == 'bc5' and linear['color_space'] == 'linear'
    assert payload(linear)[1] == bc5_dds
    human = command(['cook', '--root', str(root), '--cache', str(cache), 'urban.png'], json_output=False)
    assert 'urban.png: bc5' in human and 'cache' in human
    assert not list(cache.glob('*.tmp')) and not list((out / 'other-cache').glob('*.tmp'))
    result = {'passed': True, 'window_created': False, 'commands_passed': len(rows),
              'cold_key': first['key'], 'cold_payload_sha256': hashlib.sha256(original_dds).hexdigest(),
              'deterministic_object': True, 'hit_skips_producer': True,
              'source_and_settings_invalidation': True, 'corruption_repair': True,
              'invalid_metadata_settings_do_not_publish': True, 'matching_dds_preserved': True,
              'temporary_files_left': 0, 'audio_cook_and_automatic_runtime_cache': 'NOT IMPLEMENTED; static model cook covered by model_cook_smoke.py'}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(json.dumps(result), flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', required=True, type=Path)
    parser.add_argument('--output-dir', required=True, type=Path)
    args = parser.parse_args()
    run(args.executable.resolve(), args.output_dir.resolve())
