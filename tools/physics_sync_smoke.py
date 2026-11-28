"""Real input regression for collider edits, stance, queued jumps and scene reload."""
from __future__ import annotations
from native_env import native_env
import argparse,ctypes,json,re,subprocess,time
from ctypes import wintypes
from pathlib import Path
from input_smoke import post_message,WM_KEYDOWN,WM_KEYUP
from debug_smoke import press
from render_smoke import wait_for_window,capture_client,user32,SWP_NOZORDER,WM_CLOSE
user32.GetForegroundWindow.restype=wintypes.HWND
user32.GetWindowRect.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.RECT)]
user32.GetWindowRect.restype=wintypes.BOOL
user32.SetCursorPos.argtypes=[ctypes.c_int,ctypes.c_int]
user32.mouse_event.argtypes=[wintypes.DWORD,wintypes.DWORD,wintypes.DWORD,wintypes.DWORD,ctypes.c_size_t]
user32.mouse_event.restype=None
PATTERN=r'SYNC_SAMPLE y=([-0-9.]+) x=([-0-9.]+) stance=(\w+) grounded=(true|false)'

def main():
    parser=argparse.ArgumentParser();parser.add_argument('--executable',type=Path,required=True);parser.add_argument('--output-dir',type=Path,required=True);args=parser.parse_args()
    exe,out=args.executable.resolve(),args.output_dir.resolve();out.mkdir(parents=True,exist_ok=True)
    def samples():return re.findall(PATTERN,(out/'stderr.log').read_text(encoding='utf-8'))
    def wait_sample(predicate,after=0,timeout=3):
        deadline=time.monotonic()+timeout
        while time.monotonic()<deadline:
            if proc.poll() is not None:raise AssertionError('Physics sync process exited early')
            values=samples()[after:]
            for value in reversed(values):
                if predicate(value):return value
            time.sleep(.01)
        raise TimeoutError('No matching player state: '+str(samples()[-4:]))
    def tap(vk,scan):
        post_message(hwnd,WM_KEYDOWN,vk,1|(scan<<16));post_message(hwnd,WM_KEYUP,vk,1|(scan<<16)|0xC0000000)
    def inspector(visible):
        # Synthetic keys need an owned foreground window; reload/capture can change focus.
        user32.BringWindowToTop(hwnd);user32.SetForegroundWindow(hwnd)
        if user32.GetForegroundWindow()!=hwnd:
            # Windows may deny programmatic foreground requests. A normal title-bar
            # click on this Popen-owned fixture grants focus without touching gameplay.
            rect=wintypes.RECT()
            if not user32.GetWindowRect(hwnd,ctypes.byref(rect)):raise ctypes.WinError(ctypes.get_last_error())
            if not user32.SetCursorPos(rect.left+60,rect.top+12):raise ctypes.WinError(ctypes.get_last_error())
            user32.mouse_event(0x0002,0,0,0,0);user32.mouse_event(0x0004,0,0,0,0)
        deadline=time.monotonic()+3
        while user32.GetForegroundWindow()!=hwnd:
            if time.monotonic()>deadline:raise TimeoutError('Owned physics fixture did not receive foreground focus')
            time.sleep(.01)
        text=(out/'stdout.log').read_text(encoding='utf-8');after=len(text)
        press(hwnd,0x72)
        expected='debug inspector visibility changed visible='+str(visible).lower()
        deadline=time.monotonic()+3
        while expected not in (out/'stdout.log').read_text(encoding='utf-8')[after:]:
            if proc.poll() is not None:raise AssertionError('Physics fixture exited during inspector transition')
            if time.monotonic()>deadline:raise TimeoutError('Inspector transition was not acknowledged: '+expected)
            time.sleep(.01)
    def toggle_collider():
        count=(out/'stderr.log').read_text(encoding='utf-8').count('SYNC_ACTION')
        tap(0x45,0x12);deadline=time.monotonic()+3
        while time.monotonic()<deadline:
            if (out/'stderr.log').read_text(encoding='utf-8').count('SYNC_ACTION')>count:return
            time.sleep(.01)
        raise TimeoutError('Collider action was not acknowledged')
    with (out/'stdout.log').open('wb') as stdout,(out/'stderr.log').open('wb') as stderr:
        proc=subprocess.Popen([str(exe),'physics-sync'],cwd=exe.parent.parent.parent,stdout=stdout,stderr=stderr, env=native_env())
        try:
            hwnd=wait_for_window('UBE Mutation Check - physics-sync',proc,20)
            user32.SetWindowPos(hwnd,0,160,100,960,640,SWP_NOZORDER)
            wait_sample(lambda row:row[2]=='Standing' and row[3]=='true')
            capture_client(hwnd,out/'standing.png','textured')
            for vk,scan,stance in [(0x11,0x1D,'Crouching'),(0x5A,0x2C,'Prone')]:
                count=len(samples());tap(vk,scan);before=wait_sample(lambda row:row[2]==stance and row[3]=='true',count)
                for _ in range(2):
                    count=len(samples());toggle_collider();after=wait_sample(lambda row:row[2]==stance and row[3]=='true',count)
                    if abs(float(after[0])-float(before[0]))>.04:raise AssertionError('Collider edit shifted actor feet')
                inspector(True);press(hwnd,0x74)
                old=(out/'stderr.log').read_text(encoding='utf-8').count('SYNC_RELOADED');press(hwnd,0x78)
                deadline=time.monotonic()+3
                while (out/'stderr.log').read_text(encoding='utf-8').count('SYNC_RELOADED')<=old:
                    if time.monotonic()>deadline:raise TimeoutError('Reload not acknowledged')
                    time.sleep(.01)
                inspector(False)
                after=wait_sample(lambda row:row[2]==stance and row[3]=='true',len(samples()))
                if abs(float(after[0])-float(before[0]))>.04:raise AssertionError('Reload shifted crouched/prone feet')
                capture_client(hwnd,out/(stance.lower()+'.png'),'textured')
            count=len(samples());tap(0x5A,0x2C);base=wait_sample(lambda row:row[2]=='Standing' and row[3]=='true',count)
            # A jump and collider edit queued before a step must not lose the jump.
            count=len(samples());tap(0x20,0x39);toggle_collider()
            rising=wait_sample(lambda row:float(row[0])>float(base[0])+.2,count)
            count=len(samples());toggle_collider();higher=wait_sample(lambda row:float(row[0])>float(rising[0])+.12,count)
            # Find the descending half of the same trajectory, mutate again.
            deadline=time.monotonic()+3;start_count=len(samples());falling=None
            while time.monotonic()<deadline and falling is None:
                values=samples()[start_count:]
                for a,b in zip(values,values[1:]):
                    if float(b[0])<float(a[0])-.02 and float(b[0])>float(base[0])+.5:falling=b;break
                time.sleep(.01)
            if falling is None:raise AssertionError('No descending airborne trajectory observed')
            count=len(samples());toggle_collider();wait_sample(lambda row:float(row[0])<float(falling[0])-.12,count)
            wait_sample(lambda row:row[3]=='true',len(samples()))
            floor=wait_sample(lambda row:row[3]=='true',len(samples()))
            count=len(samples());post_message(hwnd,0x0201,1);post_message(hwnd,0x0202,0)
            raised=wait_sample(lambda row:float(row[0])>float(floor[0])+.18 and row[3]=='true',count)
            if float(raised[0])-float(floor[0])>.3:raise AssertionError('Unbounded pedestal correction')
            capture_client(hwnd,out/'pedestal-correction.png','textured')
            count=len(samples());post_message(hwnd,0x0201,1);post_message(hwnd,0x0202,0)
            wait_sample(lambda row:abs(float(row[0])-float(floor[0]))<.04 and row[3]=='true',count)
            post_message(hwnd,WM_CLOSE)
            if proc.wait(timeout=8)!=0:raise AssertionError('Unclean physics sync exit')
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
    text=(out/'stderr.log').read_text(encoding='utf-8')
    if 'SYNC_FAILED' in text or 'panicked at' in text:raise AssertionError(text[-1200:])
    report={'passed':True,'crouch_edit_preserved':True,'prone_edit_preserved':True,'reload_stance_preserved':True,'queued_jump_preserved':True,'ascent_preserved':True,'fall_preserved':True,'overlap_camera_correction':True,'pedestal_removal_landed':True,'clean_exit':True}
    (out/'results.json').write_text(json.dumps(report,indent=2),encoding='utf-8');print(json.dumps(report,indent=2))
if __name__=='__main__':main()
