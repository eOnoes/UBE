"""Real worker -> budgeted DX12 upload -> render -> last-handle eviction/cancel/fail."""
import argparse,json,re,subprocess,time
from pathlib import Path
from asset_root_smoke import changed
from native_env import native_env
from render_smoke import user32,wait_for_window,WM_CLOSE
from input_smoke import post_message
from window_capture import capture_client_image

def run(exe,out,mode):
    out.mkdir(parents=True,exist_ok=True)
    for name in ['request.signal','drop.signal']:(out/name).unlink(missing_ok=True)
    stdout=out/'stdout.log';stderr=out/'stderr.log'
    with stdout.open('wb') as so,stderr.open('wb') as se:
        proc=subprocess.Popen([str(exe),mode,str(out)],cwd=exe.parent.parent.parent,env=native_env(),stdout=so,stderr=se)
        def wait(marker):
            deadline=time.monotonic()+20
            while marker not in stderr.read_text(encoding='utf-8'):
                if proc.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic()>deadline:raise TimeoutError(marker+' '+stderr.read_text(encoding='utf-8')[-1000:])
                time.sleep(.02)
        def capture(name):
            time.sleep(.2);image=capture_client_image(hwnd).convert('RGB');image.save(out/name);return image
        try:
            hwnd=wait_for_window('UBE Asset Stream - '+mode,proc,20);user32.SetWindowPos(hwnd,-1,80,80,800,640,0);wait('STREAM_BOOTSTRAP')
            before=capture('before.png');magenta=sum(p[0]>100 and p[2]>100 and p[1]<60 for p in before.get_flattened_data());assert magenta>100,magenta
            (out/'request.signal').touch()
            if mode=='ready':
                wait('STREAM_READY');ready=capture('ready.png');green=sum(p[1]>40 and p[1]>p[0]*1.15 and p[1]>p[2]*1.1 for p in ready.get_flattened_data());assert green>100,green
                difference=changed(out/'before.png',out/'ready.png');assert difference>.01,difference
                marker=re.search(r'STREAM_READY gpu_bytes=(\d+) models=(\d+) partial_frames=(\d+) max_upload=(\d+)',stderr.read_text(encoding='utf-8'));assert marker,stderr.read_text(encoding='utf-8');gpu,models,partial,maximum=map(int,marker.groups());assert gpu>0 and models==2 and partial>0 and 0<maximum<=4096,marker.groups()
                (out/'drop.signal').touch();wait('STREAM_EMPTY')
            elif mode=='cancel':
                wait('STREAM_PARTIAL');wait('STREAM_EMPTY');difference=None
            else:
                wait('STREAM_FAILED');difference=None
            capture('after.png');retained=changed(out/'before.png',out/'after.png');assert retained<.001,retained
            if mode=='failed':
                warnings=[x for x in stdout.read_text(encoding='utf-8').splitlines() if 'asset request failed' in x];assert len(warnings)==1,warnings
            combined=stdout.read_text(encoding='utf-8')+stderr.read_text(encoding='utf-8');assert 'panicked at' not in combined and 'STREAM_ERROR' not in combined,combined[-1500:]
            post_message(hwnd,WM_CLOSE);code=proc.wait(timeout=8);assert code==0,code
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
    result={'mode':mode,'passed':True,'bootstrap_checker_pixels':magenta,'ready_pixel_change':difference,'placeholder_restored_pixel_difference':retained,'clean_exit':True,'markers':stderr.read_text(encoding='utf-8').splitlines()}
    (out/'results.json').write_text(json.dumps(result,indent=2),encoding='utf-8');return result

def main():
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();exe=a.executable.resolve();out=a.output_dir.resolve();out.mkdir(parents=True,exist_ok=True)
    rows=[run(exe,out/mode,mode) for mode in ['ready','cancel','failed']];(out/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(json.dumps(rows,indent=2))
if __name__=='__main__':main()
