"""Real metadata CLI + ID-first startup/dynamic/save/reload proof in an owned window."""
from __future__ import annotations
import argparse,ctypes,json,shutil,subprocess,time
from ctypes import wintypes
from pathlib import Path
from asset_root_smoke import prepare,changed
from debug_smoke import press
from input_smoke import post_message
from native_env import native_env
from render_smoke import user32,wait_for_window,WM_CLOSE
from window_capture import capture_client_image

def run(exe:Path,out:Path):
    out.mkdir(parents=True,exist_ok=True);repo=exe.parent.parent.parent;root=out/'game-data';prepare(root,repo/'assets',True)
    cli=exe.parent/'ube-asset.exe'
    def command(*paths):
        p=subprocess.run([str(cli),'new-meta','--root',str(root),'--json',*paths],capture_output=True,text=True,encoding='utf-8',timeout=20)
        if p.returncode:raise AssertionError(p.stderr)
        return json.loads(p.stdout)
    first=command();assert len(first)==6 and all(x['created'] for x in first),first
    initial={str(p.relative_to(root)):p.read_bytes() for p in root.rglob('*.meta')};second=command()
    assert all(not x['created'] for x in second) and all((root/k).read_bytes()==v for k,v in initial.items())
    model_id=json.loads((root/'models/BoxTextured.glb.meta').read_text(encoding='utf-8'))['id']
    changed_id=json.loads((root/'models/BoxChanged.glb.meta').read_text(encoding='utf-8'))['id']
    for before,after in [('BoxTextured','Moved'),('BoxChanged','ChangedMoved')]:
        for suffix in ['.glb','.glb.meta']:(root/f'models/{before}{suffix}').rename(root/f'models/{after}{suffix}')
    # Keep the old path occupied by visibly wrong geometry. IDs must win over it.
    shutil.copy2(root/'models/ChangedMoved.glb',root/'models/BoxTextured.glb');command('models/BoxTextured.glb')
    scene_path=root/'scenes/root.scene.json';scene=json.loads(scene_path.read_text(encoding='utf-8'));scene['version']=2
    for entity in scene['entities']:
        if entity.get('model'):entity.update(model_id=model_id,model='models/BoxTextured.glb')
    scene_path.write_text(json.dumps(scene),encoding='utf-8')
    cwd=out/'unrelated';cwd.mkdir(exist_ok=True);signal=out/'start.signal';signal.unlink(missing_ok=True)
    save=out/'saved.scene.json';env=native_env({'UBE_ASSET_ROOT':str(root),'UBE_FIXTURE_ASSET_ROOT':str(root),'UBE_FIXTURE_ROOT_PROFILE':'explicit','UBE_FIXTURE_ASSET_ID':changed_id,'UBE_FIXTURE_SIGNAL':str(signal),'UBE_FIXTURE_SAVE':str(save)})
    negative=[]
    def bad(name,wanted,recoverable=False):
        if recoverable:
            log=out/f'{name}.log';err=out/f'{name}-stderr.log'
            with log.open('wb') as so,err.open('wb') as se:
                child=subprocess.Popen([str(exe),'asset-root'],cwd=cwd,env=env,stdout=so,stderr=se)
                try:
                    hwnd=wait_for_window('UBE Asset Root Check - explicit',child,20);deadline=time.monotonic()+15
                    while wanted not in log.read_text(encoding='utf-8') or 'renderer initialized' not in log.read_text(encoding='utf-8'):
                        if child.poll() is not None:raise AssertionError('Missing ID metadata killed runtime')
                        if time.monotonic()>deadline:raise TimeoutError('No contextual missing metadata failure')
                        time.sleep(.01)
                    time.sleep(.3);image=capture_client_image(hwnd).convert('RGB');image.save(out/f'{name}-placeholder.png')
                    assert sum(p[0]>100 and p[2]>100 and p[1]<60 for p in image.get_flattened_data())>100
                    post_message(hwnd,WM_CLOSE);assert child.wait(timeout=8)==0
                finally:
                    if child.poll() is None:child.kill();child.wait(timeout=5)
            negative.append({'case':name,'passed':True,'placeholder_visible':True,'exit_code':0});return
        p=subprocess.run([str(exe),'asset-root'],cwd=cwd,env=env,capture_output=True,text=True,encoding='utf-8',timeout=20)
        text=p.stdout+p.stderr;(out/f'{name}.log').write_text(text,encoding='utf-8')
        assert p.returncode==1 and wanted in text and 'panicked at' not in text and 'renderer initialized' not in text,text[-1200:]
        negative.append({'case':name,'passed':True,'exit_code':p.returncode})
    meta=root/'models/ChangedMoved.glb.meta';normal=meta.read_bytes()
    try:
        meta.write_bytes((root/'models/Moved.glb.meta').read_bytes());bad('duplicate','duplicate asset ID')
        meta.write_bytes(b'{');bad('malformed','invalid metadata')
    finally:meta.write_bytes(normal)
    moved_meta=root/'models/Moved.glb.meta';moved_normal=moved_meta.read_bytes()
    try:
        moved_meta.unlink();missing=json.loads(json.dumps(scene))
        for entity in missing['entities']:
            if entity.get('model'):entity['model']='models/Moved.glb'
        scene_path.write_text(json.dumps(missing),encoding='utf-8');bad('missing-id-metadata','new-meta',recoverable=True)
    finally:
        moved_meta.write_bytes(moved_normal);scene_path.write_text(json.dumps(scene),encoding='utf-8')
    stdout=out/'stdout.log';stderr=out/'stderr.log'
    with stdout.open('wb') as so,stderr.open('wb') as se:
        proc=subprocess.Popen([str(exe),'asset-root'],cwd=cwd,env=env,stdout=so,stderr=se)
        def wait(path,marker,after=0):
            deadline=time.monotonic()+15
            while marker not in path.read_text(encoding='utf-8')[after:]:
                if proc.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic()>deadline:raise TimeoutError(marker)
                time.sleep(.02)
        def inspector(visible):
            user32.SetWindowPos(hwnd,-1,0,0,0,0,0x0001|0x0002);user32.BringWindowToTop(hwnd);user32.SetForegroundWindow(hwnd)
            if user32.GetForegroundWindow()!=hwnd:
                rect=wintypes.RECT();user32.GetWindowRect(hwnd,ctypes.byref(rect));user32.SetCursorPos(rect.left+60,rect.top+12);user32.mouse_event(2,0,0,0,0);user32.mouse_event(4,0,0,0,0)
            if user32.GetForegroundWindow()!=hwnd:raise AssertionError('Identity fixture did not receive focus')
            start=len(stdout.read_text(encoding='utf-8'));press(hwnd,0x72);wait(stdout,'debug inspector visibility changed visible='+str(visible).lower(),start)
        def capture(name):time.sleep(.2);capture_client_image(hwnd).save(out/name)
        try:
            hwnd=wait_for_window('UBE Asset Root Check - explicit',proc,20);wait(stdout,'renderer initialized');time.sleep(3);capture('before.png');capture('settled.png');assert changed(out/'before.png',out/'settled.png')<.0005
            signal.touch();wait(stderr,'ROOT_FINISHED');capture('dynamic.png')
            dynamic=changed(out/'before.png',out/'dynamic.png');assert dynamic>.005,dynamic
            inspector(True);press(hwnd,0x74);wait(stdout,'debug scene saved')
            saved=json.loads(save.read_text(encoding='utf-8'));assert saved['version']==5
            model_entities=[x for x in saved['entities'] if x.get('model')];assert {x['model_id'] for x in model_entities}=={model_id,changed_id}
            # A bad registry refresh must preserve the live scene and produce no callback.
            marker_count=stderr.read_text(encoding='utf-8').count('ROOT_RELOADED');start=len(stdout.read_text(encoding='utf-8'))
            try:
                meta.write_bytes(moved_normal);press(hwnd,0x78);wait(stdout,'debug asset registry refresh failed',start)
                assert stderr.read_text(encoding='utf-8').count('ROOT_RELOADED')==marker_count
            finally:meta.write_bytes(normal)
            inspector(False);capture('rejected.png');retained=changed(out/'dynamic.png',out/'rejected.png');assert retained<.002,retained
            # Both hints point to the wrong smaller model. The preserved original ID wins.
            for entity in model_entities:entity.update(model_id=model_id,model='models/BoxTextured.glb')
            save.write_text(json.dumps(saved),encoding='utf-8');inspector(True);press(hwnd,0x78);wait(stderr,'ROOT_RELOADED');inspector(False);capture('reloaded.png')
            reload_change=changed(out/'dynamic.png',out/'reloaded.png');assert reload_change>.005,reload_change
            restored=changed(out/'before.png',out/'reloaded.png');assert restored<.002,restored
            post_message(hwnd,WM_CLOSE);assert proc.wait(timeout=8)==0
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
    result={'passed':True,'metadata_created':len(first),'existing_metadata_bytes_preserved':True,'file_and_sidecar_rename':True,'id_wins_over_wrong_hint_at_startup_and_reload':True,'dynamic_id_uses_missing_hint':True,'saved_ids_preserved':True,'negative_cases':negative,'rejected_registry_reload_retains_scene':True,'dynamic_pixel_change':dynamic,'rejected_pixel_change':retained,'reload_pixel_change':reload_change,'restored_pixel_difference':restored,'clean_exit':True}
    (out/'results.json').write_text(json.dumps(result,indent=2),encoding='utf-8');return result

def main():
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args()
    print(json.dumps(run(a.executable.resolve(),a.output_dir.resolve()),indent=2))
if __name__=='__main__':main()
