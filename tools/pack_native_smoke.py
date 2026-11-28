"""Packed source-ID resources -> actual runtime and production GPU adapters; no loose sources."""
import argparse,hashlib,json,os,subprocess
from pathlib import Path
from local_verification_lock import verification_lock
p=argparse.ArgumentParser();p.add_argument('cli',type=Path);p.add_argument('output',type=Path);a=p.parse_args();a.output.mkdir(parents=True,exist_ok=False);rows=[]
with verification_lock():
 for profile in ['debug','release']:
  fixture=json.loads((a.cli/profile/'results.json').read_text());bundle=Path(fixture['pack']);expected=Path(fixture['expected_dir']);assert not (a.cli/profile/'sources').exists()
  for kind in ['model','material','texture','runtime']:
   env=os.environ.copy()
   for key in ['UBE_DEV_COOK_SOURCE','UBE_DEV_COOK_CACHE','UBE_DEV_EXPECT_HIT','UBE_DEV_COOK_TEXTURE','UBE_PACK_VIRTUAL_PATH']:env.pop(key,None)
   env['UBE_PACK_PROOF']=str(bundle.resolve());crate='engine_runtime' if kind=='runtime' else 'engine_render';marker={'model':'MODEL_GPU_PASS','material':'MATERIAL_GPU_PASS','texture':'BC_GPU_PASS','runtime':'PACK_WORKER_PASS'}[kind]
   if kind=='model':env['UBE_MODEL_PROOF']=str(expected/'model.ubem');env['UBE_PACK_VIRTUAL_PATH']='model.glb';test='model_proof::'
   elif kind=='material':env['UBE_MATERIAL_PROOF']=str(expected/'surface.ubemat');env['UBE_PACK_VIRTUAL_PATH']='surface.material.json';test='material_proof::'
   elif kind=='texture':env['UBE_DEV_COOK_TEXTURE_EXPECTED']=str(expected);test='gpu_tests::'
   else:test='packed_resources_worker_scene_font_and_cleanup'
   cmd=['cargo','test','-p',crate,'--locked','--offline']+(['--release'] if profile=='release' else [])+[test,'--','--ignored','--nocapture','--test-threads=1'];log=a.output/(profile+'-'+kind+'.log')
   with log.open('w',encoding='utf-8') as f:r=subprocess.run(cmd,env=env,stdout=f,stderr=subprocess.STDOUT,timeout=180)
   text=log.read_text(encoding='utf-8');used=[p for p in (Path('target')/profile/'deps').glob(crate+'-*.exe') if str(p) in text]
   row={'profile':profile,'kind':kind,'command':cmd,'exit_code':r.returncode,'pack_sha256':hashlib.sha256(bundle.read_bytes()).hexdigest(),'harnesses':{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in used},'markers':[line for line in text.splitlines() if marker in line]};rows.append(row);(a.output/'results.json').write_text(json.dumps(rows,indent=2));assert r.returncode==0 and len(used)==1 and row['markers'],log
   if kind in ['model','material']:assert 'packed=true' in text
   if kind=='texture':assert text.count('packed=true')==6
   print(profile+' packed '+kind+' PASS',flush=True)
