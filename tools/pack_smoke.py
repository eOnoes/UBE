"""Real pack CLI/atomic/corruption/source-free checks with independent binary index verification."""
import argparse,hashlib,json,math,shutil,struct,subprocess,wave
from pathlib import Path
from PIL import Image

def run(exe,out):
 out.mkdir(parents=True,exist_ok=False);root=out/'sources';root.mkdir();expected=out/'expected';expected.mkdir()
 shutil.copyfile('assets/budgets.toml',root/'budgets.toml');shutil.copyfile('assets/models/BoxTextured.glb',root/'model.glb');shutil.copyfile('assets/fonts/IBMPlexMono-Regular.ttf',root/'font.ttf')
 Image.new('RGBA',(8,8),(110,70,30,255)).save(root/'image.png')
 for fmt in ['bc4','bc5','bc7']:
  for suffix in ['a','b']:shutil.copyfile(root/'image.png',root/(fmt+'-'+suffix+'.png'))
 with wave.open(str(root/'clip.wav'),'wb') as f:
  f.setparams((2,2,48000,0,'NONE','not compressed'));f.writeframes(b''.join(struct.pack('<hh',int(16000*math.sin(math.tau*440*n/48000)),int(14000*math.sin(math.tau*880*n/48000))) for n in range(24000)))
 names=['model.glb','image.png','surface.material.json','clip.wav','font.ttf','world.scene.json','unit.prefab.json']+[fmt+'-'+suffix+'.png' for fmt in ['bc4','bc5','bc7'] for suffix in ['a','b']];ids={n:f'{i+1:032x}' for i,n in enumerate(names)}
 binding={'asset':{'path':'stale-image.png','id':ids['image.png']},'tex_coord':0}
 (root/'surface.material.json').write_text(json.dumps({'version':1,'base_color_factor':[.3,.5,.8,.9],'base_color_texture':binding,'emissive_factor':[.2,.4,.7],'emissive_texture':binding,'alpha_mode':'mask','alpha_cutoff':.4,'double_sided':True}),encoding='utf-8')
 doc={'version':4,'entities':[{'id':1,'parent':None,'transform':{'translation':[0.,0.,0.],'rotation':[0.,0.,0.,1.],'scale':1.},'model':'stale-model.glb','model_id':ids['model.glb'],'material':'stale.material.json','material_id':ids['surface.material.json']}]}
 for name in ['world.scene.json','unit.prefab.json']:(root/name).write_text(json.dumps(doc),encoding='utf-8')
 rows=[]
 def command(args,success=True):
  r=subprocess.run([str(exe)]+list(map(str,args)),capture_output=True,text=True,encoding='utf-8',timeout=90);rows.append({'arguments':list(map(str,args)),'exit_code':r.returncode,'expected_success':success,'stdout':r.stdout,'stderr':r.stderr});(out/'commands.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');assert r.returncode==(0 if success else 1),rows[-1];return json.loads(r.stdout) if success else r.stderr
 command(['new-meta','--root',root,'--json'])
 for name in names:
  p=root/(name+'.meta');meta=json.loads(p.read_text());meta['id']=ids[name]
  if name.startswith(('bc4-','bc5-','bc7-')):
   fmt=name[:3];meta['settings']={'cook':{'format':fmt,'color_space':'srgb' if fmt=='bc7' else 'linear'}}
  p.write_text(json.dumps(meta,separators=(',',':')),encoding='utf-8')
 source_hashes={str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir() if p.is_file()}
 bundle=out/'assets.pak';base=['pack','--root',root,'--cache',out/'cache','--json','--output',bundle]
 first=command(base);data=bundle.read_bytes();assert data[:8]==b'UBEPAK'+bytes(2);version,n,size=struct.unpack_from('<IIQ',data,8);assert version==1 and len(data)==88+n+size
 index=data[88+size:];assert hashlib.sha256(index).hexdigest().encode()==data[24:88];entries=json.loads(index)['entries'];assert len(entries)==13
 assert [e['metadata']['id'] for e in entries]==sorted(ids.values());assert {e['path'] for e in entries}==set(names)
 for e in entries:assert hashlib.sha256(data[88+e['offset']:88+e['offset']+e['size']]).hexdigest()==e['sha256'] and e['metadata']['id']==ids[e['path']]
 assert first['source_ids_preserved'] and first['report']['unique_blobs']<13
 assert command(['check-pack','--json',bundle])['content_validated']
 command(base,False);assert bundle.read_bytes()==data
 command(base+['--force']);assert bundle.read_bytes()==data
 second=out/'second.pak';command(['pack','--root',root,'--cache',out/'cache','--json','--output',second]);assert second.read_bytes()==data
 bad=out/'bad-index.pak';b=bytearray(data);b[-1]^=1;bad.write_bytes(b);command(['check-pack','--json',bad],False)
 bad=out/'bad-blob.pak';b=bytearray(data);b[88]^=1;bad.write_bytes(b);assert 'hash' in command(['check-pack','--json',bad],False)
 scene=root/'world.scene.json';original=scene.read_bytes();broken=json.loads(original);broken['entities'][0]['model_id']='f'*32;broken['entities'][0]['model']='missing.glb';scene.write_text(json.dumps(broken),encoding='utf-8');command(base+['--force'],False);assert bundle.read_bytes()==data;scene.write_bytes(original)
 source=root/'clip.wav';original=source.read_bytes();source.write_bytes(original[:-1]);command(base+['--force'],False);assert bundle.read_bytes()==data;source.write_bytes(original)
 command(['pack','--root',bundle,'--output',out/'repacked.pak'],False)
 command(['pack','--root',root,'--output',out/'wrong.bin'],False)
 for name,export in [('model.glb','model.ubem'),('surface.material.json','surface.ubemat')]+[(fmt+'-a.png',fmt+'.dds') for fmt in ['bc4','bc5','bc7']]:command(['cook','--root',root,'--cache',out/'cache','--json',name,'--output',expected/export])
 assert {str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir() if p.is_file()}==source_hashes
 offline=out/'sources-offline';assert root.resolve().parent==out.resolve() and offline.resolve().parent==out.resolve() and not offline.exists();root.rename(offline)
 assert command(['check-pack','--json',bundle])['passed']
 assert not list(out.glob('.*.tmp'))
 result={'passed':True,'commands_passed':len(rows),'entries':13,'pack_sha256':hashlib.sha256(data).hexdigest(),'pack_bytes':len(data),'source_hashes_unchanged':True,'source_folder_absent':not root.exists(),'source_ids_preserved':True,'deterministic_warm_bytes':True,'protected_and_failed_force_preserved':True,'corrupt_index_and_blob_rejected':True,'pack':str(bundle),'expected_dir':str(expected),'window_created':False,'output_device_opened':False};(out/'results.json').write_text(json.dumps(result,indent=2),encoding='utf-8');print(json.dumps(result),flush=True)
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();run(a.executable.resolve(),a.output_dir.resolve())
