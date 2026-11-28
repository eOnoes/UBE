"""Actual output-path nonzero PCM consumption, plus silent cached missing/invalid clips.
This is not acoustic/physical-speaker or post-driver loopback measurement.
"""
import argparse,json,re,subprocess,time
from pathlib import Path
from native_env import native_env
from render_smoke import wait_for_window,WM_CLOSE
from input_smoke import post_message
def run(exe,out,mode):
    out.mkdir(parents=True,exist_ok=True);signal=out/'play.signal';signal.unlink(missing_ok=True);repo=exe.parent.parent.parent
    if mode=='invalid':
        path=repo/'assets/test/generated/invalid-sound.wav';path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(b'invalid wave file')
    stdout=out/'stdout.log';stderr=out/'stderr.log';env=native_env({'UBE_SOUND_MODE':mode,'UBE_SOUND_SIGNALS':str(out)})
    with stdout.open('wb') as so,stderr.open('wb') as se:
        child=subprocess.Popen([str(exe),'sound-assets'],cwd=repo,env=env,stdout=so,stderr=se)
        def wait(marker):
            deadline=time.monotonic()+20
            while marker not in stderr.read_text(encoding='utf-8'):
                if child.poll() is not None:raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic()>deadline:raise TimeoutError(marker+' '+stderr.read_text(encoding='utf-8')[-1200:])
                time.sleep(.01)
        try:
            hwnd=wait_for_window('UBE Sound Assets - '+mode,child,20);wait('SOUND_ASSET');signal.touch();wait('SOUND_RENDERED' if mode=='good' else 'SOUND_SILENT')
            text=stderr.read_text(encoding='utf-8');log=stdout.read_text(encoding='utf-8');assert 'audio initialized' in log and 'panicked at' not in text
            if mode=='good':
                groups=re.search(r'SOUND_RENDERED queued=(\d+) completed=(\d+) samples=(\d+) background=(\d+) signal=(\d+) background_signal=(\d+) leases=(\d+)',text);assert groups,text
                queued,complete,samples,background,nonzero,background_signal,leases=map(int,groups.groups());assert queued==1 and complete==1 and min(samples,background,nonzero,background_signal)>0 and leases==0
                assert 'sound decoded on worker' in log and 'ube-asset-' in log
            else:
                assert 'ready=0 failed=1' in text and 'skipped=5 queued=0 samples=0 leases=0' in text
                failures=[x for x in log.splitlines() if 'asset request failed' in x];assert len(failures)==1,failures
                assert 'game sound playback requested' not in log
            post_message(hwnd,WM_CLOSE);assert child.wait(timeout=8)==0
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
    row={'mode':mode,'passed':True,'actual_background_signal_consumption':mode=='good','failed_clip_stays_silent':mode!='good','clean_exit':True,'markers':text.splitlines(),'physical_speaker_audibility':'NOT MEASURED'};(out/'results.json').write_text(json.dumps(row,indent=2),encoding='utf-8');return row
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('--executable',type=Path,required=True);p.add_argument('--output-dir',type=Path,required=True);a=p.parse_args();exe=a.executable.resolve();out=a.output_dir.resolve();out.mkdir(parents=True,exist_ok=True)
    rows=[run(exe,out/mode,mode) for mode in ['good','missing','invalid']];(out/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(json.dumps(rows,indent=2))
