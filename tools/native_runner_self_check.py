"""Exercise fail-fast, skipped status and exact owned-process-tree timeout cleanup; no UI."""
import argparse,ctypes,json,os,subprocess,sys,time
from pathlib import Path
from unittest.mock import patch
from run_native import execute_plan,make_plan
from local_verification_lock import verification_lock

def alive(pid):
    if os.name!='nt':
        try:os.kill(pid,0);return True
        except ProcessLookupError:return False
    from ctypes import wintypes
    kernel=ctypes.WinDLL('kernel32',use_last_error=True)
    kernel.OpenProcess.argtypes=[wintypes.DWORD,wintypes.BOOL,wintypes.DWORD];kernel.OpenProcess.restype=wintypes.HANDLE
    kernel.WaitForSingleObject.argtypes=[wintypes.HANDLE,wintypes.DWORD];kernel.WaitForSingleObject.restype=wintypes.DWORD
    kernel.CloseHandle.argtypes=[wintypes.HANDLE]
    h=kernel.OpenProcess(0x100000,False,pid)
    if not h:return False
    try:return kernel.WaitForSingleObject(h,0)==258
    finally:kernel.CloseHandle(h)

def launcher_self_checks(out):
    import desktop_acceptance as desktop
    case=out/'launcher-flow';case.mkdir()
    runtime=case/'runtime';runtime.mkdir()
    owner=runtime/'owner.scene.json';original=b'{"owner":"preserve these exact bytes"}\n';owner.write_bytes(original)
    sentinel=case/'must-not-run'
    code="from pathlib import Path;p=Path("+repr(str(runtime))+ ");(p/'owner.scene.json').write_text('test changed scene');(p/'new.scene.json').write_text('new test scene')"
    plan=[]
    for index,source in enumerate([code,"raise SystemExit(7)","from pathlib import Path;Path("+repr(str(sentinel))+").touch()"]):
        plan.append(dict(profile='self-check',check=str(index),command=[sys.executable,'-c',source],folder=str(case/str(index)),skip_reason=None))
    manifest=dict(sources={'source':'stable'},binaries={'binary':'stable'},plan=plan)
    desktop.write_json(case/'manifest.json',manifest)
    desktop.write_json(case/'state.json',dict(status='PREPARED'))
    def hidden_queue(*args,**kwargs):return execute_plan(*args,**kwargs,hidden=True)
    with patch.object(desktop,'prepared',return_value=case),patch.object(desktop,'RUNTIME',runtime), \
         patch.object(desktop,'sources',return_value=manifest['sources']),patch.object(desktop,'binaries',return_value=manifest['binaries']), \
         patch.object(desktop,'baseline_matches',return_value='self-check'),patch.object(desktop,'plan_for',return_value=plan), \
         patch.object(desktop,'execute_plan',side_effect=hidden_queue),patch('builtins.input',return_value=''):
        assert desktop.run_prepared()==1
    assert owner.read_bytes()==original and not (runtime/'new.scene.json').exists() and not sentinel.exists()
    assert (case/'runtime-after/owner.scene.json').read_text()=='test changed scene'
    assert (case/'runtime-after/new.scene.json').read_text()=='new test scene'
    state=json.loads((case/'state.json').read_text());assert state['status']=='FAILED' and state['not_run']==1 and state['passed']==1 and state['cleanup_confirmed']
    # Actual startup source guard must reject changed inputs before touching runtime scenes or launching anything.
    desktop.write_json(case/'state.json',dict(status='PREPARED'))
    with patch.object(desktop,'prepared',return_value=case),patch.object(desktop,'sources',return_value={'source':'changed'}), \
         patch.object(desktop,'backup_runtime') as backup,patch.object(desktop,'execute_plan') as execute,patch('builtins.input',return_value=''):
        try:desktop.run_prepared()
        except AssertionError:pass
        else:raise AssertionError('Changed helper/source input was admitted')
        backup.assert_not_called();execute.assert_not_called()
    return dict(failed_queue_stops=True,owner_scene_restored_byte_exact=True,new_test_scenes_preserved=True,
                changed_source_rejected_before_backup_and_launch=True)

def run(out):
    out.mkdir(parents=True,exist_ok=False);plan=[]
    for index,code in enumerate(["print('success')","raise SystemExit(7)","from pathlib import Path;Path('"+str((out/'must-not-run').resolve()).replace('\\','/')+"').write_text('bad')"]):
        plan.append(dict(profile='self-check',check=str(index),command=[sys.executable,'-c',code],folder=str(out/str(index)),skip_reason=None))
    with verification_lock():
        rows=execute_plan(plan,out/'fail-fast',True,5,hidden=True)
        assert [r['exit_code'] for r in rows]==[0,7,'NOT RUN'] and not (out/'must-not-run').exists()
        pid_file=(out/'pids.json').resolve();child_file=(out/'child.json').resolve()
        child_code="import os,time;from pathlib import Path;Path("+repr(str(child_file))+ ").write_text(str(os.getpid()));time.sleep(30)"
        parent_code="import os,json,subprocess,sys,time;from pathlib import Path;p=subprocess.Popen([sys.executable,'-c',"+repr(child_code)+"],creationflags="+str(subprocess.CREATE_NO_WINDOW if os.name=='nt' else 0)+");Path("+repr(str(pid_file))+").write_text(json.dumps([os.getpid(),p.pid]));time.sleep(30)"
        item=dict(profile='self-check',check='owned-timeout',command=[sys.executable,'-c',parent_code],folder=str(out/'timeout-log'),skip_reason=None)
        rows=execute_plan([item],out/'timeout',True,2,hidden=True);assert rows[0]['exit_code']=='timeout'
        pids=json.loads(pid_file.read_text());assert child_file.exists() and all(not alive(pid) for pid in pids),pids
    default=make_plan(out/'default');assert len(default)==64 and not any(r['skip_reason'] for r in default)
    launcher=launcher_self_checks(out)
    result=dict(passed=True,fail_fast_preserves_not_run=True,owned_timeout_pids=pids,owned_timeout_tree_exited=True,native_plan_cases=len(default),launcher=launcher,native_windows_opened=False)
    (out/'acceptance.json').write_text(json.dumps(result,indent=2));print(json.dumps(result))

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('output',type=Path);a=p.parse_args();run(a.output.resolve())
