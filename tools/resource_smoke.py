"""Actual typed resources: shared partial uploads, cancellation, override and final owner release."""
import argparse,json,re,subprocess,time,hashlib,struct
from pathlib import Path
from PIL import Image
from generate_resource_fixture import generate
from input_smoke import post_message
from render_smoke import wait_for_window,WM_CLOSE
from native_env import native_env
from window_capture import capture_client_image
from asset_root_smoke import changed
from model_pose_smoke import half_difference

def expected_payloads(root):
    # Published current GPU ABI: two tangent frames, linear RGBA, u32 indices, five 16-byte
    # material records (base, emissive/cutoff, flags, surface and map UVs). Read the independent source fixture's actual counts.
    meshes=[]
    for name in ['a.glb','b.glb']:
        raw=(root/name).read_bytes()
        assert raw[:4]==b'glTF' and len(raw)>=20
        length,kind=struct.unpack_from('<II',raw,12);assert kind==0x4e4f534a and length<=len(raw)-20
        model=json.loads(raw[20:20+length]);assert len(model['meshes'])==1 and len(model['meshes'][0]['primitives'])==1
        primitive=model['meshes'][0]['primitives'][0]
        vertices=model['accessors'][primitive['attributes']['POSITION']]['count']
        indices=model['accessors'][primitive['indices']]['count']
        assert vertices==4 and indices==6
        meshes.append(vertices*88+indices*4)
    assert meshes[0]==meshes[1]
    with Image.open(root/'shared.png') as image:
        assert image.mode=='RGBA' and image.size==(128,128)
        width,height=image.size
    image_bytes=0
    while True:
        image_bytes+=width*height*4
        if width==height==1:break
        width,height=max(1,width//2),max(1,height//2)
    material_bytes=5*16
    shared=image_bytes+sum(meshes)+2*material_bytes
    survived=shared-meshes[0];linear=shared+image_bytes
    return dict(vertex_stride=88,index_stride=4,mesh_bytes=meshes[0],image_bytes=image_bytes,
                material_bytes=material_bytes,survived=survived,shared=shared,linear=linear,
                uv=shared+material_bytes,written=linear+material_bytes,
                stale=shared-material_bytes,one_owner=survived-material_bytes)

def run(exe,out):
    out.mkdir(parents=True,exist_ok=True);root=generate(out/'game-data',exe.parent/'ube-asset.exe')
    expected=expected_payloads(root)
    layout=subprocess.run([str(exe),'resource-layout'],capture_output=True,text=True,timeout=10,env=native_env())
    assert layout.returncode==0 and json.loads(layout.stdout)==expected,(layout.stdout,layout.stderr,expected)
    (out/'layout.json').write_text(json.dumps(expected,indent=2),encoding='utf-8')
    signals=['restore','linear','drop-linear','uv','drop-uv','bad','drop-resources','drop-left','drop-right']
    for s in signals:(out/(s+'.signal')).unlink(missing_ok=True)
    stderr,stdout=out/'stderr.log',out/'stdout.log'
    with stdout.open('wb') as so,stderr.open('wb') as se:
        child=subprocess.Popen([str(exe),'resources',str(out)],cwd=out,env=native_env({'UBE_ASSET_ROOT':str(root)}),stdout=so,stderr=se)
        def wait(marker):
            end=time.monotonic()+25
            while marker not in stderr.read_text(encoding='utf-8'):
                if child.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8')+' '+stdout.read_text(encoding='utf-8')[-2500:])
                if time.monotonic()>end:raise TimeoutError(marker+' '+stderr.read_text(encoding='utf-8')[-1500:])
                time.sleep(.01)
        def picture(name):
            time.sleep(.25);capture_client_image(hwnd).save(out/(name+'.png'))
        def advance(signal,marker):
            (out/(signal+'.signal')).touch();wait(marker)
        try:
            hwnd=wait_for_window('UBE Shared Resources Check',child,20);wait('RESOURCE_CANCELLED');wait('RESOURCE_SURVIVED')
            advance('restore','RESOURCE_SHARED');picture('shared')
            advance('linear','RESOURCE_LINEAR gpu=');picture('linear')
            assert changed(out/'shared.png',out/'linear.png')<.0005
            advance('drop-linear','RESOURCE_LINEAR_RELEASED')
            advance('uv','RESOURCE_UV_REJECTED');picture('incompatible')
            assert half_difference(out/'shared.png',out/'incompatible.png',False)>.005
            assert half_difference(out/'shared.png',out/'incompatible.png',True)<.0005
            advance('drop-uv','RESOURCE_UV_RESTORED');picture('restored')
            assert changed(out/'shared.png',out/'restored.png')<.0005
            advance('bad','RESOURCE_FAILURE_ISOLATED');picture('rejected')
            rejected=changed(out/'shared.png',out/'rejected.png');assert rejected<.0005,rejected
            advance('drop-resources','RESOURCE_STALE_BINDING');picture('stale')
            left=half_difference(out/'shared.png',out/'stale.png',False);right=half_difference(out/'shared.png',out/'stale.png',True);assert left>.005 and right<.0005,(left,right)
            stale=Image.open(out/'stale.png').convert('RGB');magenta=sum(r>150 and b>150 and g<50 for r,g,b in stale.crop((0,0,stale.width//2,stale.height)).get_flattened_data());assert magenta>100,magenta
            advance('drop-left','RESOURCE_ONE_OWNER');picture('one-owner')
            assert half_difference(out/'shared.png',out/'one-owner.png',True)<.0005
            advance('drop-right','RESOURCE_RELEASED');picture('released')
            post_message(hwnd,WM_CLOSE);assert child.wait(timeout=8)==0
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
    image=Image.open(out/'shared.png').convert('RGB');lp=image.getpixel((round(image.width*.33),image.height//2));rp=image.getpixel((round(image.width*.67),image.height//2));assert lp[1]>190 and lp[0]<100 and rp[0]>190 and rp[1]<100,(lp,rp)
    text=stderr.read_text(encoding='utf-8');assert 'panicked at' not in text and 'RESOURCE_ERROR' not in text
    shared=re.search(r'RESOURCE_SHARED gpu=(\d+) written=(\d+) reused=(\d+) cpu=(\d+)',text);assert shared,text
    gpu,written,reused,cpu=map(int,shared.groups());assert gpu==written==expected['shared'] and reused>65536
    final=re.search(r'RESOURCE_RELEASED cpu=0 gpu=0 written=(\d+) reused=(\d+)',text);assert final and int(final.group(1))==expected['written'],text
    result={'passed':True,'partial_upload_owner_cancellation_survived':True,'two_models_and_standalone_resources_share':True,'stale_id_hint_resolved':True,'unique_shared_gpu_bytes':gpu,'actual_shared_payload_writes':written,'reused_payload_bytes_before_linear':reused,'shared_cpu_bytes':cpu,'max_payload_bytes_per_frame':128,'linear_srgb_cpu_shared_gpu_separate':True,'total_payload_with_linear_and_uv':expected['written'],'expected_payloads':expected,'incompatible_uv_override_rejected_and_restored':True,'rejected_material_image_difference':rejected,'stale_binding_left_difference':left,'stale_binding_right_difference':right,'fallback_magenta_pixels':magenta,'final_cpu_gpu_zero':True,'final_cpu_weak_image_expired':True,'clean_exit':True,'fixture_hashes':{str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in root.iterdir() if p.is_file()},'markers':text.splitlines()}
    (out/'results.json').write_text(json.dumps(result,indent=2),encoding='utf-8');return result
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();print(json.dumps(run(a.executable.resolve(),a.output_dir.resolve()),indent=2))
