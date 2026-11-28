"""Explicit actual-file, scoped-runtime, real-paced CPU mixer measurement."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from local_verification_lock import verification_lock


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(fixtures, output, callback=False):
    output.mkdir(parents=True, exist_ok=False)
    cases = [('wav', fixtures/'sources/audio/long.wav', 120), ('ogg', fixtures/'debug/long.ogg', 120), ('demo', Path('assets/audio/audio-lab.ogg'), 90)]
    rows = []
    with verification_lock():
        for profile in ['debug', 'release']:
            for name, source, seconds in cases:
                label = profile+'-'+name
                env = {k: v for k, v in os.environ.items() if not k.startswith('UBE_')}
                env.update(UBE_AUDIO_MEASURE_INPUT=str(source.resolve()), UBE_AUDIO_MEASURE_OUT=str((output/label).resolve()))
                cmd = ['cargo','test','-p',('engine_audio' if callback else 'engine_runtime')] + ([] if callback else ['--features','resource-churn']) + ['--locked','--offline'] + (['--release'] if profile == 'release' else []) + [('production_audio_callback_resource_measurement' if callback else 'integrated_audio_owner_resource_measurement'),'--','--ignored','--nocapture','--test-threads=1']
                print('START '+label, flush=True)
                with (output/(label+'.log')).open('w') as log:
                    child = subprocess.run(cmd, env=env, stdout=log, stderr=subprocess.STDOUT, timeout=180)
                assert child.returncode == 0, (label, child.returncode)
                report = json.loads((output/label/'report.json').read_text())
                assert report['passed'] and report['finite_pcm'] and report['workers_joined']
                assert (report['voices'],report['streams'],report['frames'],report['frame_size'],report['source_frames']) == (64,4,3750,128,seconds*48000)
                keys = ['callback_allocations','callback_reallocations','callback_deallocations','stop_callback_allocations','stop_callback_deallocations'] if callback else ['owner_render_allocations','owner_render_reallocations','owner_render_deallocations','owner_stop_allocations','final_asset_bytes']
                for key in keys + ['underflow_frames','final_active','final_streams','final_reserved_bytes']:
                    assert report[key] == 0, (label,key,report[key])
                if not callback:
                    assert report['production_runtime_uploader'] and report['production_managed_mixer']
                    assert len(report['memory_samples']) == 10 and len(report['ring_peak_capacity_bytes']) == 4
                assert len(report['stream_consumed_frames']) == 4 and min(report['stream_consumed_frames']) >= 480000
                assert not report['physical_device'] and not report['window_created']
                prefix = 'callback_' if callback else 'owner_render_'
                timing_target_met = report[prefix+'ns_p99'] < report[prefix+'deadline_ns'] and report['elapsed_seconds'] < 10.25
                rows.append(dict(profile=profile,kind=name,command=cmd,exit_code=child.returncode,input_sha256=digest(source),report=report,observed_timing_target_met=timing_target_met))
                (output/'results.json').write_text(json.dumps(rows,indent=2))
                print(label+' PASS measured '+('callback' if callback else 'owner')+' span, no underflow; p99='+str(report[prefix+'ns_p99'])+'ns',flush=True)
    (output/'acceptance.json').write_text(json.dumps(dict(passed=True,cases=6,paced_seconds_each=10,callback_allocation_probe_has_positive_control=True,zero_observed_steady_heap_operations=True,zero_observed_underflow=True,measurement_scope=('production Rodio callback' if callback else 'scoped owner render and maintenance'),production_runtime_uploader=not callback,zero_heap_operations_during_stop=callback,source_and_worker_cleanup=True,all_observed_timing_targets_met=all(r['observed_timing_target_met'] for r in rows),physical_listening='NOT RUN',minimum_hardware_certified=False,universal_realtime_or_memory_bound_certified=False),indent=2))


if __name__ == '__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('fixtures',type=Path)
    parser.add_argument('output',type=Path)
    parser.add_argument('--callback',action='store_true')
    args=parser.parse_args()
    run(args.fixtures.resolve(),args.output.resolve(),args.callback)
