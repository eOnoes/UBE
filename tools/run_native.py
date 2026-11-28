"""Sequential native verification. Explicitly skipped checks remain an incomplete gate."""
import argparse,json,subprocess,time,sys
import os
from pathlib import Path
from local_verification_lock import verification_lock

CHECKS=['render_smoke','input_smoke','camera_smoke','movement_smoke','collision_smoke','audio_smoke','debug_smoke','gallery_smoke','scene_smoke','startup_failure_smoke','hud_toggle_smoke','hud_scaling_smoke','settings_smoke','asset_root_smoke','asset_identity_smoke','runtime_assets_smoke','sound_assets_smoke','registry_limits_smoke','model_graph_smoke','frame_draw_limits_smoke','model_pose_smoke','material_smoke','resource_smoke','scene_material_smoke','asset_stream_smoke','logging_smoke','action_smoke','physics_sync_smoke']
MUTATION_BINARY_CHECKS={'hud_toggle_smoke','hud_scaling_smoke','settings_smoke','asset_root_smoke','asset_identity_smoke','runtime_assets_smoke','sound_assets_smoke','registry_limits_smoke','model_pose_smoke','scene_material_smoke','logging_smoke','action_smoke','physics_sync_smoke'}

class OwnedProcessCleanupError(RuntimeError):
    """The runner cannot confirm that its exact owned process tree exited."""
def make_plan(out, mutations=('spawn','swap-model','missing-model','churn'), skip_checks=(), skip_reason=None):
    plan=[]
    for profile in ['release','debug']:
        for name in CHECKS+['mutation:'+m for m in mutations]:
            mutation=name.startswith('mutation:');script='mutation_smoke' if mutation else name
            binary='engine-asset-stream' if name in {'asset_stream_smoke','model_graph_smoke','frame_draw_limits_smoke','material_smoke','resource_smoke'} else 'engine-gallery' if name=='gallery_smoke' else 'engine-mutation-check' if mutation or name in MUTATION_BINARY_CHECKS else 'engine-sandbox'
            folder=Path(out)/profile/name.replace(':','-')
            command=[sys.executable,'-X','utf8','tools/'+script+'.py','--executable',f'target/{profile}/{binary}.exe','--output-dir',str(folder)]
            if mutation:command+=['--mode',name.split(':',1)[1]]
            plan.append(dict(profile=profile,check=name,command=command,folder=str(folder),skip_reason=skip_reason if name in skip_checks else None))
    return plan

def terminate_owned_tree(process):
    if process.poll() is not None:return
    if os.name=='nt':
        # Exact PID comes from this Popen; never select by process name/window title.
        try:
            result=subprocess.run(['taskkill','/PID',str(process.pid),'/T','/F'],capture_output=True,text=True,timeout=8,creationflags=subprocess.CREATE_NO_WINDOW)
        except (OSError,subprocess.TimeoutExpired) as error:
            raise OwnedProcessCleanupError(f'Could not close owned test process tree {process.pid}') from error
        if result.returncode and process.poll() is None:
            raise OwnedProcessCleanupError(f'Could not close owned test process tree {process.pid}: {result.stdout} {result.stderr}')
    else:process.kill()
    try:process.wait(timeout=10)
    except subprocess.TimeoutExpired as error:
        raise OwnedProcessCleanupError(f'Owned test process {process.pid} did not exit after cleanup') from error

def execute_plan(plan, out, stop_on_failure=False, timeout=100, progress=None, hidden=False, verbose=True):
    out=Path(out);out.mkdir(parents=True,exist_ok=True);rows=[];halt=None
    for item in plan:
        row={k:item[k] for k in ['profile','check','command']};reason=halt or item.get('skip_reason')
        if reason:
            row.update(exit_code='NOT RUN',reason=reason,elapsed_s=0)
        else:
            folder=Path(item['folder']);folder.mkdir(parents=True,exist_ok=True)
            if progress:progress('starting',row)
            start=time.monotonic()
            if verbose:print('START',item['profile'],item['check'],flush=True)
            flags=subprocess.CREATE_NO_WINDOW if hidden and os.name=='nt' else 0
            with (folder/'check.log').open('w',encoding='utf-8') as log:
                try:
                    process=subprocess.Popen(item['command'],stdout=log,stderr=subprocess.STDOUT,creationflags=flags)
                except OSError as error:
                    log.write(str(error));code='launch failed'
                else:
                    try:
                        code=process.wait(timeout=timeout)
                    except subprocess.TimeoutExpired:
                        terminate_owned_tree(process);code='timeout'
                    except BaseException:
                        terminate_owned_tree(process);raise
            row.update(exit_code=code,elapsed_s=round(time.monotonic()-start,2))
            if code!=0 and stop_on_failure:halt='Stopped after '+item['profile']+' '+item['check']+' failed; inspect its check.log'
        rows.append(row);(out/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8')
        if verbose:print(json.dumps(row),flush=True)
        if progress:progress('finished',row)
    return rows

def main():
    if not __debug__:raise RuntimeError('Verification requires Python assertions; disable optimization before running')
    p=argparse.ArgumentParser();p.add_argument('label');p.add_argument('--mutations',nargs='*',choices=['spawn','swap-model','missing-model','churn'],default=['spawn','swap-model','missing-model','churn']);p.add_argument('--skip-checks',nargs='*',choices=CHECKS,default=[]);p.add_argument('--skip-reason');p.add_argument('--stop-on-failure',action='store_true');p.add_argument('--dry-run',action='store_true');a=p.parse_args()
    if a.skip_checks and not a.skip_reason:p.error('--skip-checks requires an explicit --skip-reason; skipped checks do not pass')
    if not a.label or any(c not in 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_' for c in a.label):p.error('label must contain only letters, digits, hyphen or underscore')
    out=Path('artifacts/phase-1')/a.label;plan=make_plan(out,a.mutations,a.skip_checks,a.skip_reason)
    if a.dry_run:print(json.dumps(plan,indent=2));return
    with verification_lock():
        rows=execute_plan(plan,out,a.stop_on_failure)
    # Known unavailable environments never become a green gate; default runs execute every check.
    raise SystemExit(0 if all(row['exit_code']==0 for row in rows) else 1)

if __name__=='__main__':main()
