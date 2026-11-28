"""Raw source -> automatic worker cook/cache -> production GPU and normal audio proofs."""
import argparse,hashlib,json,math,os,shutil,struct,subprocess,wave
from pathlib import Path
from PIL import Image
from local_verification_lock import verification_lock

def main():
 p=argparse.ArgumentParser();p.add_argument('output',type=Path);a=p.parse_args();out=a.output.resolve();out.mkdir(parents=True,exist_ok=False)
 root=out/'sources';root.mkdir();expected=out/'expected';expected.mkdir()
 shutil.copyfile('assets/models/BoxTextured.glb',root/'model.glb')
 Image.new('RGBA',(8,8),(110,70,30,255)).save(root/'image.png')
 binding={'asset':{'path':'image.png'},'tex_coord':1,'sampler':{'wrap_u':'mirror','wrap_v':'clamp','mag':'nearest','min':'linear','mip':None}}
 (root/'surface.material.json').write_text(json.dumps({'version':1,'base_color_factor':[.3,.5,.8,.9],'base_color_texture':binding,'emissive_factor':[.2,.4,.7],'emissive_texture':binding,'alpha_mode':'mask','alpha_cutoff':.4,'double_sided':True}),encoding='utf-8')
 with wave.open(str(root/'clip.wav'),'wb') as f:
  f.setparams((2,2,48000,0,'NONE','not compressed'));f.writeframes(b''.join(struct.pack('<hh',int(16000*math.sin(math.tau*440*n/48000)),int(14000*math.sin(math.tau*880*n/48000))) for n in range(24000)))
 sources={};commands=[];rows=[]
 def cli(args):
  cmd=[str(Path('target/debug/ube-asset.exe').resolve())]+list(map(str,args));r=subprocess.run(cmd,capture_output=True,text=True,encoding='utf-8',timeout=60);commands.append({'command':cmd,'exit_code':r.returncode,'stdout':r.stdout,'stderr':r.stderr});(out/'commands.json').write_text(json.dumps(commands,indent=2));assert r.returncode==0,commands[-1];return json.loads(r.stdout)
 def cargo(profile,label,cmd,env,marker,crate):
  log=out/(label+'-'+profile+'.log')
  with log.open('w',encoding='utf-8') as f:r=subprocess.run(cmd,env=env,stdout=f,stderr=subprocess.STDOUT,timeout=180)
  text=log.read_text(encoding='utf-8');used=[p for p in (Path('target')/profile/'deps').glob(crate+'-*.exe') if str(p) in text]
  row={'profile':profile,'label':label,'command':cmd,'exit_code':r.returncode,'harnesses':{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in used},'markers':[line for line in text.splitlines() if marker in line]};rows.append(row);(out/'results.json').write_text(json.dumps(rows,indent=2));assert r.returncode==0 and len(used)==1 and row['markers'],log;print(profile+' '+label+' PASS',flush=True)
 with verification_lock():
  cli(['new-meta','--root',root,'--json'])
  for kind,source,export in [('model','model.glb','model.ubem'),('material','surface.material.json','surface.ubemat')]:
   report=cli(['cook','--root',root,'--cache',out/'reference-cache','--json',source,'--output',expected/export]);sources[kind]={'source':str(root/source),'expected':str(expected/export),'key':report['key'],'expected_sha256':hashlib.sha256((expected/export).read_bytes()).hexdigest()}
  meta=root/'image.png.meta';original_meta=meta.read_bytes()
  for label in ['bc4','bc5','bc7']:
   doc=json.loads(original_meta);doc['settings']={'cook':{'format':label,'color_space':'srgb' if label=='bc7' else 'linear'}};meta.write_text(json.dumps(doc),encoding='utf-8')
   cli(['cook','--root',root,'--cache',out/'reference-cache','--json','image.png','--output',expected/(label+'.dds')])
  meta.write_bytes(original_meta)
  before={str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir() if p.is_file()}
  for profile in ['debug','release']:
   for kind in ['model','material']:
    for warm in [False,True]:
     env=os.environ.copy();env.pop('UBE_DEV_EXPECT_HIT',None);env['UBE_'+kind.upper()+'_PROOF']=sources[kind]['expected'];env['UBE_DEV_COOK_SOURCE']=sources[kind]['source'];env['UBE_DEV_COOK_CACHE']=str(out/'automatic-cache'/profile/kind)
     if warm:env['UBE_DEV_EXPECT_HIT']='1'
     cmd=['cargo','test','-p','engine_render','--features','development-cook','--locked','--offline']+(['--release'] if profile=='release' else [])+[kind+'_proof::','--','--ignored','--nocapture','--test-threads=1']
     cargo(profile,kind+('-warm' if warm else '-cold'),cmd,env,kind.upper()+'_GPU_PASS','engine_render')
   env=os.environ.copy();env['UBE_DEV_COOK_TEXTURE']=str(root/'image.png');env['UBE_DEV_COOK_TEXTURE_EXPECTED']=str(expected)
   cmd=['cargo','test','-p','engine_render','--features','development-cook','--locked','--offline']+(['--release'] if profile=='release' else [])+['gpu_tests::','--','--ignored','--nocapture','--test-threads=1']
   cargo(profile,'texture-auto-bc-and-fallback',cmd,env,'BC_GPU_PASS','engine_render')
   env=os.environ.copy();env['UBE_DEVELOPMENT_COOK_PROOF_ROOT']=str(root);env['UBE_DEVELOPMENT_COOK_PROOF_CACHE']=str(out/'automatic-cache'/profile/'audio')
   cmd=['cargo','test','-p','engine_runtime','--features','development-cook','--locked','--offline']+(['--release'] if profile=='release' else [])+['development_cook_audio_worker_proof','--','--ignored','--nocapture','--test-threads=1']
   cargo(profile,'audio-cold-warm-repair',cmd,env,'DEV_COOK_AUDIO_PASS','engine_runtime')
  after={str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir() if p.is_file()};assert before==after
  (out/'acceptance.json').write_text(json.dumps({'passed':True,'source_hashes':before,'sources_unchanged':True,'cases':len(rows),'gpu_invocations':14,'audio_worker_invocations':2,'reference_cli_commands':len(commands),'inputs':sources,'window_created':False,'output_device_opened':False},indent=2))
if __name__=='__main__':main()
