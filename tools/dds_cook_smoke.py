"""Headless real CLI DDS cook/check, no-clobber/force and corruption checks.

All inputs are original generated patterns; use a fresh output directory per run.
"""
import argparse
import hashlib
import json
import subprocess
from pathlib import Path
from PIL import Image


def run(exe, out):
    data = out / 'game-data'
    data.mkdir(parents=True, exist_ok=False)
    image = Image.new('RGBA', (127, 93))
    image.putdata([(x * 255 // 126, y * 255 // 92, (x + y) % 256, 255)
                   for y in range(93) for x in range(127)])
    image.save(data / 'original.png')
    rows = []

    def command(args, success=True):
        p = subprocess.run([str(exe)] + args, capture_output=True, text=True, encoding='utf-8', timeout=30)
        rows.append({'arguments': args, 'expected_success': success, 'exit_code': p.returncode,
                     'stdout': p.stdout, 'stderr': p.stderr})
        (out / 'commands.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
        assert p.returncode == (0 if success else 1), (args, p.stdout, p.stderr)
        return json.loads(p.stdout) if success else p.stderr

    files = {}
    for fmt in ['bc7', 'bc5', 'bc4', 'rgba8']:
        dest = data / (fmt + '.dds')
        args = ['cook-texture', '--root', str(data), '--format', fmt, '--output', str(dest), 'original.png']
        result = command(args)
        assert (result['width'], result['height'], result['mip_levels']) == (127, 93, 7)
        assert result['worker_decode_and_encode'] and result['format'] == fmt
        before = dest.read_bytes()
        checked = command(['check-texture', '--root', str(data), dest.name])
        assert checked['passed'] and checked['stored_levels'] == checked['fallback_levels'] == 7
        assert checked['dds_bytes'] == len(before) and checked['format'] == fmt
        assert checked['color_space'] == ('linear' if fmt in ['bc4', 'bc5'] else 'srgb')
        assert 'output exists' in command(args, success=False)
        assert dest.read_bytes() == before
        command(args + ['--force'])
        assert dest.read_bytes() == before
        corrupt = data / ('corrupt-' + fmt + '.dds')
        corrupt.write_bytes(before[:-1])
        error = command(['check-texture', '--root', str(data), corrupt.name], success=False)
        assert 'DDS' in error
        assert dest.read_bytes() == before
        files[fmt] = {'bytes': len(before), 'sha256': hashlib.sha256(before).hexdigest()}
    assert files['bc4']['bytes'] < files['bc7']['bytes'] < files['rgba8']['bytes']
    assert files['bc5']['bytes'] == files['bc7']['bytes']
    forbidden = data / 'invalid-space.dds'
    error = command(['cook-texture', '--root', str(data), '--format', 'bc4', '--space', 'srgb',
                     '--output', str(forbidden), 'original.png'], success=False)
    assert 'require linear' in error and not forbidden.exists()
    assert not list(data.glob('.*.tmp'))
    result = {'passed': True, 'window_created': False, 'formats': files, 'commands_passed': len(rows),
              'complete_mips': 7, 'no_clobber_and_force_verified': True,
              'truncated_dds_rejected_without_changing_valid_files': True,
              'invalid_color_space_not_published': True, 'temporary_files_left': 0,
              'compressed_gpu_upload': 'NOT EXERCISED by this CPU-only CLI check; see bc_gpu_smoke.py',
              'fixture_hashes': {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                                 for p in data.iterdir() if p.is_file()}}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.executable.resolve(), args.output_dir.resolve()), indent=2))
