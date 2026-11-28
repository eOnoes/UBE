"""Actual separate-process public CLI movement capture/replay, no window or device."""
import hashlib
import json
from pathlib import Path
import subprocess
import argparse
from local_verification_lock import verification_lock


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(output):
    output.mkdir(parents=True,exist_ok=False)
    rows=[]
    def invoke(label,cmd,expected=0,report=None):
        r=subprocess.run(cmd,capture_output=True,text=True,encoding='utf-8',timeout=120)
        row=dict(label=label,command=cmd,exit_code=r.returncode,expected_exit=expected,stdout=r.stdout,stderr=r.stderr)
        if report is not None and report.exists():row['report']=json.loads(report.read_text())
        rows.append(row);(output/'results.json').write_text(json.dumps(rows,indent=2))
        assert r.returncode==expected,(label,row)
        return row.get('report')
    with verification_lock():
        for profile in ['debug','release']:
            folder=output/profile;folder.mkdir();exe=str(Path('target',profile,'engine-sandbox.exe').resolve());fixtures=folder/'scenarios'
            invoke(profile+'-fixture',[exe,'--playtest','fixture',str(fixtures)])
            for name in ['default','custom']:
                spec=fixtures/(name+'.json');trace=folder/(name+'.jsonl');record=folder/(name+'-record.json')
                a=invoke(profile+'-'+name+'-record',[exe,'--playtest','record',str(spec),str(trace),str(record)],report=record)
                assert a['passed'] and a['completed_ticks']==300 and len(a['assertions'])==4 and all(v['passed'] for v in a['assertions'])
                assert a['trace_sha256']==sha(trace) and not a['window_created'] and not a['physical_device_opened']
                for repeat in [1,2]:
                    report=folder/(name+'-replay'+str(repeat)+'.json');b=invoke(profile+'-'+name+'-replay'+str(repeat),[exe,'--playtest','replay',str(spec),str(trace),str(report)],report=report);assert b==a
                before=sha(trace);report=folder/(name+'-exists.json');b=invoke(profile+'-'+name+'-protected',[exe,'--playtest','record',str(spec),str(trace),str(report)],1,report);assert not b['passed'] and 'error' in b and sha(trace)==before
                bad=folder/(name+'-corrupt.jsonl');data=trace.read_bytes();bad.write_bytes(data[:-1]);report=folder/(name+'-corrupt.json');b=invoke(profile+'-'+name+'-truncated',[exe,'--playtest','replay',str(spec),str(bad),str(report)],1,report);assert not b['passed'] and 'error' in b
                print(profile+' '+name+' PASS exact replay across processes, collision/stance assertions and guards',flush=True)
            spec=fixtures/'default.json';failed=json.loads(spec.read_text());failed['assertions'].append(dict(type='position',tick=300,target=[15,15,15],radius=0));bad_spec=folder/'failed-scenario.json';bad_spec.write_text(json.dumps(failed));trace=folder/'failed.jsonl'
            for mode in ['record','replay']:
                report=folder/('failed-'+mode+'.json');value=invoke(profile+'-assertion-fail-'+mode,[exe,'--playtest',mode,str(bad_spec),str(trace),str(report)],1,report);assert not value['passed'] and any(not a['passed'] for a in value['assertions'])
            report=folder/'wrong-scenario.json';value=invoke(profile+'-identity-mismatch',[exe,'--playtest','replay',str(fixtures/'custom.json'),str(folder/'default.jsonl'),str(report)],1,report);assert not value['passed'] and 'identity mismatch' in value['error']
        report=output/'wrong-build.json';value=invoke('cross-build-rejected',[str(Path('target/release/engine-sandbox.exe').resolve()),'--playtest','replay',str(output/'debug/scenarios/default.json'),str(output/'debug/default.jsonl'),str(report)],1,report);assert not value['passed'] and 'identity mismatch' in value['error']
    (output/'acceptance.json').write_text(json.dumps(dict(passed=True,native_processes=len(rows),successful_scenarios=4,independent_replays=8,exact_player_and_report_match=True,protected_recording=True,failed_assertions_are_json=True,identity_and_truncation_rejected=True,window_created=False,physical_device_opened=False,full_game_replay_complete=False),indent=2))


if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('output',type=Path);args=p.parse_args();run(args.output.resolve())
