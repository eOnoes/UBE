"""Separate native-test processes exercising production live-session startup and steps."""
import argparse,hashlib,json,os,subprocess
from pathlib import Path
from local_verification_lock import verification_lock

def run(output):
    output.mkdir(parents=True,exist_ok=False);rows=[]
    with verification_lock():
        for profile in ['debug','release']:
            folder=output/profile;folder.mkdir()
            reports=[]
            for mode in ['record','ordinary','replay','repeat','diverge']:
                env={k:v for k,v in os.environ.items() if not k.startswith('UBE_')}
                env.update(UBE_LIVE_PROOF_DIR=str(folder.resolve()),UBE_LIVE_PROOF_MODE=mode)
                command=['cargo','test','-p','engine_runtime','--features','resource-churn','--locked','--offline']+(['--release'] if profile=='release' else [])+['native_live_session_physics_game_gpu_proof','--','--ignored','--nocapture','--test-threads=1']
                with (folder/(mode+'.log')).open('w') as log:r=subprocess.run(command,env=env,stdout=log,stderr=subprocess.STDOUT,timeout=180)
                assert r.returncode==0,(profile,mode)
                proof=json.loads((folder/mode/'proof.json').read_text());report=None if mode=='ordinary' else json.loads((folder/mode/'session.json').read_text())
                if mode=='record':
                    tape=[json.loads(line) for line in (folder/'live.jsonl').read_text().splitlines()]
                    frames={row['data']['tick']:row['data']['after']['player'] for row in tape if row['kind']=='live_tick'}
                    assert frames[20]['position'][1]>frames[11]['position'][1]+0.5
                    assert frames[30]['position']==[1.0,2.0,1.0] and frames[20]['camera_mode']=='TopDown'
                    assert frames[60]['stance']=='Crouching' and frames[70]['stance']=='Standing'
                assert proof['passed'] and proof['real_physics'] and proof['real_worker_and_gpu'] and proof['native_shared_startup_and_tick_path'] and proof['private_capture_removed']
                assert not proof['window_created'] and not proof['physical_device_opened']
                if mode=='diverge':assert not report['passed'] and report['first_divergence']['tick']==37 and report['completed_ticks']==37
                else:
                    assert proof['ticks']==90
                    if mode=='ordinary':assert proof['ordinary_mode'] and not (folder/mode/'session.json').exists()
                    else:
                        assert report['passed'] and report['completed_ticks']==90
                        assert report['trace_sha256']==hashlib.sha256((folder/'live.jsonl').read_bytes()).hexdigest()
                    if reports:
                        assert proof['final_player']==reports[0][0]['final_player'] and proof['final_game']==reports[0][0]['final_game'] and proof['final_scene']==reports[0][0]['final_scene']
                        assert (folder/mode/'capture.png').read_bytes()==(folder/'record/capture.png').read_bytes()
                    reports.append((proof,report))
                rows.append(dict(profile=profile,mode=mode,command=command,exit_code=0,proof=proof,report=report))
                (output/'results.json').write_text(json.dumps(rows,indent=2));print(profile+' '+mode+' PASS live session, physics/game/GPU state and guarded trace',flush=True)
    (output/'acceptance.json').write_text(json.dumps(dict(passed=True,profiles=2,native_processes=10,ordinary_runs=2,independent_exact_replays=4,injected_divergence_tick=37,real_physics_game_and_gpu=True,capture_pixels_match=True,window_created=False,physical_device_opened=False,full_g12_complete=False),indent=2))

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('output',type=Path);run(p.parse_args().output.resolve())
