"""Public no-error-log assertions with quiet formatting and actual game/worker errors."""
import argparse, hashlib, json, os, subprocess
from pathlib import Path
from local_verification_lock import verification_lock

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def run(output, profiles):
    output.mkdir(parents=True, exist_ok=False)
    rows = []
    with verification_lock():
        for profile in profiles:
            folder = output / profile
            folder.mkdir()
            exe = (Path('target') / profile / 'engine-sandbox.exe').resolve()
            exe_hash = sha(exe)
            env = {k: v for k, v in os.environ.items() if not k.startswith('UBE_')}
            env['RUST_LOG'] = 'off'

            def invoke(name, args, expected=0, report=None, native=False):
                command = [str(exe), *([] if native else ['--headless']), *map(str, args)]
                r = subprocess.run(command, env=env, capture_output=True, text=True, timeout=180)
                (folder / (name + '.stdout')).write_text(r.stdout)
                (folder / (name + '.stderr')).write_text(r.stderr)
                value = json.loads(report.read_text()) if report and report.exists() else None
                rows.append(dict(profile=profile, name=name, command=command, exit_code=r.returncode, report=value))
                (output / 'results.json').write_text(json.dumps(rows, indent=2))
                assert r.returncode == expected, (name, r.returncode, r.stderr[-2000:])
                if value is not None:
                    assert not value['window_created'] and not value['physical_device_opened']
                assert not r.stdout.strip(), (name, 'RUST_LOG=off must silence presentation', r.stdout[-1000:])
                assert sha(exe) == exe_hash
                return value

            fixture = folder / 'fixture'
            invoke('fixture', ['fixture', fixture])
            env['UBE_ASSET_ROOT'] = str((fixture / 'assets').resolve())
            script = fixture / 'record-script.json'
            replay = fixture / 'replay-script.json'
            scene = fixture / 'scene.json'
            baseline = folder / 'baseline.jsonl'
            report = folder / 'baseline.json'
            value = invoke('baseline', ['record', script, baseline, report, scene, '--fixture-game', 'normal'], report=report)
            assert value['passed'] and value['log_assertion'] is None
            original = sha(baseline)

            png = folder / 'record.png'
            plan = folder / 'shots.json'
            plan.write_text(json.dumps([dict(tick=12, output=str(png), width=320, height=240)]))
            strict_trace = folder / 'strict.jsonl'
            report = folder / 'strict.json'
            value = invoke('strict-record', ['record', script, strict_trace, report, scene, '--fixture-game', 'normal', '--assert-no-errors', '--screenshots', plan], report=report)
            assert value['passed'] and value['log_assertion']['passed'] and value['log_assertion']['error_events'] == 0
            assert baseline.read_bytes() == strict_trace.read_bytes() and value['screenshots'][0]['passed']
            replay_png = folder / 'replay.png'
            plan.write_text(json.dumps([dict(tick=12, output=str(replay_png), width=320, height=240, reference=dict(path=str(png), tolerance=dict(max_channel_error=0, max_differing_pixels=0)))]))
            report = folder / 'strict-replay.json'
            value = invoke('strict-replay', ['replay', replay, baseline, report, scene, '--fixture-game', 'normal', '--assert-no-errors', '--screenshots', plan], report=report)
            assert value['passed'] and value['log_assertion']['passed'] and sha(png) == sha(replay_png)

            for mode in ['log-error', 'worker-error', 'log-flood', 'late-error']:
                report = folder / (mode + '.json')
                value = invoke(mode, ['replay', replay, baseline, report, scene, '--fixture-game', mode, '--assert-no-errors'], 1, report)
                log = value['log_assertion']
                assert not value['passed'] and value['first_divergence'] is None and 'no-error-log' in value['error']
                assert value['completed_ticks'] == (90 if mode == 'late-error' else 37)
                assert log['collector_healthy'] and not log['passed']
                assert log['error_events'] == (40 if mode == 'log-flood' else 1)
                assert len(log['events']) == min(log['error_events'], 32)
                assert log['dropped_events'] == max(log['error_events'] - 32, 0)
                for event in log['events']:
                    assert len(event['fields'].encode('utf-8')) <= 2048 and len(event['target'].encode('utf-8')) <= 256
                    assert event['formatting_complete']
                if mode == 'worker-error': assert log['events'][0]['target'] == 'ube_fixture_worker'
                if mode == 'log-flood': assert all(event['truncated'] for event in log['events'])

            report = folder / 'failed-record.json'
            partial = folder / 'failed-record.jsonl'
            value = invoke('error-record', ['record', script, partial, report, scene, '--fixture-game', 'log-error', '--assert-no-errors'], 1, report)
            assert value['completed_ticks'] == 37 and not value['passed']
            report = folder / 'partial-rejected.json'
            value = invoke('partial-rejected', ['replay', replay, partial, report, scene, '--fixture-game', 'normal', '--assert-no-errors'], 1, report)
            assert not value['passed'] and value['completed_ticks'] == 0
            for name, mode, strict in [('warning', 'log-warning', True), ('unchecked-error', 'log-error', False)]:
                report = folder / (name + '.json')
                value = invoke(name, ['replay', replay, baseline, report, scene, '--fixture-game', mode, *(['--assert-no-errors'] if strict else [])], report=report)
                assert value['passed'] and value['completed_ticks'] == 90
                assert value['log_assertion']['passed'] if strict else value['log_assertion'] is None

            protected = folder / 'strict.json'
            old_hash = sha(protected)
            invoke('protected-report', ['replay', replay, baseline, protected, scene, '--fixture-game', 'normal', '--assert-no-errors'], 1, protected)
            assert sha(protected) == old_hash
            report = folder / 'duplicate.json'
            never = folder / 'duplicate.jsonl'
            value = invoke('duplicate-option', ['record', script, never, report, scene, '--assert-no-errors', '--assert-no-errors'], 1, report)
            assert not value['passed'] and not never.exists()
            invoke('native-parser-guard', ['--record', '--assert-no-errors'], 1, native=True)
            assert sha(baseline) == original
            print(profile + ' PASS bounded public log assertions, real worker/flood/final-tick controls', flush=True)
    (output / 'acceptance.json').write_text(json.dumps(dict(passed=True, profiles=profiles, native_processes=len(rows), quiet_formatting=True, actual_worker_error=True, flood_errors=40, retained_events=32, message_bytes=2048, errors_stop_tick=37, final_tick_errors_fail=True, visual_state_matching_on_log_failures=True, trace_unchanged_with_assertions=True, window_created=False, physical_device_opened=False, full_g12_complete=False), indent=2))

if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('output', type=Path)
    p.add_argument('--profiles', nargs='+', choices=['debug', 'release'], default=['debug', 'release'])
    a = p.parse_args()
    run(a.output.resolve(), a.profiles)
