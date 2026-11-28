"""Actual glTF authored/Mikk dual-UV/seam/bake CLI pipeline; outputs GPU-proof inputs."""
import argparse,base64,hashlib,json,shutil,struct,subprocess
from pathlib import Path

def run(exe,out):
 out.mkdir(parents=True,exist_ok=False);root=out/'sources';root.mkdir();rows=[]
 shutil.copyfile('assets/budgets.toml',root/'budgets.toml')
 positions=[(0.,0.,0.),(1.,0.,0.),(0.,1.,0.),(-1.,0.,0.)];uv=[(0.,0.),(1.,0.),(0.,1.),(1.,0.)]
 for authored in [False,True]:
  chunks=[b''.join(struct.pack('<fff',*v) for v in positions),struct.pack('<fff',0.,0.,1.)*4,b''.join(struct.pack('<ff',*v) for v in uv),b''.join(struct.pack('<ff',v[1],v[0]) for v in uv),struct.pack('<ffff',0.,1.,0.,1.)*4,struct.pack('<HHHHHH',0,1,2,0,2,3)]
  payload=b''.join(chunks);offset=0;views=[]
  for chunk in chunks:views.append({'buffer':0,'byteOffset':offset,'byteLength':len(chunk)});offset+=len(chunk)
  accessors=[{'bufferView':i,'componentType':5126,'count':4,'type':kind} for i,kind in enumerate(['VEC3','VEC3','VEC2','VEC2','VEC4'])];accessors[0].update(min=[-1,0,0],max=[1,1,0]);accessors.append({'bufferView':5,'componentType':5123,'count':6,'type':'SCALAR'})
  attrs={'POSITION':0,'NORMAL':1,'TEXCOORD_0':2,'TEXCOORD_1':3}
  if authored:attrs['TANGENT']=4
  doc={'asset':{'version':'2.0'},'scene':0,'scenes':[{'nodes':[0]}],'nodes':[{'mesh':0,'scale':[-2,3,1]}],'meshes':[{'primitives':[{'attributes':attrs,'indices':5}]}],'buffers':[{'byteLength':len(payload),'uri':'data:application/octet-stream;base64,'+base64.b64encode(payload).decode()}],'bufferViews':views,'accessors':accessors}
  (root/('authored.gltf' if authored else 'seam.gltf')).write_text(json.dumps(doc),encoding='utf-8')
 one=json.loads((root/'authored.gltf').read_text());del one['meshes'][0]['primitives'][0]['attributes']['TEXCOORD_1'];(root/'raw-authored.gltf').write_text(json.dumps(one),encoding='utf-8')
 sources={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir()}
 def cli(args,ok=True):
  r=subprocess.run([str(exe)]+list(map(str,args)),capture_output=True,text=True,encoding='utf-8',timeout=45);rows.append({'args':list(map(str,args)),'exit_code':r.returncode,'stdout':r.stdout,'stderr':r.stderr});(out/'commands.json').write_text(json.dumps(rows,indent=2));assert r.returncode==(0 if ok else 1),rows[-1];return json.loads(r.stdout) if ok else r.stderr
 def frames(path):
  data=path.read_bytes();assert struct.unpack_from('<I',data,8)[0]==3;n=struct.unpack_from('<I',data,12)[0];m=json.loads(data[96:96+n]);v=m['meshes'][0]['vertices'];return [struct.unpack_from('<18f',data,96+n+i*72) for i in range(v)]
 cli(['new-meta','--root',root,'--json']);base=['cook','--root',root,'--cache',out/'cache','--json']
 for name in ['seam','authored']:
  first=cli(base+[name+'.gltf','--output',out/(name+'.ubem')]);warm=cli(base+[name+'.gltf']);assert warm['cache_status']=='hit' and first['key']==warm['key'];assert first['vertex_stride']==88 and first['tangent_frames_uv0']==first['tangent_frames_uv1']>0
  verts=frames(out/(name+'.ubem'))
  if name=='seam':assert len(verts)==6 and {v[13] for v in verts}=={-1.,1.} and all(v[13]==-v[17] for v in verts)
  else:assert all(v[10:14]==(0.,1.,0.,1.) for v in verts)
 meta=root/'raw-authored.gltf.meta';doc=json.loads(meta.read_text());doc['settings']['cook']={'collision':'none','optimize':False};meta.write_text(json.dumps(doc));cli(base+['raw-authored.gltf','--output',out/'raw-authored.ubem']);assert all(v[10:14]==(0.,1.,0.,1.) and v[14:18]==(0.,0.,0.,0.) for v in frames(out/'raw-authored.ubem'))
 meta=root/'seam.gltf.meta';doc=json.loads(meta.read_text());original=meta.read_bytes();doc['settings']['cook']={'mode':'bake'};meta.write_text(json.dumps(doc));cli(base+['seam.gltf','--output',out/'baked.ubem']);meta.write_bytes(original)
 baked=frames(out/'baked.ubem');assert {v[0] for v in baked}=={-2.,0.,2.};assert all(v[13]==-v[17] for v in baked)
 raw=root/'authored.gltf';doc=json.loads(raw.read_text());original=raw.read_bytes();uri=doc['buffers'][0]['uri'];payload=bytearray(base64.b64decode(uri.split(',')[1]));offset=doc['bufferViews'][4]['byteOffset'];struct.pack_into('<f',payload,offset+12,2.);doc['buffers'][0]['uri']=uri.split(',')[0]+','+base64.b64encode(payload).decode();raw.write_text(json.dumps(doc));protected=(out/'authored.ubem').read_bytes();assert 'invalid tangent' in cli(base+['authored.gltf','--output',out/'authored.ubem','--force'],False);assert (out/'authored.ubem').read_bytes()==protected;raw.write_bytes(original)
 cli(['new-meta','--root',out,'--json'])
 assert sources=={name:hashlib.sha256((root/name).read_bytes()).hexdigest() for name in sources}
 result={'passed':True,'commands_passed':len(rows),'raw_authored_preserved':True,'mirrored_seams_split':True,'dual_uv_frames':True,'mirrored_bake':True,'failed_force_preserves_export':True,'source_bytes_unchanged':True,'payload_hashes':{n:hashlib.sha256((out/(n+'.ubem')).read_bytes()).hexdigest() for n in ['seam','authored','baked','raw-authored']},'window_created':False};(out/'results.json').write_text(json.dumps(result,indent=2));print(json.dumps(result),flush=True)
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();run(a.executable.resolve(),a.output_dir.resolve())
