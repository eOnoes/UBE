"""Actual DX12 material shading, ordering, sharing, upload budgets and cleanup."""
import argparse,json,re,subprocess,time
from pathlib import Path
from PIL import Image
from asset_root_smoke import changed
from generate_material_fixture import CASES,generate
from input_smoke import post_message
from native_env import native_env
from render_smoke import display_color, wait_for_window, WM_CLOSE
from window_capture import capture_client_image

def run(exe,out):
    generate(exe.parent.parent.parent);out.mkdir(parents=True,exist_ok=True)
    for name in ['view.txt','drop.signal']:(out/name).unlink(missing_ok=True)
    stderr,stdout=out/'stderr.log',out/'stdout.log'
    with stdout.open('wb') as so,stderr.open('wb') as se:
        child=subprocess.Popen([str(exe),'materials',str(out)],cwd=exe.parent.parent.parent,env=native_env(),stdout=so,stderr=se)
        def wait(marker):
            deadline=time.monotonic()+25
            while marker not in stderr.read_text(encoding='utf-8'):
                if child.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8')+' '+stdout.read_text(encoding='utf-8')[-3000:])
                if time.monotonic()>deadline:raise TimeoutError(marker+' '+stderr.read_text(encoding='utf-8')[-1000:])
                time.sleep(.01)
        try:
            hwnd=wait_for_window('UBE Materials Check',child,20);wait('MATERIAL_BOOTSTRAP')
            for index,name in enumerate(CASES):
                (out/'view.txt').write_text(str(index),encoding='utf-8');wait('MATERIAL_VIEW '+str(index)+' ');time.sleep(.25)
                capture_client_image(hwnd).save(out/(name+'.png'))
            (out/'drop.signal').touch();wait('MATERIAL_RELEASED cpu=0 gpu=0')
            post_message(hwnd,WM_CLOSE);assert child.wait(timeout=8)==0
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
    imgs={n:Image.open(out/(n+'.png')).convert('RGB') for n in CASES};size=imgs['white'].size;assert all(i.size==size for i in imgs.values())
    def pixel(name,u=.5):return imgs[name].getpixel((round(size[0]*u),size[1]//2))
    def close(a,b,tolerance=2):return max(abs(x-y) for x,y in zip(a,b))<=tolerance
    def red(p):return p[0]>190 and p[1]<10 and p[2]<10
    def blue(p):return p[2]>190 and p[0]<10 and p[1]<10
    def green(p):return p[1]>190 and p[0]<10 and p[2]<10
    assert min(pixel('white'))>190,pixel('white')
    tint=pixel('tint');assert tint[0]>190 and max(tint[1:])<80,tint
    assert green(pixel('untextured')),pixel('untextured')
    assert close(pixel('opaque-alpha',.45),pixel('white'))
    background=imgs['mask'].getpixel((5,5));assert close(pixel('mask',.45),background) and close(pixel('mask',.55),pixel('white'))
    blend=changed(out/'blend.png',out/'blend-reversed.png');assert blend<.0005,blend
    r,g,b=pixel('blend');assert r>b>g and g<100,(r,g,b)
    sided=changed(out/'front.png',out/'double-back.png');assert sided<.0005,sided
    assert close(pixel('single-back'),background),pixel('single-back')
    assert max(pixel('dark'))<3
    # The black-base fixture emits unit red or green on UV1 before tone mapping.
    assert close(pixel('emissive',.45), display_color((1,0,0))), pixel('emissive',.45)
    assert close(pixel('emissive',.55), display_color((0,1,0))), pixel('emissive',.55)
    assert red(pixel('uv0',.45)) and blue(pixel('uv0',.55))
    assert blue(pixel('uv1',.45)) and red(pixel('uv1',.55))
    assert red(pixel('repeat')) and blue(pixel('clamp')) and red(pixel('mirror'))
    assert blue(pixel('nearest'));linear=pixel('linear');assert linear[0]>120 and linear[2]>120 and linear[1]<10,linear
    assert green(pixel('occluded')),pixel('occluded')
    text=stderr.read_text(encoding='utf-8');assert 'panicked at' not in text and 'MATERIAL_ERROR' not in text
    marker=re.search(r'MATERIAL_VIEW 20 gpu=(\d+) images=(\d+) samplers=(\d+) materials=(\d+) primitives=(\d+) max_upload=(\d+) partial=(\d+)',text);assert marker,text
    gpu,images,samplers,materials,primitives,maximum,partial=map(int,marker.groups());assert (images,samplers,materials,primitives)==(1,1,2,2) and 0<maximum<=128 and partial>0
    result={'passed':True,'views':len(CASES),'blend_reversed_order_difference':blend,'double_back_front_difference':sided,'samples':{n:pixel(n) for n in CASES},'shared_model_gpu_bytes':gpu,'shared_images':images,'shared_samplers':samplers,'distinct_materials':materials,'primitives':primitives,'max_payload_upload_per_frame':maximum,'partial_frames':partial,'emissive_texture_uv1_verified':True,'final_cpu_gpu_zero':True,'clean_exit':True}
    (out/'results.json').write_text(json.dumps(result,indent=2),encoding='utf-8');return result
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();print(json.dumps(run(a.executable.resolve(),a.output_dir.resolve()),indent=2))
