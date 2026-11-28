"""Real offscreen GPU captured-assets/readiness/seeded-game-hook proof, both profiles."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from local_verification_lock import verification_lock


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(output):
    output.mkdir(parents=True,exist_ok=False)
    rows=[]
    with verification_lock():
        for profile in ['debug','release']:
            env={k:v for k,v in os.environ.items() if not k.startswith('UBE_')}
            env['UBE_REPLAY_PREREQ_OUT']=str((output/profile).resolve())
            cmd=['cargo','test','-p','engine_runtime','--features','resource-churn','--locked','--offline']+(['--release'] if profile=='release' else [])+['captured_root_ready_seed_gpu_proof','--','--ignored','--nocapture','--test-threads=1']
            with (output/(profile+'.log')).open('w') as log:
                child=subprocess.run(cmd,env=env,stdout=log,stderr=subprocess.STDOUT,timeout=180)
            assert child.returncode==0,(profile,child.returncode)
            report=json.loads((output/profile/'report.json').read_text())
            for key in ['passed','original_edit_allowed','original_edit_did_not_change_loaded_model','captured_write_rejected','worker_decode','real_gpu_upload','pending_ready_and_invalid_pose_observed','immutable_reload_and_metadata_rejected','cadence_samples_identical','private_capture_removed_after_last_owner']:
                assert report[key],(profile,key)
            assert report['captured_files']==4 and report['captured_bytes']>0 and report['gpu_bytes_before_clear']>0 and report['final_asset_cpu_bytes']==0
            assert len(report['sample_ticks'])==60 and all(t[0]==i+1 and t[1]==42 for i,t in enumerate(report['sample_ticks']))
            assert not report['window_created'] and not report['physical_device_opened']
            assert report['native_record_replay_session']=='NOT EXERCISED BY THIS PREREQUISITE PROOF'
            rows.append(dict(profile=profile,command=cmd,exit_code=child.returncode,report=report,capture_sha256=digest(output/profile/'capture.png')))
            (output/'results.json').write_text(json.dumps(rows,indent=2))
            print(profile+' PASS captured bytes, GPU ready, seeded context and cleanup',flush=True)
        assert rows[0]['report']['content_fingerprint']==rows[1]['report']['content_fingerprint']
        assert rows[0]['report']['sample_ticks']==rows[1]['report']['sample_ticks']
    (output/'acceptance.json').write_text(json.dumps(dict(passed=True,profiles=2,captured_content_and_seed_samples_match=True,real_offscreen_gpu_upload=True,window_created=False,physical_device_opened=False,native_record_replay_session='NOT EXERCISED BY THIS PREREQUISITE PROOF',complete_g12=False),indent=2))


if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('output',type=Path);args=p.parse_args();run(args.output.resolve())
