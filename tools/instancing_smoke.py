"""Actual DX12 stress executable, profiles/prop counts/reference pixels; never opens a window."""
import argparse,hashlib,json,math,os,subprocess
from pathlib import Path
from PIL import Image
from local_verification_lock import verification_lock

def run(output):
 output.mkdir(parents=True,exist_ok=False);rows=[];env=os.environ.copy()
 for k in list(env):
  if k.startswith('UBE_'):env.pop(k)
 with verification_lock():
  for profile in ['debug','release']:
   exe=Path('target',profile,'engine-stress.exe').resolve();exe_hash=hashlib.sha256(exe.read_bytes()).hexdigest()
   for count,transparent in [(100,False),(1000,False),(5000,False),(80,True)]:
    label=profile+'-'+('transparent' if transparent else str(count));report=output/(label+'.json');log=output/(label+'.log');args=['--headless','--props',str(count),'--frames','65' if not transparent else '8','--warmup','20' if not transparent else '5','--compare','--output',str(report)]
    if transparent:args+=['--transparency-probe']
    if count==5000:args+=['--capture-rgba',str(output/(label+'.rgba'))]
    with log.open('w',encoding='utf-8') as f:r=subprocess.run([str(exe)]+args,env=env,stdout=f,stderr=subprocess.STDOUT,timeout=180)
    assert r.returncode==0,(label,log.read_text(encoding='utf-8')[-2000:]);d=json.loads(report.read_text());assert d['passed'] and d['max_visible_instances']==count and d['distinct_meshes']==20 and d['reference_pixel_comparisons']==3
    assert d['graph_pose_pixel_comparisons']==1 and d['graph_pose_and_override_classification']
    assert not d['window_created'] and not d['output_device_opened'] and d['nonbackground_pixels']>0
    assert d['engine_staging_growths_after_warmup']==d['instance_cpu_growths_after_warmup']==0
    assert all(math.isfinite(d[k]) and d[k]>0 for k in ['frame_ms_mean','frame_ms_p95'])
    if not transparent:assert d['max_draw_calls']<200 and d['max_culled_instances']>0
    else:assert d['max_blended_instances']>0
    if count==5000:Image.frombytes('RGBA',(d['width'],d['height']),(output/(label+'.rgba')).read_bytes()).save(output/(label+'.png'))
    assert hashlib.sha256(exe.read_bytes()).hexdigest()==exe_hash
    rows.append({'profile':profile,'arguments':args,'exit_code':r.returncode,'executable_sha256':exe_hash,'report':d});(output/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(label+' PASS draws='+str(d['max_draw_calls'])+' mean_ms='+str(round(d['frame_ms_mean'],3)),flush=True)
 (output/'acceptance.json').write_text(json.dumps({'passed':True,'native_executions':len(rows),'pixel_comparisons':sum(r['report']['reference_pixel_comparisons']+r['report']['graph_pose_pixel_comparisons'] for r in rows),'target_5000_under_200_draws':True,'camera_away_culling':True,'steady_engine_staging_growths':0,'window_created':False,'output_device_opened':False},indent=2))
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('output',type=Path);a=p.parse_args();run(a.output.resolve())
