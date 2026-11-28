"""Actual exact-tick game-camera PNG assertions using production GPU/readback code."""
import argparse,hashlib,json,os,subprocess
from pathlib import Path
from local_verification_lock import verification_lock
from PIL import Image

def run(output):
    output.mkdir(parents=True,exist_ok=False);rows=[]
    with verification_lock():
        for profile in ['debug','release']:
            folder=output/profile;folder.mkdir();baseline=None
            for mode in ['record','replay','repeat','imagefail']:
                env={k:v for k,v in os.environ.items() if not k.startswith('UBE_')}
                env.update(UBE_LIVE_PROOF_DIR=str(folder.resolve()),UBE_LIVE_PROOF_MODE=mode,UBE_SCREENSHOT_PROOF='1')
                command=['cargo','test','-p','engine_runtime','--features','resource-churn','--locked','--offline']+(['--release'] if profile=='release' else [])+['native_live_session_physics_game_gpu_proof','--','--ignored','--nocapture','--test-threads=1']
                with (folder/(mode+'.log')).open('w') as log:r=subprocess.run(command,env=env,stdout=log,stderr=subprocess.STDOUT,timeout=180)
                assert r.returncode==0,(profile,mode)
                report=json.loads((folder/mode/'session.json').read_text());proof=json.loads((folder/mode/'proof.json').read_text())
                assert proof['passed'] and proof['screenshot_mode'] and not proof['window_created'] and not proof['physical_device_opened']
                if mode=='imagefail':
                    assert not report['passed'] and report['completed_ticks']==12 and report['first_divergence'] is None
                    assert report['screenshots'][0]['status']=='mismatch' and report['screenshots'][0]['comparison']['differing_pixels']>0
                    assert all(s['status']=='not_reached' for s in report['screenshots'][1:])
                else:
                    assert report['passed'] and report['completed_ticks']==90
                    shots=report['screenshots'];assert [s['tick'] for s in shots]==[12,15,60,90]
                    for shot in shots:
                        assert shot['passed'] and shot['srgb'] and shot['draw_calls']>0 and shot['triangles']>0
                        path=Path(shot['output']);assert shot['png_sha256']==hashlib.sha256(path.read_bytes()).hexdigest()
                        if mode=='record':
                            with Image.open(path) as im:pixels=im.convert('RGBA').tobytes()
                            assert sum(pixels[i:i+4]!=pixels[:4] for i in range(0,len(pixels),4))>50
                            if shot['tick']==12:assert sum(pixels[i]>pixels[i+1]+20 and pixels[i]>2*pixels[i+2] for i in range(0,len(pixels),4))>20
                        if mode!='record':
                            original=next(s for s in baseline['screenshots'] if s['tick']==shot['tick'])
                            assert path.read_bytes()==Path(original['output']).read_bytes()
                            assert shot['camera_position']==original['camera_position'] and shot['camera_target']==original['camera_target']
                            assert shot['comparison']['differing_pixels']==0
                    if mode=='record':baseline=report
                rows.append(dict(profile=profile,mode=mode,command=command,exit_code=0,proof=proof,report=report))
                (output/'results.json').write_text(json.dumps(rows,indent=2));print(profile+' '+mode+' PASS exact-tick camera PNGs and image assertions',flush=True)
    (output/'acceptance.json').write_text(json.dumps(dict(passed=True,profiles=2,native_processes=8,exact_tick_captures=24,image_only_failures=2,capture_ticks=[12,15,60,90],authoritative_game_camera=True,real_production_gpu_readback=True,window_created=False,physical_device_opened=False,full_g12_complete=False),indent=2))

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('output',type=Path);run(p.parse_args().output.resolve())
