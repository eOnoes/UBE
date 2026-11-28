"""Actual audio CLI cache/export/check proofs; no output device or window."""
import argparse,hashlib,json,math,shutil,struct,subprocess,wave
from pathlib import Path

def run(exe,out):
 out.mkdir(parents=True,exist_ok=False);root=out/'game-data';root.mkdir()
 shutil.copyfile('assets/budgets.toml',root/'budgets.toml')
 source=root/'clip.wav'
 def wav(frequency):
  with wave.open(str(source),'wb') as f:
   f.setparams((2,2,48000,0,'NONE','not compressed'))
   f.writeframes(b''.join(struct.pack('<hh',int(16000*math.sin(math.tau*frequency*n/48000)),int(14000*math.sin(math.tau*880*n/48000))) for n in range(24000)))
 wav(440);original_source=source.read_bytes();rows=[]
 def command(args,success=True,json_failure=False):
  p=subprocess.run([str(exe)]+list(map(str,args)),capture_output=True,text=True,encoding='utf-8',timeout=45)
  rows.append({'arguments':list(map(str,args)),'exit_code':p.returncode,'expected_success':success,'stdout':p.stdout,'stderr':p.stderr})
  (out/'commands.json').write_text(json.dumps(rows,indent=2),encoding='utf-8')
  assert p.returncode==(0 if success else 1),rows[-1]
  return json.loads(p.stdout) if success or json_failure else p.stderr
 command(['new-meta','--root',root,'--json'])
 meta=source.with_suffix('.wav.meta');doc=json.loads(meta.read_text());doc['id']='55555555555555555555555555555555';meta.write_text(json.dumps(doc,separators=(',',':')))
 base=['cook','--root',root,'--cache',out/'cache','--json','clip.wav']
 first=command(base+['--output',root/'clip.ogg']);output=(root/'clip.ogg').read_bytes()
 assert (first['channels'],first['sample_rate'],first['frames'])==(2,48000,24000) and first['producer_ran']
 assert output[:4]==b'OggS';assert len(output)<len(original_source)
 # Independently inspect page boundaries, serial, CRC and final sample granule.
 pos=0;seq=0
 while pos<len(output):
  assert output[pos:pos+5]==b'OggS'+bytes([0]);n=output[pos+26];end=pos+27+n+sum(output[pos+27:pos+27+n]);page=bytearray(output[pos:end])
  assert struct.unpack_from('<I',page,14)[0]==0x55424531 and struct.unpack_from('<I',page,18)[0]==seq
  expected=struct.unpack_from('<I',page,22)[0];page[22:26]=bytes(4);crc=0
  for v in page:
   crc^=v<<24
   for _ in range(8):crc=((crc<<1)^(0x04c11db7 if crc&0x80000000 else 0))&0xffffffff
  assert crc==expected
  if end==len(output):assert page[5]&4 and struct.unpack_from('<Q',page,6)[0]==24000
  pos=end;seq+=1
 command(['new-meta','--root',root,'--json'])
 hit=command(base);assert hit['key']==first['key'] and hit['cache_status']=='hit' and not hit['producer_ran']
 command(base+['--output',root/'clip.ogg'],False);assert (root/'clip.ogg').read_bytes()==output
 command(base+['--output',root/'clip.ogg','--force']);assert (root/'clip.ogg').read_bytes()==output
 obj=Path(first['cache_object']);bad=bytearray(obj.read_bytes());bad[-1]^=1;obj.write_bytes(bad)
 repaired=command(base);assert repaired['producer_ran'] and repaired['key']==first['key']
 wav(660);assert command(base)['key']!=first['key'];source.write_bytes(original_source)
 doc['settings']={'cook':{'quality':0.7}};meta.write_text(json.dumps(doc));assert command(base)['key']!=first['key']
 doc['settings']={'cook':{'unknown':1}};meta.write_text(json.dumps(doc));assert 'audio settings.cook' in command(base,False)
 doc['settings']={'cook':{'quality':2}};meta.write_text(json.dumps(doc));assert 'quality' in command(base,False)
 doc['settings']={};meta.write_text(json.dumps(doc));source.write_bytes(original_source[:-1]);command(base,False);source.write_bytes(original_source)
 command(['new-meta','--root',root,'--json'])
 assert command(['check','--root',root,'--json','clip.wav'])['assets'][0]['coverage']=='audio'
 preserved=command(['cook','--root',root,'--cache',out/'ogg-cache','--json','clip.ogg','--output',out/'preserved.ogg']);assert (out/'preserved.ogg').read_bytes()==output
 runtime=out/'runtime';runtime.mkdir();(runtime/'clip.ogg').write_bytes(output);(runtime/'bad.ogg').write_bytes(output[:-1]);shutil.copyfile('assets/budgets.toml',runtime/'budgets.toml')
 command(['new-meta','--root',runtime,'--json']);report=command(['check','--root',runtime,'--json','clip.ogg']);assert report['passed'] and report['content_coverage_complete'] and report['assets'][0]['content_decoded']
 report=command(['check','--root',runtime,'--json','bad.ogg'],False,True);assert any(x['rule']=='invalid_asset' for x in report['issues'])
 result={'passed':True,'commands_passed':len(rows),'cold_key':first['key'],'payload_sha256':hashlib.sha256(output).hexdigest(),'runtime_export':str(runtime/'clip.ogg'),'channels':2,'sample_rate':48000,'frames':24000,'decoded_bytes':first['decoded_bytes'],'cooked_bytes':len(output),'source_free_runtime':True,'ogg_passthrough_exact':True,'cache_hit_skips_producer':True,'cache_repaired':True,'source_and_quality_invalidation':True,'protected_export_unchanged':True,'window_created':False,'output_device_opened':False}
 (out/'results.json').write_text(json.dumps(result,indent=2),encoding='utf-8');print(json.dumps(result),flush=True)
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();run(a.executable.resolve(),a.output_dir.resolve())
