"""Verify action edges and inspector/cursor routing through the native public consumer."""
from native_env import native_env
import argparse,json,subprocess,time
from pathlib import Path
from mutation_smoke import press
from input_smoke import post_message,WM_KEYDOWN,WM_KEYUP,WM_RBUTTONDOWN,WM_RBUTTONUP
from render_smoke import wait_for_window,capture_client,WM_CLOSE

def main():
 p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,default=Path('target/release/engine-mutation-check.exe'));p.add_argument('--output-dir',type=Path,default=Path('artifacts/action-smoke'));a=p.parse_args();exe=a.executable.resolve();out=a.output_dir.resolve();out.mkdir(parents=True,exist_ok=True);signal=out/'start.signal';signal.unlink(missing_ok=True);stdout=out/'stdout.log';stderr=out/'stderr.log'
 with stdout.open('wb') as so,stderr.open('wb') as se:
  child=subprocess.Popen([str(exe),'input-routing','--start-signal',str(signal)],cwd=exe.parent.parent.parent,stdout=so,stderr=se, env=native_env())
  try:
   hwnd=wait_for_window('UBE Mutation Check - input-routing',child,20);time.sleep(.3);capture_client(hwnd,out/'initial.png','textured');signal.touch()
   post_message(hwnd,WM_KEYDOWN,0x45,1|(0x12<<16));time.sleep(.05)
   for _ in range(3):post_message(hwnd,WM_KEYDOWN,0x45,1|(0x12<<16)|0x40000000)
   post_message(hwnd,WM_KEYUP,0x45,1|(0x12<<16)|0xC0000000);time.sleep(.2)
   post_message(hwnd,0x0201,1,(100<<16)|100);post_message(hwnd,0x0202,0,(100<<16)|100);time.sleep(.2)
   text=stderr.read_text(errors='replace');assert text.count('MUTATION_ACTION Interact')==1,text;assert text.count('MUTATION_ACTION PrimaryUse')==1,text
   assert 'cursor capture changed captured=true' not in stdout.read_text(errors='replace'),'Left click captured the cursor'
   press(hwnd,0x72,0x3D);press(hwnd,0x45,0x12);post_message(hwnd,0x0201,1,(100<<16)|100);post_message(hwnd,0x0202,0,(100<<16)|100);time.sleep(.2)
   text=stderr.read_text(errors='replace');assert text.count('MUTATION_ACTION Interact')==1,text;assert text.count('MUTATION_ACTION PrimaryUse')==1,text
   press(hwnd,0x72,0x3D);post_message(hwnd,WM_RBUTTONDOWN);time.sleep(.15);post_message(hwnd,WM_RBUTTONUP);time.sleep(.15)
   log=stdout.read_text(errors='replace');assert 'cursor capture changed captured=true' in log and log.rfind('captured=false')>log.rfind('captured=true'),log[-1500:]
   def wait_marker(marker,count=1):
    deadline=time.monotonic()+3
    while time.monotonic()<deadline:
     if child.poll() is not None:raise AssertionError('Input consumer exited early')
     if stderr.read_text(encoding='utf-8',errors='replace').count(marker)>=count:return
     time.sleep(.01)
    raise TimeoutError('Missing input marker: '+marker)
   press(hwnd,0x09,0x0F);wait_marker('MUTATION_MENU open-requested')
   press(hwnd,0x45,0x12);post_message(hwnd,0x020A,120<<16,0);time.sleep(.15)
   assert stderr.read_text(encoding='utf-8').count('MUTATION_ACTION Interact')==1,'Menu leaked gameplay binding'
   assert 'MUTATION_ACTION Zoom' not in stderr.read_text(encoding='utf-8'),'Menu leaked wheel binding'
   press(hwnd,0x0D,0x1C);wait_marker('MUTATION_ACTION MenuConfirm')
   press(hwnd,0x1B,0x01);wait_marker('MUTATION_MENU close-requested')
   press(hwnd,0x52,0x13);wait_marker('MUTATION_REBIND requested')
   press(hwnd,0x45,0x12);time.sleep(.1)
   assert stderr.read_text(encoding='utf-8').count('MUTATION_ACTION Interact')==1,'Old binding survived rebind'
   # A complete key tap can fit between two fixed steps; it must still fire once.
   post_message(hwnd,WM_KEYDOWN,0x46,1|(0x21<<16));post_message(hwnd,WM_KEYUP,0x46,1|(0x21<<16)|0xC0000000)
   wait_marker('MUTATION_ACTION Interact',2)
   post_message(hwnd,0x020A,120<<16,0);wait_marker('MUTATION_ACTION Zoom')
   press(hwnd,0x72,0x3D);press(hwnd,0x46,0x21);time.sleep(.1)
   assert stderr.read_text(encoding='utf-8').count('MUTATION_ACTION Interact')==2,'Inspector leaked rebound action'
   press(hwnd,0x72,0x3D)
   post_message(hwnd,WM_CLOSE);code=child.wait(timeout=8);assert code==0 and 'panicked at' not in stderr.read_text(errors='replace')
  finally:
   if child.poll() is None:child.kill();child.wait(timeout=5)
 row={'passed':True,'single_press_and_repeat':True,'inspector_blocks_actions':True,'left_click_does_not_capture':True,'right_release_releases_capture':True,'menu_context_consumes':True,'runtime_rebind':True,'short_tap_latched':True,'wheel_binding':True};(out/'result.json').write_text(json.dumps(row,indent=2),encoding='utf-8');print(json.dumps(row))
if __name__=='__main__':main()
