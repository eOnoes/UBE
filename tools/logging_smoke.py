"""Verify real application logging defaults and opt-in diagnostics on Windows."""
import argparse,json,os,subprocess,time
from pathlib import Path
from native_env import native_env,DEFAULT_FILTER
from render_smoke import wait_for_window,WM_CLOSE
from input_smoke import post_message,WM_KEYDOWN,WM_KEYUP

def check(exe,out,kind):
    out.mkdir(parents=True,exist_ok=True);stdout=out/'stdout.log';stderr=out/'stderr.log'
    env=native_env({'UBE_FIXTURE_SETTINGS':'default'}) if kind=='diagnostic' else os.environ.copy()
    env['UBE_FIXTURE_SETTINGS']='default'
    if kind=='default':env.pop('RUST_LOG',None)
    elif kind=='invalid':env['RUST_LOG']='['
    with stdout.open('wb') as so,stderr.open('wb') as se:
        child=subprocess.Popen([str(exe),'settings'],cwd=exe.parent.parent.parent,env=env,stdout=so,stderr=se)
        try:
            hwnd=wait_for_window('UBE Settings Check - default',child,20);deadline=time.monotonic()+15
            while 'renderer initialized' not in stdout.read_text(encoding='utf-8'):
                if child.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic()>deadline:raise TimeoutError('No lifecycle startup log')
                time.sleep(.02)
            time.sleep(.3)
            for key,scan,hold in [(0x44,0x20,.2),(0x20,0x39,.05)]:
                post_message(hwnd,WM_KEYDOWN,key,1|(scan<<16));time.sleep(hold)
                post_message(hwnd,WM_KEYUP,key,1|(scan<<16)|0xC0000000)
            time.sleep(1.2)
            post_message(hwnd,WM_CLOSE)
            if child.wait(timeout=8):raise AssertionError('Unclean logging fixture exit')
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
    text=stdout.read_text(encoding='utf-8')+stderr.read_text(encoding='utf-8')
    lifecycle=['starting engine runtime','native window created','renderer initialized','engine runtime stopped']
    if not all(x in text for x in lifecycle):raise AssertionError('Missing lifecycle messages')
    messages=['character position','keyboard input received','frame statistics','character jumped']
    counts={m:text.count(m) for m in messages}
    if kind=='diagnostic':
        if not all(counts.values()):raise AssertionError(f'Diagnostics missing: {counts}')
    elif any(counts.values()):raise AssertionError(f'Default/invalid filter leaked diagnostics: {counts}')
    result={'kind':kind,'passed':True,'lifecycle_retained':True,'diagnostic_counts':counts,'rust_log':env.get('RUST_LOG','<unset>'),'clean_exit':True}
    (out/'result.json').write_text(json.dumps(result,indent=2),encoding='utf-8');return result

def main():
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();exe=a.executable.resolve();out=a.output_dir.resolve()
    rows=[check(exe,out/k,k) for k in ['default','invalid','diagnostic']]
    report={'passed':True,'cases':rows,'diagnostic_filter':DEFAULT_FILTER};(out/'results.json').write_text(json.dumps(report,indent=2),encoding='utf-8');print(json.dumps(report))
if __name__=='__main__':main()
