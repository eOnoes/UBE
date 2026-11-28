"""Run local Rust gates with durable, machine-readable evidence."""
import argparse,json,subprocess,time,os
from pathlib import Path
from local_verification_lock import verification_lock
with verification_lock():
 p=argparse.ArgumentParser();p.add_argument('label');p.add_argument('--features');a=p.parse_args()
 out=Path('artifacts/phase-1')/a.label;out.mkdir(parents=True,exist_ok=True)
 commands=[['cargo','fmt','--all','--','--check'],['cargo','check','--workspace','--all-targets','--locked','--offline'],['cargo','clippy','--workspace','--all-targets','--locked','--offline','--','-D','warnings'],['cargo','test','--workspace','--locked','--offline'],['cargo','build','--workspace','--locked','--offline'],['cargo','build','--workspace','--release','--locked','--offline']]
 rows=[]
 env=os.environ.copy();env.setdefault('CARGO_INCREMENTAL','0')
 if a.features:
  for cmd in commands[1:]:
   pos=cmd.index('--') if '--' in cmd else len(cmd)
   cmd[pos:pos]=['--features',a.features]
 for n,cmd in enumerate(commands):
  t=time.monotonic();print('START '+' '.join(cmd),flush=True)
  with (out/f'{n+1}.log').open('w',encoding='utf-8') as log:r=subprocess.run(cmd,stdout=log,stderr=subprocess.STDOUT,env=env)
  row={'command':cmd,'exit_code':r.returncode,'elapsed_s':round(time.monotonic()-t,2),'log':f'{n+1}.log','cargo_incremental':env['CARGO_INCREMENTAL']};rows.append(row);(out/'results.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(json.dumps(row),flush=True)
  if r.returncode:raise SystemExit(r.returncode)
