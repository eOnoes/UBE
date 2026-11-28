"""Public-facade configuration acceptance: actual windows, surface status and GPU frames."""
from native_env import native_env
import argparse,ctypes,json,math,os,re,subprocess,time
from pathlib import Path
from ctypes import wintypes
from window_capture import capture_client_image
from render_smoke import display_color, user32, wait_for_window, WM_CLOSE
from input_smoke import post_message
user32.GetWindowLongW.argtypes=[wintypes.HWND,ctypes.c_int];user32.GetWindowLongW.restype=ctypes.c_long
user32.GetClientRect.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.RECT)];user32.GetClientRect.restype=wintypes.BOOL

def bounds(image):
    image=image.convert('RGB');pixels=image.load();xs=[];ys=[]
    for y in range(image.height):
        for x in range(image.width):
            p=pixels[x,y]
            if p[1]>40 and p[1]>p[0]*1.15 and p[1]>p[2]*1.1:xs.append(x);ys.append(y)
    return None if not xs else [min(xs),min(ys),max(xs)+1,max(ys)+1]

def run(exe,out,profile):
    out.mkdir(parents=True,exist_ok=True);env=native_env();env['UBE_FIXTURE_SETTINGS']=profile
    stdout=out/'stdout.log';stderr=out/'stderr.log'
    with stdout.open('wb') as so,stderr.open('wb') as se:
        child=subprocess.Popen([str(exe),'settings'],cwd=exe.parent.parent.parent,env=env,stdout=so,stderr=se)
        try:
            hwnd=wait_for_window('UBE Settings Check - '+profile,child,20);deadline=time.monotonic()+15
            while 'SETTINGS_PRESENT' not in stderr.read_text(encoding='utf-8'):
                if child.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic()>deadline:raise TimeoutError('No presentation-ready hook')
                time.sleep(.02)
            time.sleep(.45)
            image=capture_client_image(hwnd).convert('RGB');image.save(out/'frame.png');box=bounds(image)
            style=user32.GetWindowLongW(hwnd,-16);resizable=bool(style&0x00040000)
            text=stdout.read_text(encoding='utf-8');native=float(re.search(r'UI scale initialized native_scale=([0-9.]+)',text)[1])
            if profile in ['default','custom']:
                expected=(round((960 if profile=='custom' else 800)*native),round((540 if profile=='custom' else 600)*native))
                if image.size!=expected:raise AssertionError(f'Client size {image.size} != {expected}')
                if resizable!=(profile=='default'):raise AssertionError('Resize style ignored')
            if profile=='borderless' and 'borderless=true' not in text:raise AssertionError('Fullscreen request ignored')
            if profile=='maximized' and 'maximized=true' not in text:raise AssertionError('Maximized request ignored')
            linear=[.25,.025,.04] if profile=='custom' else [.05,.15,.30]
            expected=display_color(linear);actual=image.getpixel((5,5))
            if max(abs(a-b) for a,b in zip(actual,expected))>3:raise AssertionError(f'Clear color ignored: {actual} vs {expected}')
            clipped=profile in ['near-clipped','far-clipped']
            if (box is None)!=clipped:raise AssertionError(f'Geometry clip/visibility mismatch: {profile} {box}')
            hook=re.search(r'SETTINGS_PRESENT requested=(\w+) actual=(\w+) fallback=(true|false)',stderr.read_text(encoding='utf-8'))
            if not hook:raise AssertionError('No engine-owned presentation receipt')
            requested,actual_mode,fallback=hook.groups()
            wanted={'uncapped':'Uncapped','mailbox':'Mailbox'}.get(profile,'Vsync')
            if requested!=wanted:raise AssertionError('Requested mode ignored')
            if requested=='Vsync' and actual_mode not in ['Fifo','FifoRelaxed']:raise AssertionError('Default disabled vsync')
            if requested=='Mailbox' and (actual_mode!='Mailbox')!=(fallback=='true'):raise AssertionError('Missing fallback report')
            post_message(hwnd,WM_CLOSE);code=child.wait(timeout=8)
            if code:raise AssertionError(f'Exit {code}')
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
    result={'profile':profile,'passed':True,'client_pixels':list(image.size),'native_scale':native,'resizable_style':resizable,'clear_corner_rgb':actual,'green_bounds':box,'requested':requested,'actual':actual_mode,'fallback':fallback=='true'}
    (out/'result.json').write_text(json.dumps(result,indent=2),encoding='utf-8');return result

def main():
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();out=a.output_dir.resolve();exe=a.executable.resolve()
    profiles=['default','custom','borderless','maximized','uncapped','mailbox','fov-wide','near-clipped','far-default','far-clipped','third-near','third-far','third-offset','top-low','top-high']
    results={}
    for name in profiles:
        results[name]=run(exe,out/name,name);print(json.dumps(results[name]),flush=True)
    width=lambda name:results[name]['green_bounds'][2]-results[name]['green_bounds'][0]
    if width('fov-wide')>=width('default')*.6:raise AssertionError('FOV did not widen actual GPU projection')
    if width('third-far')>=width('third-near')*.8:raise AssertionError('Third-person distance ignored')
    center=lambda name:sum(results[name]['green_bounds'][::2])*.5
    if center('third-offset')>=center('third-near')-20:raise AssertionError('Local shoulder offset ignored')
    if width('top-high')>=width('top-low')*.6:raise AssertionError('Top-down height ignored')
    report={'passed':True,'cases':results,'fov_width_ratio':width('fov-wide')/width('default'),'top_down_width_ratio':width('top-high')/width('top-low'),'third_person_width_ratio':width('third-far')/width('third-near')}
    (out/'results.json').write_text(json.dumps(report,indent=2),encoding='utf-8');print(json.dumps({k:v for k,v in report.items() if k!='cases'}))
if __name__=='__main__':main()
