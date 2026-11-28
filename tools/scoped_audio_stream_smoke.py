"""Actual scoped assets/AppConfig/GameFeedback -> production offline voice mixer PCM."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import wave
from local_verification_lock import verification_lock


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(fixtures, output):
    # Inputs come from the actual, already-verified 1s/120s generator/native cooker.
    proven = json.loads((fixtures / 'results.json').read_text())
    assert len(proven) == 8
    output.mkdir(parents=True, exist_ok=False)
    rows = []
    with verification_lock():
        for profile in ['debug', 'release']:
            for kind in ['wav', 'ogg']:
                for name, seconds in [('short', 1), ('long', 120)]:
                    source = fixtures / 'sources' / 'audio' / (name + '.wav') if kind == 'wav' else fixtures / profile / (name + '.ogg')
                    prior = next(r for r in proven if (r['profile'], r['kind'], r['name']) == (profile, kind, name))
                    assert digest(source) == prior['source_sha256']
                    for packed in [False, True]:
                        label = '-'.join([profile, kind, name, 'packed' if packed else 'loose'])
                        proof = output / label
                        env = {k: v for k, v in os.environ.items() if not k.startswith('UBE_')}
                        env.update(UBE_STREAM_INPUT=str(source.resolve()), UBE_STREAM_SECONDS=str(seconds), UBE_STREAM_OUT=str(proof.resolve()), UBE_SCOPED_PACKED='1' if packed else '0')
                        cmd = ['cargo', 'test', '-p', 'engine_runtime', '--locked', '--offline'] + (['--release'] if profile == 'release' else []) + ['scoped_stream_game_feedback_pcm_proof', '--', '--ignored', '--nocapture', '--test-threads=1']
                        print('START ' + label, flush=True)
                        with (output / (label + '.log')).open('w') as log:
                            child = subprocess.run(cmd, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=180)
                        assert child.returncode == 0, (label, child.returncode)
                        report = json.loads((proof / 'report.json').read_text())
                        assert report['passed'] and report['packed'] == packed and report['seconds'] == seconds
                        assert report['production_runtime_uploader']
                        assert report['worker_decode'] and report['canonical_id_aliases'] and report['public_feedback_and_result'] and report['retained_only_by_voice']
                        assert report['seek_waveform_rms'] < 0.005 and report['underflow_frames'] == 0
                        assert report['asset_retained_bytes'] >= report['pack_mapped_bytes']
                        assert (report['final_asset_cpu_bytes'], report['final_resident_streams'], report['final_stream_reserved_bytes']) == (0, 0, 0)
                        assert not report['window_created'] and not report['output_device_opened']
                        with wave.open(str(proof / 'prefix.wav'), 'rb') as audio:
                            assert (audio.getnchannels(), audio.getframerate(), audio.getnframes()) == (2, 48000, 4096)
                        rows.append(dict(profile=profile, kind=kind, name=name, packed=packed, command=cmd, exit_code=child.returncode, source_sha256=digest(source), prefix_sha256=digest(proof/'prefix.wav'), report=report))
                        (output/'results.json').write_text(json.dumps(rows, indent=2))
                        print(label + ' PASS scoped request-to-PCM', flush=True)
        for kind in ['wav', 'ogg']:
            for name in ['short', 'long']:
                group = [r for r in rows if r['kind'] == kind and r['name'] == name]
                assert len(set(r['prefix_sha256'] for r in group)) == 1
        assert len(set(r['report']['ring_capacity_bytes'] for r in rows)) == 1
    (output/'acceptance.json').write_text(json.dumps(dict(passed=True, cases=16, scoped_workers=True, public_feedback_to_pcm=True, immutable_source_free_packs=True, whole_pack_retention_accounted=True, identical_pcm_profiles_and_roots=True, physical_device_and_listening='NOT RUN', whole_process_memory_and_performance='NOT CERTIFIED'), indent=2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('fixtures', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    run(args.fixtures.resolve(), args.output.resolve())
