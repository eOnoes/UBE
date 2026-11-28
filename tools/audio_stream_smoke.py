"""Actual bounded reader/worker proofs; managed runtime/device integration is separate."""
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


def run(output, managed=False):
    output.mkdir(parents=True, exist_ok=False)
    root = output / 'sources'
    (root / 'audio').mkdir(parents=True)
    second = b''.join(struct.pack('<h', round(0.2 * 32768 * math.sin(2 * math.pi * 440 * i / 48000))) for i in range(48000))
    for name, duration in [('short', 1), ('long', 120)]:
        with wave.open(str(root / 'audio' / (name + '.wav')), 'wb') as file:
            file.setparams((1, 2, 48000, 0, 'NONE', 'not compressed'))
            for _ in range(duration):
                file.writeframesraw(second)
    commands, rows = [], []
    with verification_lock():
        for profile in ['debug', 'release']:
            folder = output / profile
            folder.mkdir()
            exe = str(Path('target', profile, 'ube-asset.exe').resolve())
            todo = [[exe, 'new-meta', '--root', str(root), '--json']]
            for name in ['short', 'long']:
                todo.append([exe, 'cook', '--root', str(root), '--cache', str(folder / 'cache'), '--json', 'audio/' + name + '.wav', '--output', str(folder / (name + '.ogg'))])
            for cmd in todo:
                child = subprocess.run(cmd, capture_output=True, text=True, encoding='utf-8', timeout=180)
                commands.append({'command': cmd, 'exit_code': child.returncode, 'stdout': child.stdout, 'stderr': child.stderr})
                (output / 'commands.json').write_text(json.dumps(commands, indent=2))
                assert child.returncode == 0, commands[-1]
            for kind in ['wav', 'ogg']:
                for name, seconds in [('short', 1), ('long', 120)]:
                    source = root / 'audio' / (name + '.wav') if kind == 'wav' else folder / (name + '.ogg')
                    proof = folder / (kind + '-' + name)
                    env = {k: v for k, v in os.environ.items() if not k.startswith('UBE_')}
                    env.update(UBE_STREAM_INPUT=str(source), UBE_STREAM_SECONDS=str(seconds), UBE_STREAM_OUT=str(proof))
                    cmd = ['cargo', 'test', '-p', 'engine_audio', '--locked', '--offline'] + (['--release'] if profile == 'release' else []) + [('offline_managed_stream_service_pcm_proof' if managed else 'offline_bounded_streaming_file_proof'), '--', '--ignored', '--nocapture', '--test-threads=1']
                    log = folder / (kind + '-' + name + '.log')
                    print('START ' + profile + ' ' + kind + ' ' + name, flush=True)
                    with log.open('w') as handle:
                        child = subprocess.run(cmd, env=env, stdout=handle, stderr=subprocess.STDOUT, timeout=180)
                    assert child.returncode == 0, (profile, kind, name, log)
                    report = json.loads((proof / 'report.json').read_text())
                    assert report['passed'] and report['worker_joined']
                    if managed:
                        assert report['managed_mixer_and_device_service'] and report['recovery_pcm_identical']
                        assert (report['queued'], report['cancelled'], report['active'], report['resident_streams'], report['stream_reserved_bytes']) == (2, 2, 0, 0, 0)
                        assert report['underflow_frames'] == 0
                    else:
                        assert report['stale_handle_released']
                    assert report['ring_capacity_frames'] == 2048 and report['peak_buffered_frames'] <= 2048
                    assert report['ring_capacity_bytes'] <= 2048 * 16
                    if not managed: assert report['resident_input_bytes'] == 0
                    assert not report['reader_memory_untracked'] and report['peak_decoded_packet_bytes'] <= 8192 * 8 * 4
                    assert report['seek_waveform_rms'] < (0.005 if managed else 0.02)
                    if not managed:
                        assert report['consumed_frames'] == 8192
                        assert report['full_clip_rejected_by_8mib_budget'] == (seconds == 120)
                    assert not report['window_created'] and not report['output_device_opened']
                    if not managed: assert report['managed_voice_runtime_integration'] == 'NOT YET IMPLEMENTED'
                    with wave.open(str(proof / 'prefix.wav'), 'rb') as audio:
                        assert (audio.getnchannels(), audio.getframerate(), audio.getnframes()) == (2, 48000, 4096)
                        samples = struct.unpack('<' + 'h' * (4096 * 2), audio.readframes(4096))
                        assert max(map(abs, samples)) > 0
                    rows.append({'profile': profile, 'kind': kind, 'name': name, 'command': cmd, 'report': report, 'source_sha256': digest(source), 'prefix_sha256': digest(proof / 'prefix.wav')})
                    (output / 'results.json').write_text(json.dumps(rows, indent=2))
                    print(profile + ' ' + kind + ' ' + name + ' PASS bounded actual PCM', flush=True)
        for kind in ['wav', 'ogg']:
            for name in ['short', 'long']:
                assert digest(output / 'debug' / (kind + '-' + name) / 'prefix.wav') == digest(output / 'release' / (kind + '-' + name) / 'prefix.wav')
                for field in ['ring_capacity_bytes', 'io_buffer_bytes', 'codec_working_reservation']:
                    values = [row['report'][field] for row in rows if row['kind'] == kind]
                    assert len(set(values)) == 1
        for name in ['short', 'long']:
            assert digest(output / 'debug' / (name + '.ogg')) == digest(output / 'release' / (name + '.ogg'))
    (output / 'acceptance.json').write_text(json.dumps({'passed': True, 'proof_cases': 8, 'actual_file_decode_and_seek': True, 'duration_independent_ring_and_reservations': True, 'identical_profiles': True, 'window_created': False, 'output_device_opened': False, 'managed_mixer_and_device_service': managed, 'scoped_game_binding': 'NOT YET IMPLEMENTED', 'physical_and_listening_acceptance': 'NOT RUN'}, indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('output', type=Path)
    parser.add_argument('--managed', action='store_true')
    args = parser.parse_args()
    run(args.output.resolve(), args.managed)
