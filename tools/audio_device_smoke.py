"""Actual WAV/Ogg decode -> device service/Rodio mixer -> PCM. Transport is simulated."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import struct
import subprocess
import wave
from local_verification_lock import verification_lock


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(output, controlled=False, spatial=False):
    output.mkdir(parents=True, exist_ok=False)
    source = Path('assets/audio/footstep.wav').resolve()
    original = digest(source)
    rows, commands = [], []
    with verification_lock():
        for profile in ['debug', 'release']:
            folder = output / profile
            folder.mkdir()
            exe = Path('target', profile, 'ube-asset.exe').resolve()
            ogg = folder / 'footstep.ogg'
            cmd = [str(exe), 'cook', '--root', str(Path('assets').resolve()), '--cache',
                   str(folder / 'cache'), '--json', 'audio/footstep.wav', '--output', str(ogg)]
            child = subprocess.run(cmd, capture_output=True, text=True, encoding='utf-8', timeout=120)
            commands.append({'command': cmd, 'exit_code': child.returncode,
                             'stdout': child.stdout, 'stderr': child.stderr})
            (output / 'commands.json').write_text(json.dumps(commands, indent=2))
            assert child.returncode == 0, commands[-1]
            for kind, clip in [('wav', source), ('ogg', ogg)]:
                proof = folder / kind
                env = {k: v for k, v in os.environ.items() if not k.startswith('UBE_')}
                env['UBE_AUDIO_CLIP'], env['UBE_AUDIO_OUT'] = str(clip), str(proof)
                if spatial: env['UBE_AUDIO_SPATIAL'] = '1'
                cmd = ['cargo', 'test', '-p', 'engine_audio', '--locked', '--offline'] + (
                    ['--release'] if profile == 'release' else []) + [
                    ('offline_controlled_service_pcm_proof' if controlled else 'offline_device_service_pcm_proof'), '--', '--ignored', '--nocapture', '--test-threads=1']
                log = folder / (kind + '.log')
                with log.open('w') as handle:
                    child = subprocess.run(cmd, env=env, stdout=handle, stderr=subprocess.STDOUT, timeout=120)
                assert child.returncode == 0, (profile, kind, log)
                report = json.loads((proof / 'report.json').read_text())
                assert report['passed'] and report['simulated_transport']
                if controlled:
                    assert report['controlled'] and report['retained_sources'] == 0 and report['retained_source_bytes'] == 0
                if spatial:
                    assert report['spatial'] and report['left_energy'] > 0 and report['right_energy'] == 0
                assert report['opens'] == 2 and report['stream_losses'] == 1 and report['device_drops'] == 2
                assert (report['queued'], report['completed'], report['cancelled'], report['active']) == (3, 2, 1, 0)
                assert report['recovered_pcm_identical'] and report['service_worker_joined']
                assert report['consumed_samples'] >= 2 * report['decoded_clip_samples']
                assert report['background_nonzero_samples'] > 0 and report['peak'] > 0 and report['energy'] > 0
                assert not report['window_created'] and not report['output_device_opened']
                assert report['physical_device_and_listening_acceptance'] == 'NOT RUN'
                with wave.open(str(proof / 'mixed.wav'), 'rb') as audio:
                    assert (audio.getnchannels(), audio.getframerate(), audio.getsampwidth()) == (2, 48000, 2)
                    minimum = math.ceil(report['frames'] * 48000 / report['input_rate'])
                    assert minimum <= audio.getnframes() <= minimum + 128
                    data = audio.readframes(audio.getnframes())
                values = struct.unpack('<' + 'h' * (len(data) // 2), data)
                assert max(map(abs, values)) > 0 and len(values) == report['mixed_samples']
                text = log.read_text()
                harnesses = {str(p): digest(p) for p in Path('target', profile, 'deps').glob('engine_audio-*.exe') if str(p) in text}
                assert len(harnesses) == 1 and 'AUDIO_DEVICE_PCM_PASS' in text
                rows.append({'profile': profile, 'kind': kind, 'command': cmd, 'report': report,
                             'harnesses': harnesses, 'pcm_wave_sha256': digest(proof / 'mixed.wav')})
                (output / 'results.json').write_text(json.dumps(rows, indent=2))
                print(profile + ' offline audio ' + kind + ' PASS completed=2 cancelled=1 hardware=false', flush=True)
        for kind in ['wav', 'ogg']:
            assert digest(output / 'debug' / kind / 'mixed.wav') == digest(output / 'release' / kind / 'mixed.wav')
        assert digest(output / 'debug/footstep.ogg') == digest(output / 'release/footstep.ogg')
        assert digest(source) == original
    (output / 'acceptance.json').write_text(json.dumps({'passed': True, 'proof_cases': 4, 'controlled': controlled, 'spatial': spatial,
        'actual_mixer_pcm': True, 'identical_profiles': True, 'simulated_transport': True,
        'window_created': False, 'output_device_opened': False,
        'physical_device_and_listening_acceptance': 'NOT RUN',
        'source': str(source), 'source_sha256': original}, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('output', type=Path)
    parser.add_argument('--controlled', action='store_true')
    parser.add_argument('--spatial', action='store_true')
    args = parser.parse_args()
    run(args.output.resolve(), args.controlled or args.spatial, args.spatial)
