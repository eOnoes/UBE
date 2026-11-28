"""Walk the real street course; disabling autostep must block the same route."""
from __future__ import annotations
from native_env import native_env
import argparse,json,re,subprocess,time
from pathlib import Path
from debug_smoke import press
from input_smoke import WM_KEYDOWN,WM_KEYUP,post_message
from render_smoke import user32,wait_for_window,capture_client,SWP_NOZORDER,WM_CLOSE

def run(exe,out,no_step):
    out.mkdir(parents=True,exist_ok=True)
    with (out/'stdout.log').open('wb') as stdout,(out/'stderr.log').open('wb') as stderr:
        proc=subprocess.Popen([str(exe)]+(['--no-step'] if no_step else []),cwd=exe.parent.parent.parent,stdout=stdout,stderr=stderr, env=native_env())
        try:
            hwnd=wait_for_window('UBE Street Blockout'+(' - no-step' if no_step else ''),proc,20)
            if not user32.SetWindowPos(hwnd,0,160,100,960,640,SWP_NOZORDER):raise OSError('Could not resize street window')
            time.sleep(.5)
            def command(key,expected):
                log=out/'stdout.log';count=log.read_text(encoding='utf-8').count(expected)
                press(hwnd,key)
                deadline=time.monotonic()+5
                while time.monotonic()<deadline:
                    if proc.poll() is not None:raise AssertionError('Street exited while awaiting command')
                    if log.read_text(encoding='utf-8').count(expected)>count:return
                    time.sleep(.01)
                raise TimeoutError('Unacknowledged street inspector command: '+expected)
            command(0x72,'debug inspector visibility changed')
            command(0x27,'debug entity edited')
            command(0x25,'debug entity edited')
            command(0x74,'debug scene saved')
            command(0x78,'debug scene loaded')
            command(0x72,'debug inspector visibility changed')
            capture_client(hwnd,out/'before.png','geometry')
            post_message(hwnd,WM_KEYDOWN,0x57,1|(0x11<<16))
            start=time.monotonic();last=[]
            while time.monotonic()-start<10:
                text=(out/'stderr.log').read_text(encoding='utf-8')
                if proc.poll() is not None or 'panicked at' in text:raise AssertionError('Street process failed: '+text[-1000:])
                last=re.findall(r'STREET_SAMPLE z=([-0-9.]+) y=([-0-9.]+) grounded=(true|false) descent_air=(\d+)',text)
                if not no_step and last and float(last[-1][0]) < -3.8:break
                if no_step and time.monotonic()-start>4.5:break
                time.sleep(.02)
            post_message(hwnd,WM_KEYUP,0x57,1|(0x11<<16)|0xC0000000)
            capture_client(hwnd,out/'after.png','geometry')
            post_message(hwnd,WM_CLOSE)
            if proc.wait(timeout=8)!=0:raise AssertionError('Street exit was not clean')
        finally:
            if proc.poll() is None:proc.kill();proc.wait(timeout=5)
    text=(out/'stderr.log').read_text(encoding='utf-8')
    if 'STREET legacy-physics-flag' not in text:raise AssertionError('Legacy physics flag was not exercised')
    if not last:raise AssertionError('No public player snapshots recorded')
    z,y,grounded,air=last[-1]
    if no_step:
        if float(z)<3.0 or 'STREET curb-passed' in text:raise AssertionError('Disabled autostep did not block the curb')
    elif float(z)>=-3.8 or 'STREET curb-passed' not in text or 'STREET stairs-passed' not in text or int(air)!=0:
        raise AssertionError(f'Course incomplete or descent airborne: {last[-1]}')
    deltas=[float(a[0])-float(b[0]) for a,b in zip(last,last[1:])]
    # Custom 2.5 m/s over 15 x 1/60 s should produce 0.625 m on level ground.
    speed_seen=any(abs(delta-.625)<.01 for delta in deltas)
    if not speed_seen:raise AssertionError('Configured 2.5 m/s speed was not observed in real movement')
    report={'no_step':no_step,'passed':True,'final_z':float(z),'final_capsule_y':float(y),'grounded':grounded,'descent_airborne_steps':int(air),'custom_walk_speed_observed':speed_seen,'config_preserved_after_edits_reload_and_legacy_flag':True,'clean_exit':True}
    (out/'results.json').write_text(json.dumps(report,indent=2),encoding='utf-8');return report

def main():
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args()
    exe=a.executable.resolve();out=a.output_dir.resolve();out.mkdir(parents=True,exist_ok=True)
    rows=[run(exe,out/'enabled',False),run(exe,out/'disabled',True)]
    (out/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(json.dumps(rows,indent=2))
if __name__=='__main__':main()
