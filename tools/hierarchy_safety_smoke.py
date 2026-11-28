"""Public CPU record/replay at the hierarchy limit and safe over-depth rejection."""
import argparse,copy,hashlib,json,subprocess
from pathlib import Path
from local_verification_lock import verification_lock

def run(output):
    output.mkdir(parents=True,exist_ok=False);rows=[]
    with verification_lock():
        for profile in ['debug','release']:
            folder=output/profile;folder.mkdir();exe=(Path('target')/profile/'engine-sandbox.exe').resolve();exe_sha=hashlib.sha256(exe.read_bytes()).hexdigest()
            def invoke(name,arguments,report=None,reject=False):
                command=[str(exe),'--playtest',*map(str,arguments)];r=subprocess.run(command,capture_output=True,text=True,timeout=120)
                (folder/(name+'.stdout')).write_text(r.stdout);(folder/(name+'.stderr')).write_text(r.stderr)
                value=json.loads(report.read_text()) if report and report.exists() else None
                rows.append(dict(profile=profile,name=name,command=command,exit_code=r.returncode,exe_sha256=exe_sha,report=value));(output/'results.json').write_text(json.dumps(rows,indent=2))
                if reject:
                    assert r.returncode!=0 and value and not value['passed'],(name,r.returncode,r.stderr[-1000:])
                    assert 'maximum hierarchy depth of 64' in value['error'],value
                else:
                    assert r.returncode==0,(name,r.returncode,r.stderr[-1000:])
                    if value:assert value['passed'] and value['completed_ticks']==1
                if value:assert not value['window_created'] and not value['physical_device_opened']
                assert hashlib.sha256(exe.read_bytes()).hexdigest()==exe_sha
                return value
            fixture=folder/'scenarios';invoke('fixture',['fixture',fixture]);original=json.loads((fixture/'default.json').read_text())
            for depth in [1,16,17,64,65,12000]:
                scenario=copy.deepcopy(original);scene=scenario['scene'];start=max(e['id'] for e in scene['entities'])+1
                local=dict(translation=[0,0,0],rotation=[0,0,0,1],scale=1.0)
                collider=copy.deepcopy(next(e['collider'] for e in scene['entities'] if e.get('collider')))
                scene['entities'] += [dict(id=start+i,parent=None if i==0 else start+i-1,transform=local,model=None,collider=None) for i in range(depth)]
                leaf=dict(translation=[1000,1000,1000],rotation=[0,0,0,1],scale=1.0)
                scene['entities'].append(dict(id=start+depth,parent=start+depth-1,transform=leaf,model=None,collider=collider))
                if scene.get('identity'):
                    first=int(scene['identity']['next_ordinary'])
                    for offset,entity in enumerate(scene['entities'][-(depth+1):]):
                        entity['persistent_id']=str(first+offset)
                    scene['identity']['next_ordinary']=str(first+depth+1)
                scenario['inputs']=scenario['inputs'][:1];scenario['assertions']=[]
                name='depth-'+str(depth);spec=folder/(name+'.json');spec.write_text(json.dumps(scenario));trace=folder/(name+'.jsonl');report=folder/(name+'-record.json')
                a=invoke(name+'-record',['record',spec,trace,report],report,reject=depth>64)
                if depth>64:
                    assert not trace.exists(),'Rejected hierarchy must not publish a trace'
                    continue
                digest=hashlib.sha256(trace.read_bytes()).hexdigest();assert a['trace_sha256']==digest
                report=folder/(name+'-replay.json');b=invoke(name+'-replay',['replay',spec,trace,report],report);assert b==a and hashlib.sha256(trace.read_bytes()).hexdigest()==digest
            print(profile+' PASS public boundary record/replay and over-depth rejection',flush=True)
    (output/'acceptance.json').write_text(json.dumps(dict(passed=True,native_processes=len(rows),profiles=2,accepted_ancestor_counts=[1,16,17,64],rejected_ancestor_counts=[65,12000],window_created=False,physical_device_opened=False,scope='bounded hierarchy loading and same-build public replay; no frame-time/minimum-hardware certificate'),indent=2))

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('output',type=Path);a=p.parse_args();run(a.output.resolve())
