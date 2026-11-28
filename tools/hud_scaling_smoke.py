"""Check actual GPU HUD scaling, notification expiry, inspector atlas and resize on Windows.
The UI multiplier exercises effective 100/150% rendering without changing OS settings.
Native DPI values are recorded separately; this is not a real monitor-transition claim.
"""
from native_env import native_env
import argparse,ctypes,json,os,re,subprocess,time
from pathlib import Path
from ctypes import wintypes
from PIL import Image
from render_smoke import user32,wait_for_window,capture_client,SW_RESTORE,WM_CLOSE,SWP_NOZORDER
from mutation_smoke import press
from input_smoke import post_message
user32.GetWindowRect.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.RECT)]
user32.GetWindowRect.restype=wintypes.BOOL


def resize_client(hwnd,width,height):
    user32.ShowWindow(hwnd,SW_RESTORE)
    client=wintypes.RECT();outer=wintypes.RECT()
    user32.GetClientRect(hwnd,ctypes.byref(client));user32.GetWindowRect(hwnd,ctypes.byref(outer))
    dw=outer.right-outer.left-(client.right-client.left);dh=outer.bottom-outer.top-(client.bottom-client.top)
    if not user32.SetWindowPos(hwnd,None,20,20,width+dw,height+dh,SWP_NOZORDER):raise ctypes.WinError(ctypes.get_last_error())
    time.sleep(.25)


def accent_run(path):
    image=Image.open(path).convert('RGB');pixels=image.load();best=0
    for y in range(min(400,image.height)):
        run=0
        for x in range(min(600,image.width)):
            if max(abs(pixels[x,y][i]-v) for i,v in enumerate((100,202,230)))<=3:run+=1;best=max(best,run)
            else:run=0
    if best<80:raise AssertionError(f'No continuous calibration meter in {path}: {best}')
    return best


def warning_pixels(path):
    image=Image.open(path).convert('RGB')
    return sum(max(abs(p[i]-v) for i,v in enumerate((239,202,112)))<=3 for p in image.get_flattened_data())


def check(exe,out,scale):
    out.mkdir(parents=True,exist_ok=True);signal=out/'start.signal';signal.unlink(missing_ok=True)
    stdout=out/'stdout.log';stderr=out/'stderr.log';env=native_env();env['UBE_FIXTURE_UI_SCALE']=str(scale)
    with stdout.open('wb') as so,stderr.open('wb') as se:
        child=subprocess.Popen([str(exe),'hud','--start-signal',str(signal)],cwd=exe.parent.parent.parent,env=env,stdout=so,stderr=se)
        try:
            hwnd=wait_for_window('UBE Mutation Check - hud',child,20);resize_client(hwnd,1280,720);signal.touch()
            capture_client(hwnd,out/'wide-early.png','textured');run=accent_run(out/'wide-early.png');early=warning_pixels(out/'wide-early.png')
            if early<60:raise AssertionError(f'Timed notice missing: {early}')
            # Clock must continue while inspector presentation replaces the HUD.
            press(hwnd,0x72,0x3D);time.sleep(4.2);press(hwnd,0x72,0x3D)
            capture_client(hwnd,out/'wide-expired.png','textured');late=warning_pixels(out/'wide-expired.png')
            if late>max(10,early*.05):raise AssertionError(f'Expired notice persisted/replayed: {early}->{late}')
            if abs(accent_run(out/'wide-expired.png')-run)>2:raise AssertionError('HUD atlas changed after inspector')
            resize_client(hwnd,800,600);capture_client(hwnd,out/'compact.png','textured');compact=accent_run(out/'compact.png')
            resize_client(hwnd,1280,720);capture_client(hwnd,out/'wide-restored.png','textured')
            if abs(accent_run(out/'wide-restored.png')-run)>2:raise AssertionError('HUD meter changed after resize')
            post_message(hwnd,WM_CLOSE);code=child.wait(timeout=8)
            if code:raise AssertionError(f'Engine exit {code}')
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
    text=stdout.read_text(encoding='utf-8');errors=stderr.read_text(encoding='utf-8')
    if 'panicked at' in errors or 'engine runtime stopped with an error' in text:raise AssertionError('Runtime failure')
    match=re.search(r'UI scale initialized native_scale=([0-9.]+) ui_scale=([0-9.]+)',text)
    if not match:raise AssertionError('Missing native/user scale receipt')
    return {'ui_multiplier':scale,'native_dpi_scale':float(match[1]),'effective_scale':float(match[1])*scale,'wide_meter_run_pixels':run,'compact_meter_run_pixels':compact,'toast_pixels_before':early,'toast_pixels_after_hidden_expiry':late,'passed':True,'clean_exit':True}


def main():
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();out=a.output_dir.resolve();exe=a.executable.resolve()
    rows=[check(exe,out/label,scale) for label,scale in [('100',1.0),('150',1.5)]]
    ratio=rows[1]['wide_meter_run_pixels']/rows[0]['wide_meter_run_pixels']
    if abs(ratio-1.5)>.04:raise AssertionError(f'Expected single 1.5x render scale, got {ratio}')
    report={'cases':rows,'meter_scale_ratio':ratio,'actual_windows_monitor_transition':'NOT RUN','passed':True};(out/'results.json').write_text(json.dumps(report,indent=2),encoding='utf-8');print(json.dumps(report))
if __name__=='__main__':main()
