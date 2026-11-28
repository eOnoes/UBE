"""Public engine facade/CLI game sessions: real assets, physics, plugin, GPU and PNGs."""
import argparse,hashlib,json,os,shutil,subprocess
from pathlib import Path
from PIL import Image
from local_verification_lock import verification_lock

def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()

def run(output,profiles):
    output.mkdir(parents=True,exist_ok=False);rows=[]
    with verification_lock():
        for profile in profiles:
            folder=output/profile;folder.mkdir();fixture=folder/'fixture';exe=str((Path('target')/profile/'engine-sandbox.exe').resolve());exe_hash=sha(Path(exe))
            env={k:v for k,v in os.environ.items() if not k.startswith('UBE_')}
            def invoke(name,args,expected=0,report=None):
                command=[exe,'--headless',*map(str,args)]
                r=subprocess.run(command,env=env,capture_output=True,text=True,timeout=180)
                (folder/(name+'.stdout')).write_text(r.stdout);(folder/(name+'.stderr')).write_text(r.stderr)
                value=json.loads(report.read_text()) if report and report.exists() else None
                rows.append(dict(profile=profile,name=name,command=command,exit_code=r.returncode,report=value));(output/'results.json').write_text(json.dumps(rows,indent=2))
                assert r.returncode==expected,(profile,name,r.returncode,r.stderr[-2000:])
                if value is not None:assert value['window_created'] is False and value['physical_device_opened'] is False
                assert sha(Path(exe))==exe_hash
                return value
            invoke('fixture',['fixture',fixture]);env['UBE_ASSET_ROOT']=str((fixture/'assets').resolve())
            scene=fixture/'scene.json';record_script=fixture/'record-script.json';replay_script=fixture/'replay-script.json';trace=folder/'live.jsonl'
            def plan(name,reference=True,wrong=False):
                target=folder/name;target.mkdir();items=[]
                for tick in [12,15,60,90]:
                    item=dict(tick=tick,width=320,height=240,output=str((target/('shot-'+str(tick)+'.png')).resolve()))
                    if reference:item['reference']=dict(path=str(((folder/'record'/('shot-'+str(tick)+'.png')) if not (wrong and tick==12) else (folder/'wrong.png')).resolve()),tolerance=dict(max_channel_error=0,max_differing_pixels=0))
                    items.append(item)
                path=target/'shots.json';path.write_text(json.dumps(items));return path
            record_plan=plan('record',False);report=folder/'record.json';record=invoke('record',['record',record_script,trace,report,scene,'--fixture-game','normal','--screenshots',record_plan],report=report)
            assert record['passed'] and record['execution']=='headless' and record['completed_ticks']==90 and record['trace_sha256']==sha(trace)
            tape=[json.loads(line) for line in trace.read_text().splitlines()];frames={r['data']['tick']:r['data'] for r in tape if r['kind']=='live_tick'}
            assert len(frames)==90 and frames[30]['after']['player']['position']==[1.,2.,1.]
            assert frames[60]['after']['player']['stance']=='Crouching' and frames[60]['after']['player']['camera_mode']=='FirstPerson'
            assert frames[90]['after']['game_state'].startswith('fixture-v1:90:')
            before=sha(trace)
            for mode in ['replay','repeat']:
                replay=replay_script
                if mode=='repeat':
                    altered=json.loads(record_script.read_text());altered['inputs'][0]['look']=[-0.75,0.1];replay=folder/'ignored-inputs.json';replay.write_text(json.dumps(altered))
                p=plan(mode);report=folder/(mode+'.json');value=invoke(mode,['replay',replay,trace,report,scene,'--fixture-game','normal','--screenshots',p],report=report)
                assert value['passed'] and value['completed_ticks']==90 and value['trace_sha256']==before
                for shot,original in zip(value['screenshots'],record['screenshots']):
                    assert shot['passed'] and shot['comparison']['differing_pixels']==0
                    assert Path(shot['output']).read_bytes()==Path(original['output']).read_bytes()
                    assert shot['camera_position']==original['camera_position'] and shot['camera_target']==original['camera_target']
            for shot in record['screenshots']:
                with Image.open(shot['output']) as im:pixels=im.convert('RGBA').tobytes()
                assert shot['draw_calls']>0 and shot['srgb'] and sum(pixels[i:i+4]!=pixels[:4] for i in range(0,len(pixels),4))>50
            bare=folder/'without-images.jsonl';report=folder/'without-images-record.json';value=invoke('record-without-images',['record',record_script,bare,report,scene,'--fixture-game','normal'],report=report)
            assert value['passed'] and value['completed_ticks']==90 and not value['screenshots'] and bare.read_bytes()==trace.read_bytes()
            report=folder/'without-images-replay.json';value=invoke('replay-without-images',['replay',replay_script,bare,report,scene,'--fixture-game','normal'],report=report);assert value['passed'] and value['completed_ticks']==90 and not value['screenshots']
            report=folder/'diverge.json';value=invoke('game-divergence',['replay',replay_script,trace,report,scene,'--fixture-game','diverge'],1,report);assert not value['passed'] and value['first_divergence']['tick']==37
            Image.new('RGBA',(320,240),(0,0,0,255)).save(folder/'wrong.png');p=plan('imagefail',True,True);report=folder/'imagefail.json';value=invoke('image-divergence',['replay',replay_script,trace,report,scene,'--fixture-game','normal','--screenshots',p],1,report);assert not value['passed'] and value['completed_ticks']==12 and value['first_divergence'] is None and value['screenshots'][0]['status']=='mismatch'
            report=folder/'exists.json';value=invoke('protected-trace',['record',record_script,trace,report,scene,'--fixture-game','normal'],1,report);assert not value['passed'] and sha(trace)==before
            bad=folder/'truncated.jsonl';bad.write_bytes(trace.read_bytes()[:-1]);report=folder/'corrupt.json';value=invoke('corrupt-trace',['replay',replay_script,bad,report,scene,'--fixture-game','normal'],1,report);assert not value['passed']
            altered=json.loads(replay_script.read_text());altered['seed']=43;bad=folder/'wrong-seed.json';bad.write_text(json.dumps(altered));report=folder/'identity.json';value=invoke('wrong-identity',['replay',bad,trace,report,scene,'--fixture-game','normal'],1,report);assert not value['passed'] and value['completed_ticks']==0
            altered['version']=99;bad=folder/'bad-script.json';bad.write_text(json.dumps(altered));report=folder/'bad-script-report.json';value=invoke('invalid-script',['record',bad,folder/'never.jsonl',report,scene],1,report);assert not value['passed'] and not (folder/'never.jsonl').exists()
            protected=folder/'record.json';protected_hash=sha(protected)
            invoke('protected-report',['replay',replay_script,trace,protected,scene,'--fixture-game','normal'],1,protected);assert sha(protected)==protected_hash and sha(trace)==before
            report=folder/'missing-scene.json';value=invoke('missing-scene',['record',record_script,folder/'missing-scene.jsonl',report,folder/'absent-scene.json','--fixture-game','normal'],1,report);assert not value['passed'] and value['completed_ticks']==0 and value['error']
            original=fixture/'assets'/'model.glb';original_hash=sha(original);broken=folder/'broken-assets';shutil.copytree(fixture/'assets',broken);(broken/'model.glb').write_bytes(b'invalid glTF')
            env['UBE_ASSET_ROOT']=str(broken.resolve());report=folder/'broken-model.json';value=invoke('broken-model',['record',record_script,folder/'broken-model.jsonl',report,scene,'--fixture-game','normal'],1,report);assert not value['passed'] and value['execution']=='headless' and value['completed_ticks']==0 and value['error'] and sha(original)==original_hash
            env['UBE_ASSET_ROOT']=str((fixture/'assets').resolve());report=folder/'unknown-flag.json';never=folder/'unknown-flag.jsonl';value=invoke('unknown-flag',['record',record_script,never,report,scene,'--unknown'],1,report);assert not value['passed'] and not never.exists()
            print(profile+' PASS public headless game record/replays, PNGs and failure guards',flush=True)
    (output/'acceptance.json').write_text(json.dumps(dict(passed=True,profiles=profiles,native_processes=len(rows),recorded_game_ticks=90,game_divergence_tick=37,image_divergence_tick=12,public_facade_only=True,real_assets_physics_plugin_gpu=True,window_created=False,physical_device_opened=False,full_g12_complete=False),indent=2))

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('output',type=Path);p.add_argument('--profiles',nargs='+',choices=['debug','release'],default=['debug','release']);a=p.parse_args();run(a.output.resolve(),a.profiles)
