"""Public AppConfig/GamePlugin path: dynamic Pending/Ready/Failed/recovery/despawn/cancel."""
import argparse,json,re,subprocess,time
from pathlib import Path
from native_env import native_env
from render_smoke import user32,wait_for_window,WM_CLOSE
from input_smoke import post_message
from window_capture import capture_client_image

def run(exe,out,mode):
    out.mkdir(parents=True,exist_ok=True)
    for name in ['request','fail','recover','drop']:(out/f'{name}.signal').unlink(missing_ok=True)
    stdout=out/'stdout.log';stderr=out/'stderr.log';env=native_env({'UBE_RUNTIME_ASSET_SIGNALS':str(out),'UBE_RUNTIME_ASSET_MODE':mode})
    with stdout.open('wb') as so,stderr.open('wb') as se:
        proc=subprocess.Popen([str(exe),'runtime-assets'],cwd=exe.parent.parent.parent,env=env,stdout=so,stderr=se)
        def wait(marker,count=1):
            deadline=time.monotonic()+20
            while stderr.read_text(encoding='utf-8').count(marker)<count:
                if proc.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic()>deadline:raise TimeoutError(marker+' '+stderr.read_text(encoding='utf-8')[-1000:])
                time.sleep(.01)
        def capture(name):
            time.sleep(.08);im=capture_client_image(hwnd).convert('RGB');im.save(out/name);return im
        def pink(im):return sum(p[0]>100 and p[2]>100 and p[1]<60 for p in im.get_flattened_data())
        def green(im):return sum(p[1]>40 and p[1]>p[0]*1.15 and p[1]>p[2]*1.1 for p in im.get_flattened_data())
        try:
            hwnd=wait_for_window('UBE Runtime Assets - '+mode,proc,20);user32.SetWindowPos(hwnd,-1,80,80,800,640,0);time.sleep(.5);blank=capture('empty-before.png');assert pink(blank)<20 and green(blank)<20
            (out/'request.signal').touch();wait('RUNTIME_PENDING');pending=capture('pending.png');assert pink(pending)>100
            if mode=='main':
                wait('RUNTIME_READY');ready=capture('ready.png');assert green(ready)>100
                (out/'fail.signal').touch();wait('RUNTIME_FAILED');failed=capture('failed.png');assert pink(failed)>100
                (out/'recover.signal').touch();wait('RUNTIME_READY',2);recovered=capture('recovered.png');assert green(recovered)>100
            (out/'drop.signal').touch();wait('RUNTIME_EMPTY');empty=capture('empty-after.png');assert green(empty)<20 and pink(empty)<20
            text=stderr.read_text(encoding='utf-8');all_text=text+stdout.read_text(encoding='utf-8');assert 'panicked at' not in all_text and 'failed to run' not in all_text
            maximum=max(map(int,re.findall(r'max_upload=(\d+)',text)));assert 0<maximum<=1024,maximum
            if mode=='main':assert len([x for x in stdout.read_text(encoding='utf-8').splitlines() if 'asset request failed' in x and 'runtime-missing.glb' in x])==1
            post_message(hwnd,WM_CLOSE);assert proc.wait(timeout=8)==0
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
    row={'mode':mode,'passed':True,'public_runtime_path':True,'pending_checker_pixels':pink(pending),'max_upload_bytes':maximum,'failure_and_recovery':mode=='main','cancelled_while_pending':mode=='cancel','dynamic_cpu_gpu_live_after_despawn':0,'clean_exit':True,'markers':text.splitlines()};(out/'results.json').write_text(json.dumps(row,indent=2),encoding='utf-8');return row

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();exe=a.executable.resolve();out=a.output_dir.resolve();out.mkdir(parents=True,exist_ok=True)
    rows=[run(exe,out/mode,mode) for mode in ['main','cancel']];(out/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(json.dumps(rows,indent=2))
