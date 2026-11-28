"""Headless real-GLB worker/CLI checks. This is not GPU/runtime async acceptance."""
import argparse,json,subprocess
from pathlib import Path
def run(exe,out):
    out.mkdir(parents=True,exist_ok=True);repo=exe.parent.parent.parent;rows=[]
    for name,path,success in [('model','assets/models/BoxTextured.glb',True),('missing','models/does-not-exist.glb',False)]:
        process=subprocess.run([str(exe),'decode-probe','--root',str(repo/'assets'),'--upload-bytes','4096',path],capture_output=True,text=True,encoding='utf-8',timeout=40,cwd=out)
        (out/f'{name}-stdout.json').write_text(process.stdout,encoding='utf-8');(out/f'{name}-stderr.log').write_text(process.stderr,encoding='utf-8');data=json.loads(process.stdout)
        assert (process.returncode==0)==success,(process.returncode,process.stderr)
        assert data['request_alias_shared'] and data['decoded_on_worker'] and data['retained_gpu_bytes']==0 and data['retained_cpu_after_drop']==0 and data['ready_after_drop']==0 and data['failed_after_drop']==0,data
        assert data['maximum_accounted_bytes_per_commit']<=4096,data
        if success:assert data['mesh_count']>0 and data['retained_cpu_before_drop']>0 and data['commit_frames']>1 and data['cpu_sink_releases']==1 and data['failure'] is None,data
        else:assert 'does-not-exist.glb' in data['failure'] and 'panicked at' not in process.stderr,data
        rows.append({'case':name,'passed':True,'exit_code':process.returncode,'data':data})
    (out/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(json.dumps(rows,indent=2))
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();run(a.executable.resolve(),a.output_dir.resolve())
