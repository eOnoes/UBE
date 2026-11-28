"""Check shared HUD/inspector atlas ownership and minimized-frame survival."""
from native_env import native_env
import argparse,json,subprocess,time
from pathlib import Path
from PIL import Image,ImageChops,ImageStat
from mutation_smoke import press
from render_smoke import capture_client,user32,wait_for_window,WM_CLOSE,SW_MINIMIZE,SW_RESTORE
from input_smoke import post_message

def main():
 p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,default=Path('target/release/engine-mutation-check.exe'));p.add_argument('--output-dir',type=Path,default=Path('artifacts/hud-toggle'));a=p.parse_args();exe=a.executable.resolve();out=a.output_dir.resolve();out.mkdir(parents=True,exist_ok=True);signal=out/'start.signal';signal.unlink(missing_ok=True)
 stdout=out/'stdout.log';stderr=out/'stderr.log'
 with stdout.open('wb') as so,stderr.open('wb') as se:
  child=subprocess.Popen([str(exe),'swap-model','--start-signal',str(signal)],cwd=exe.parent.parent.parent,stdout=so,stderr=se, env=native_env())
  try:
   hwnd=wait_for_window('UBE Mutation Check - swap-model',child,20);time.sleep(.3);signal.touch();deadline=time.monotonic()+15
   while time.monotonic()<deadline:
    if child.poll() is not None:raise RuntimeError(stderr.read_text(errors='replace'))
    if 'step=finished ok' in stderr.read_text(errors='replace'):break
    time.sleep(.05)
   else:raise TimeoutError('No completed fixture marker')
   capture_client(hwnd,out/'before.png','textured')
   for _ in range(3):press(hwnd,0x72,0x3D);press(hwnd,0x72,0x3D)
   capture_client(hwnd,out/'after-toggle.png','textured')
   user32.ShowWindow(hwnd,SW_MINIMIZE);time.sleep(.4);user32.ShowWindow(hwnd,SW_RESTORE);time.sleep(.6)
   capture_client(hwnd,out/'after-restore.png','textured')
   before=Image.open(out/'before.png').convert('RGB').crop((15,15,300,150));means={}
   for name in ['after-toggle','after-restore']:
    after=Image.open(out/(name+'.png')).convert('RGB').crop((15,15,300,150));means[name]=sum(ImageStat.Stat(ImageChops.difference(before,after)).mean)/3
    if means[name]>.5:raise AssertionError(f'HUD region changed after {name}: {means[name]}')
   post_message(hwnd,WM_CLOSE);code=child.wait(timeout=8)
   if code or 'panicked at' in stderr.read_text(errors='replace'):raise AssertionError('Unclean HUD consumer exit')
  finally:
   if child.poll() is None:child.kill();child.wait(timeout=5)
 result={'passed':True,'mean_pixel_differences':means,'exit_code':code};(out/'result.json').write_text(json.dumps(result,indent=2),encoding='utf-8');print(json.dumps(result))
if __name__=='__main__':main()
