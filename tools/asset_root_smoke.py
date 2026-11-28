"""Verify actual asset-root selection and model/audio/font I/O from unrelated CWDs."""
import argparse,ctypes,json,os,shutil,struct,subprocess,time
from pathlib import Path
from ctypes import wintypes
from PIL import Image,ImageChops
from native_env import native_env
from render_smoke import user32,wait_for_window,WM_CLOSE
from input_smoke import post_message
from debug_smoke import press
from window_capture import capture_client_image
user32.GetForegroundWindow.restype=wintypes.HWND
user32.GetWindowRect.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.RECT)];user32.GetWindowRect.restype=wintypes.BOOL
user32.mouse_event.argtypes=[wintypes.DWORD,wintypes.DWORD,wintypes.DWORD,wintypes.DWORD,ctypes.c_size_t]

def prepare(root,source,font=True):
    for name in ['models/BoxTextured.glb','models/BoxTextured.SOURCE.md','audio/footstep.wav']+(['fonts/IBMPlexMono-Regular.ttf','fonts/OFL.txt'] if font else []):
        target=root/name;target.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(source/name,target)
    shutil.copy2(source/'models/BoxTextured.glb',root/'models/BoxReload.glb')
    # Use an actual geometry variant; a material-only tint is intentionally not a
    # valid oracle until P3's material-factor implementation lands.
    data=(source/'models/BoxTextured.glb').read_bytes();length=struct.unpack_from('<I',data,12)[0]
    doc=json.loads(data[20:20+length]);start=20+length;bin_length=struct.unpack_from('<I',data,start)[0];binary=bytearray(data[start+8:start+8+bin_length]);done=set()
    for mesh in doc['meshes']:
        for primitive in mesh['primitives']:
            index=primitive['attributes']['POSITION']
            if index in done:continue
            done.add(index);a=doc['accessors'][index];view=doc['bufferViews'][a['bufferView']]
            assert a['componentType']==5126 and a['type']=='VEC3' and 'sparse' not in a
            for n in range(a['count']):
                offset=view.get('byteOffset',0)+a.get('byteOffset',0)+n*view.get('byteStride',12)
                xyz=struct.unpack_from('<3f',binary,offset);struct.pack_into('<3f',binary,offset,*[x*.55 for x in xyz])
            for key in ['min','max']:
                if key in a:a[key]=[x*.55 for x in a[key]]
    encoded=json.dumps(doc,separators=(',',':')).encode();encoded+=b' '*((-len(encoded))%4);binary+=b'\0'*((-len(binary))%4)
    glb=struct.pack('<III',0x46546c67,2,12+8+len(encoded)+8+len(binary))+struct.pack('<II',len(encoded),0x4e4f534a)+encoded+struct.pack('<II',len(binary),0x004e4942)+binary
    (root/'models/BoxChanged.glb').write_bytes(glb)
    (root/'models/BoxChanged.SOURCE.md').write_text('Generated test derivative of BoxTextured.glb: positions uniformly scaled by 0.55; retain BoxTextured.SOURCE.md attribution.',encoding='utf-8')
    scene=json.loads((source/'scenes/orbit.scene.json').read_text(encoding='utf-8'))
    for i,node in enumerate(n for n in scene['entities'] if n.get('model')):
        node['model']=('assets/' if i==0 else '')+'models/BoxTextured.glb';node.pop('model_id',None)
    (root/'scenes').mkdir(parents=True,exist_ok=True);(root/'scenes/root.scene.json').write_text(json.dumps(scene),encoding='utf-8')

def changed(a,b):
    a=Image.open(a).convert('RGB');b=Image.open(b).convert('RGB')
    if a.size!=b.size:raise AssertionError(f'Capture size changed from {a.size} to {b.size}; geometry comparison is inconclusive')
    d=ImageChops.difference(a,b)
    return sum(max(p)>25 for p in d.get_flattened_data())/(a.width*a.height)

def run(exe,out,profile):
    out.mkdir(parents=True,exist_ok=True);repo=exe.parent.parent.parent;data=out/'game-data';source=repo/'assets'
    if profile!='asset-free':prepare(data,source,profile!='missing-font')
    cwd=out/'unrelated';cwd.mkdir(exist_ok=True);binary=exe;expected={'explicit':'Explicit','environment':'Environment','executable':'Executable','development':'Development','missing-font':'Explicit','asset-free':'Development'}.get(profile)
    chosen=data;env=native_env();env.update({'UBE_FIXTURE_ROOT_PROFILE':profile,'UBE_FIXTURE_SIGNAL':str(out/'start.signal'),'UBE_FIXTURE_SAVE':str(out/'reload.scene.json')})
    signal=out/'start.signal';signal.unlink(missing_ok=True)
    if profile in ['explicit','missing-font','bad-font','bad-root','escape']:
        env['UBE_FIXTURE_ASSET_ROOT']=str(data if profile!='bad-root' else out/'not-a-directory')
        env['UBE_ASSET_ROOT']=str(out/'wrong-environment-root' if profile!='bad-root' else data)
    elif profile=='environment':env['UBE_ASSET_ROOT']=str(data)
    else:
        env.pop('UBE_ASSET_ROOT',None)
        if profile=='asset-free':chosen=cwd/'assets'
        if profile=='executable':
            bundle=out/'bundle';bundle.mkdir(exist_ok=True);binary=bundle/exe.name;shutil.copy2(exe,binary);shutil.copytree(data,bundle/'assets',dirs_exist_ok=True);chosen=bundle/'assets'
        elif profile=='development':
            shutil.copytree(data,cwd/'assets',dirs_exist_ok=True);chosen=cwd/'assets'
    if profile=='bad-font':(data/'fonts/invalid.ttf').write_bytes(b'invalid font bytes')
    if profile=='escape':
        (out/'outside.bin').write_bytes(b'1234')
        sample=(source/'models/BoxTextured.glb').read_bytes();json_len=struct.unpack_from('<I',sample,12)[0]
        escaped=json.loads(sample[20:20+json_len]);escaped['buffers'][0]['uri']='../../outside.bin'
        (data/'models/bad.gltf').write_text(json.dumps(escaped),encoding='utf-8')
        doc=json.loads((data/'scenes/root.scene.json').read_text(encoding='utf-8'));next(n for n in doc['entities'] if n.get('model'))['model']='models/bad.gltf';(data/'scenes/root.scene.json').write_text(json.dumps(doc),encoding='utf-8')
    stdout=out/'stdout.log';stderr=out/'stderr.log'
    def wait_text(path,text,after=0):
        deadline=time.monotonic()+15
        while text not in path.read_text(encoding='utf-8')[after:]:
            if child.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8'))
            if time.monotonic()>deadline:raise TimeoutError('Missing marker: '+text)
            time.sleep(.02)
    def inspector(visible):
        user32.SetWindowPos(hwnd,-1,0,0,0,0,0x0001|0x0002)
        user32.BringWindowToTop(hwnd);user32.SetForegroundWindow(hwnd)
        if user32.GetForegroundWindow()!=hwnd:
            r=wintypes.RECT();user32.GetWindowRect(hwnd,ctypes.byref(r));user32.SetCursorPos(r.left+60,r.top+12);user32.mouse_event(2,0,0,0,0);user32.mouse_event(4,0,0,0,0)
        deadline=time.monotonic()+3
        while user32.GetForegroundWindow()!=hwnd:
            if time.monotonic()>deadline:raise TimeoutError('Owned root fixture did not receive focus')
            time.sleep(.01)
        after=len(stdout.read_text(encoding='utf-8'));press(hwnd,0x72);wait_text(stdout,'debug inspector visibility changed visible='+str(visible).lower(),after)
    with stdout.open('wb') as so,stderr.open('wb') as se:
        child=subprocess.Popen([str(binary),'asset-root'],cwd=cwd,env=env,stdout=so,stderr=se)
        try:
            if profile=='escape':
                hwnd=wait_for_window('UBE Asset Root Check - '+profile,child,20);wait_text(stdout,'renderer initialized');wait_text(stdout,'dependency escapes asset root');time.sleep(.2)
                image=capture_client_image(hwnd).convert('RGB');image.save(out/'escape-placeholder.png')
                if sum(p[0]>100 and p[2]>100 and p[1]<60 for p in image.get_flattened_data())<100:raise AssertionError('Escaping dependency has no visible checker')
                if 'panicked at' in stderr.read_text(encoding='utf-8'):raise AssertionError('Escaping dependency panicked')
                post_message(hwnd,WM_CLOSE);code=child.wait(timeout=8)
                if code!=0:raise AssertionError('Escaping dependency runtime did not close cleanly')
                return {'profile':profile,'passed':True,'controlled_error':'dependency escapes asset root','placeholder_visible':True,'exit_code':code}
            if profile in ['bad-root','bad-font']:
                code=child.wait(timeout=15);text=stdout.read_text(encoding='utf-8')+stderr.read_text(encoding='utf-8')
                wanted={'bad-root':'asset root','bad-font':'invalid UI font','escape':'dependency escapes asset root'}[profile]
                if code==0 or wanted not in text or 'panicked at' in text or 'renderer initialized' in text:raise AssertionError('Invalid asset choice did not fail contextually: '+text[-800:])
                if profile in ['bad-root','bad-font'] and 'native window created' in text:raise AssertionError('Invalid root/font opened a native window')
                return {'profile':profile,'passed':True,'controlled_error':wanted,'exit_code':code}
            hwnd=wait_for_window('UBE Asset Root Check - '+profile,child,20);wait_text(stdout,'renderer initialized');time.sleep(.2)
            image=capture_client_image(hwnd).convert('RGB');image.save(out/'before.png')
            if profile!='asset-free' and sum(p[1]>40 and p[1]>p[0]*1.15 and p[1]>p[2]*1.1 for p in image.get_flattened_data())<100:raise AssertionError('Root models did not render')
            signal.touch();wait_text(stderr,'ROOT_FINISHED');time.sleep(.15);capture_client_image(hwnd).save(out/'after.png')
            difference=0.0
            if profile!='asset-free':
                difference=changed(out/'before.png',out/'after.png')
                if difference<.005:raise AssertionError('Dynamic rooted model did not change image')
                wait_text(stdout,'game sound playback requested')
            if profile=='asset-free':
                inspector(True);press(hwnd,0x74);wait_text(stdout,'debug scene saved');press(hwnd,0x78);wait_text(stderr,'ROOT_RELOADED');inspector(False)
            if profile in ['explicit','environment','executable','development']:
                inspector(True);press(hwnd,0x74);wait_text(stdout,'debug scene saved');save=out/'reload.scene.json';deadline=time.monotonic()+5
                while not save.exists():
                    if time.monotonic()>deadline:raise TimeoutError('No saved filesystem scene')
                    time.sleep(.02)
                doc=json.loads(save.read_text(encoding='utf-8'));next(n for n in doc['entities'] if n.get('model') and 'BoxChanged' in n['model'])['model']='models/BoxReload.glb';save.write_text(json.dumps(doc),encoding='utf-8')
                press(hwnd,0x78);wait_text(stderr,'ROOT_RELOADED');inspector(False);time.sleep(.2);capture_client_image(hwnd).save(out/'reloaded.png')
                if changed(out/'after.png',out/'reloaded.png')<.005:raise AssertionError('Reload did not resolve the new rooted model')
            post_message(hwnd,WM_CLOSE);code=child.wait(timeout=8)
            if code:raise AssertionError('Unclean root fixture exit')
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
    text=stdout.read_text(encoding='utf-8')+stderr.read_text(encoding='utf-8')
    if 'source='+expected not in text:raise AssertionError('Wrong asset root precedence')
    if text.count('legacy assets/ prefix is deprecated')!=(0 if profile=='asset-free' else 1):raise AssertionError('Legacy warning not once per root')
    if profile in ['missing-font','asset-free']:
        if 'using embedded UI font' not in text:raise AssertionError('No bootstrap font fallback')
    elif 'UI font loaded from asset root' not in text:raise AssertionError('Root font was not loaded')
    if profile!='asset-free' and 'audio initialized' not in text:raise AssertionError('Root audio not loaded')
    return {'profile':profile,'passed':True,'root_source':expected,'launch_cwd':str(cwd),'chosen_root':str(chosen),'dynamic_pixel_change':difference,'filesystem_scene_reload':profile in ['explicit','environment','executable','development','asset-free'],'clean_exit':True}

def main():
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();out=a.output_dir.resolve();exe=a.executable.resolve();rows=[]
    for profile in ['explicit','environment','executable','development','missing-font','asset-free','bad-root','bad-font','escape']:
        row=run(exe,out/profile,profile);rows.append(row);(out/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(json.dumps(row),flush=True)
if __name__=='__main__':main()
