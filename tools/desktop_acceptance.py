"""Prepare without UI; run the frozen native queue only from the owner's console.

No build, elevation, desktop/security changes, downloads or GitHub operations.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time
import traceback

from local_verification_lock import verification_lock
from run_native import OwnedProcessCleanupError, execute_plan, make_plan
from native_test_monitor import current_identity

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / 'artifacts/phase-3'
POINTER = BASE / 'desktop-prepared.json'
RUNTIME = ROOT / 'artifacts/runtime'
BINARIES = ['engine-sandbox', 'engine-gallery', 'engine-mutation-check', 'engine-asset-stream',
            'engine-modular-kit', 'engine-street-blockout', 'ube-asset']


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    temp = path.with_name(path.name + '.tmp')
    temp.write_text(json.dumps(value, indent=2), encoding='utf-8')
    deadline=time.monotonic()+1
    while True:
        try:
            temp.replace(path)
            return
        except OSError as error:
            if os.name!='nt' or getattr(error,'winerror',None) not in [5,32,33] or time.monotonic()>=deadline:
                raise
            time.sleep(.01)  # Bounded retry for Windows sharing/delete-pending publication races.


def sha(path):
    with path.open('rb') as handle:
        return hashlib.file_digest(handle, 'sha256').hexdigest()


def product(path):
    return path.startswith('assets/') or path.endswith(('.rs', '.wgsl', '.toml', '.lock'))


def sources():
    files = [ROOT / 'Cargo.toml', ROOT / 'Cargo.lock', ROOT / 'rust-toolchain.toml', ROOT / 'Run-Desktop-Acceptance.cmd']
    for directory in ['crates', 'examples', 'assets']:
        files.extend(p for p in (ROOT / directory).rglob('*') if p.is_file()
                     and not p.relative_to(ROOT).as_posix().startswith('assets/test/generated/')
                     and (directory == 'assets' or p.suffix in {'.rs', '.wgsl', '.toml', '.lock'}))
    files.extend((ROOT / 'tools').glob('*.py'))
    result = {}
    for path in sorted(set(files)):
        if path.is_symlink() or not path.resolve().is_relative_to(ROOT):
            raise RuntimeError('Frozen input must be a regular workspace file: ' + str(path))
        result[path.relative_to(ROOT).as_posix()] = sha(path)
    return result


def binaries():
    return {f'target/{profile}/{name}.exe': sha(ROOT / f'target/{profile}/{name}.exe')
            for profile in ['release', 'debug'] for name in BINARIES}


def plan_for(out, prioritize=()):
    plan = make_plan(out / 'checks')
    for profile in ['release', 'debug']:
        for script, binary in [('street_smoke', 'engine-street-blockout'),
                               ('modular_walkthrough_smoke', 'engine-modular-kit')]:
            folder = out / 'checks' / profile / script
            plan.append(dict(profile=profile, check=script, folder=str(folder), skip_reason=None,
                             command=[sys.executable, '-X', 'utf8', 'tools/' + script + '.py',
                                      '--executable', f'target/{profile}/{binary}.exe', '--output-dir', str(folder)]))
    assert len(plan) == 68 and not any(row['skip_reason'] for row in plan)
    by_name={row['profile']+':'+row['check']:row for row in plan}
    if len(prioritize)!=len(set(prioritize)) or any(name not in by_name for name in prioritize):
        raise ValueError('Priorities must be unique profile:check names from the complete native queue')
    plan=[by_name[name] for name in prioritize]+[row for row in plan if row['profile']+':'+row['check'] not in prioritize]
    assert len(plan)==68 and len({row['profile']+':'+row['check'] for row in plan})==68
    return plan


def baseline_matches(current, built, receipt=None):
    if receipt is not None:
        path = (ROOT / receipt).resolve()
        if not path.is_relative_to(BASE.resolve()) or path.name != 'native-build-baseline.json':
            raise RuntimeError('Build baseline must be an owned phase-3 native-build-baseline.json receipt')
        proof = json.loads(path.read_text(encoding='utf-8'))
        assert proof['verified'] is True and proof['inputs_unchanged'] is True
        assert {p: h for p, h in current.items() if product(p)} == proof['product_inputs'], 'Product inputs differ from rebuilt baseline'
        assert built == proof['binaries'], 'Executables differ from rebuilt baseline'
        gates = json.loads((ROOT / proof['gate_results']).read_text(encoding='utf-8'))
        expected = [
            ['cargo', 'fmt', '--all', '--', '--check'],
            ['cargo', 'check', '--workspace', '--all-targets', '--locked', '--offline', '--features', 'engine-sandbox/playtest-headless'],
            ['cargo', 'clippy', '--workspace', '--all-targets', '--locked', '--offline', '--features', 'engine-sandbox/playtest-headless', '--', '-D', 'warnings'],
            ['cargo', 'test', '--workspace', '--locked', '--offline', '--features', 'engine-sandbox/playtest-headless'],
            ['cargo', 'build', '--workspace', '--locked', '--offline', '--features', 'engine-sandbox/playtest-headless'],
            ['cargo', 'build', '--workspace', '--release', '--locked', '--offline', '--features', 'engine-sandbox/playtest-headless'],
        ]
        assert len(gates) == 6 and [row['command'] for row in gates] == expected and all(row['exit_code'] == 0 for row in gates)
        assert sha(ROOT / proof['gate_results']) == proof['gate_results_sha256']
        return proof['product_commit']
    baseline = json.loads((ROOT / 'artifacts/phase-2/focus-final/inputs.json').read_text(encoding='utf-8'))
    # about.toml is a license tool setting, not a native build input.
    relevant = {p: h for p, h in baseline.items() if product(p) and p != 'about.toml'}
    now = {p: h for p, h in current.items() if product(p)}
    assert now == relevant, 'Product inputs differ from the verified focus-final build; rebuild/reverify first'
    proof = json.loads((ROOT / 'artifacts/phase-2/focus-final/postcommit.json').read_text(encoding='utf-8'))
    for path, expected in proof['binary_sha256'].items():
        normalized = path.replace('\\', '/')
        if normalized in built:
            assert built[normalized] == expected, 'Binary differs from verified build: ' + path
    return proof['commit']


def prepare(receipt=None, prioritize=()):
    with verification_lock():
        current, built = sources(), binaries()
        commit = baseline_matches(current, built, receipt)
        out = BASE / ('desktop-local-' + datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S%fZ'))
        out.mkdir(parents=True, exist_ok=False)
        plan = plan_for(out,prioritize)
        write_json(out / 'manifest.json', dict(product_baseline=commit, baseline_receipt=receipt, prioritize=list(prioritize), sources=current, binaries=built, plan=plan,
                   excluded_generated_inputs=['assets/test/generated/ (gitignored smoke-test outputs)']))
        write_json(out / 'state.json', dict(status='PREPARED', native_checks='NOT RUN', count=len(plan), pid=None))
        write_json(POINTER, dict(session=out.name))
    print('Prepared 68 native checks (70 subcases including street controls). No windows opened.')
    print('Session:', out)
    return out


def prepared():
    name = json.loads(POINTER.read_text(encoding='utf-8'))['session']
    out = (BASE / name).resolve()
    if out.parent != BASE.resolve() or not out.name.startswith('desktop-local-') or out.is_symlink():
        raise RuntimeError('Prepared session must be a direct owned phase-3 directory')
    return out


def runtime_files(runtime):
    if not runtime.resolve().is_relative_to(ROOT) or runtime.is_symlink() or runtime.is_junction():
        raise RuntimeError('Runtime scenes must remain in the owned workspace directory')
    runtime.mkdir(parents=True, exist_ok=True)
    files = sorted(runtime.glob('*.scene.json'))
    for path in files:
        if path.is_symlink() or not path.is_file() or path.resolve().parent != runtime.resolve():
            raise RuntimeError('Refusing an indirect/non-file runtime scene: ' + str(path))
    return files


def backup_runtime(out, runtime=RUNTIME):
    before = out / 'runtime-before'
    before.mkdir(exist_ok=False)
    originals = {}
    for path in runtime_files(runtime):
        shutil.copy2(path, before / path.name)
        originals[path.name] = sha(path)
    write_json(out / 'runtime-originals.json', originals)
    # Copy every original successfully before removing any original name.
    for name, expected in originals.items():
        path = runtime / name
        assert sha(path) == expected and sha(before / name) == expected, 'Runtime scene changed during backup'
    return originals


def restore_runtime(out, originals, runtime=RUNTIME):
    for name, expected in originals.items():
        original = out / 'runtime-before' / name
        assert original.resolve().parent == (out / 'runtime-before').resolve() and sha(original) == expected
    after = out / 'runtime-after'
    after.mkdir(exist_ok=False)
    for path in runtime_files(runtime):
        shutil.copy2(path, after / path.name)
    for path in runtime_files(runtime):
        assert sha(path) == sha(after / path.name), 'Runtime scene changed during preservation; originals retained in runtime-before'
    for path in runtime_files(runtime):
        path.unlink()  # Only exact, validated workspace scene files; post-test copies retained above.
    for name, expected in originals.items():
        original = out / 'runtime-before' / name
        shutil.copy2(original, runtime / name)
        assert sha(runtime / name) == expected
    write_json(out / 'runtime-restored.json', dict(passed=True, originals=originals,
                                                 post_test_scenes=[p.name for p in after.iterdir()]))


def run_prepared():
    if not __debug__:
        raise RuntimeError('Verification requires Python assertions; disable optimization before running')
    if os.name != 'nt':
        raise RuntimeError('Native desktop acceptance currently targets Windows')
    out = prepared()
    manifest = json.loads((out / 'manifest.json').read_text(encoding='utf-8'))
    assert json.loads((out / 'state.json').read_text())['status'] == 'PREPARED', 'Session already used; prepare a new one'
    print('UBE native desktop acceptance: allow about 10-15 minutes. Test audio may play.')
    print('Close other UBE windows. Keep this desktop idle. Do not switch windows during checks.')
    print('The first failure stops the queue. Logs and pre-existing workspace scenes are preserved.')
    input('Press Enter here when ready to start: ')
    with verification_lock():
        assert sources() == manifest['sources'], 'Source/helper inputs changed; prepare again before testing'
        assert binaries() == manifest['binaries'], 'Executables changed; prepare again before testing'
        baseline_matches(manifest['sources'], manifest['binaries'], manifest.get('baseline_receipt'))
        plan = plan_for(out,manifest.get('prioritize',[]))
        assert plan == manifest['plan'], 'Prepared queue differs from current fixed queue'
        state = dict(status='RUNNING', pid=os.getpid(), process_identity=current_identity(), active=None, completed=0, count=len(plan), native_checks='IN PROGRESS')
        write_json(out / 'state.json', state)
        originals = None
        rows = []
        failure = None
        cleanup_confirmed = True

        def progress(event, row):
            if event == 'starting':
                state['active'] = dict(profile=row['profile'], check=row['check'])
                print(f"[{state['completed'] + 1}/{len(plan)}] {row['profile']} {row['check']}", flush=True)
            else:
                state['completed'] += 1
                if row['exit_code'] != 0:
                    print(row['profile'], row['check'], row['exit_code'], flush=True)
            write_json(out / 'state.json', state)

        try:
            originals = backup_runtime(out, RUNTIME)
            for path in runtime_files(RUNTIME):
                assert originals.get(path.name) == sha(path), 'Runtime scene changed before check startup'
            for name in originals:
                (RUNTIME / name).unlink()
            rows = execute_plan(plan, out, stop_on_failure=True, timeout=100, progress=progress, verbose=False)
        except BaseException as error:
            cleanup_confirmed = not isinstance(error, OwnedProcessCleanupError)
            failure = traceback.format_exc()
            (out / 'runner-error.log').write_text(failure, encoding='utf-8')
            results = out / 'results.json'
            rows = json.loads(results.read_text(encoding='utf-8')) if results.exists() else []
            for item in plan[len(rows):]:
                row = {k: item[k] for k in ['profile', 'check', 'command']}
                active = state['active'] and item['check'] == state['active']['check'] and item['profile'] == state['active']['profile']
                row.update(exit_code='runner failed' if active else 'NOT RUN', reason='Runner stopped; see runner-error.log', elapsed_s=0)
                rows.append(row)
            write_json(results, rows)
        finally:
            try:
                if originals is not None and cleanup_confirmed:
                    restore_runtime(out, originals, RUNTIME)
            except BaseException:
                failure = (failure or '') + traceback.format_exc()
                (out / 'runner-error.log').write_text(failure, encoding='utf-8')
            try:
                inputs_unchanged = sources() == manifest['sources'] and binaries() == manifest['binaries']
            except BaseException:
                inputs_unchanged = False
                failure = (failure or '') + traceback.format_exc()
                (out / 'runner-error.log').write_text(failure, encoding='utf-8')
            passed = not failure and len(rows) == len(plan) and all(r['exit_code'] == 0 for r in rows) and inputs_unchanged
            state.update(status='PASSED' if passed else 'FAILED', active=None, native_checks='PASS' if passed else 'INCOMPLETE',
                         inputs_unchanged=inputs_unchanged, runner_error=bool(failure),
                         cleanup_confirmed=cleanup_confirmed,
                         passed=sum(r['exit_code'] == 0 for r in rows),
                         not_run=sum(r['exit_code'] == 'NOT RUN' for r in rows))
            write_json(out / 'state.json', state)
    print('\nFINISHED:', state['status'], '  Evidence:', out)
    if cleanup_confirmed:
        print('You may use the PC normally now. Tell Codex the launcher finished.')
    else:
        print('A test process may still be open. Backups are preserved in runtime-before; tell Codex before further testing.')
    return 0 if passed else 1


def main():
    if not __debug__:
        raise RuntimeError('Verification requires Python assertions; disable optimization before running')
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--prepare', action='store_true')
    group.add_argument('--dry-run', action='store_true')
    group.add_argument('--run-prepared', action='store_true')
    parser.add_argument('--baseline-receipt', help='Owned successful local rebuild receipt, for --prepare only')
    parser.add_argument('--prioritize',nargs='*',default=[],help='Run these profile:check names first; all 68 checks remain required')
    args = parser.parse_args()
    if args.baseline_receipt and not args.prepare:
        parser.error('--baseline-receipt may only be used with --prepare')
    if args.prioritize and args.run_prepared:
        parser.error('--prioritize is set at preparation, not execution')
    os.chdir(ROOT)
    if args.prepare:
        prepare(args.baseline_receipt,args.prioritize)
        return 0
    if args.dry_run:
        print(json.dumps(plan_for(BASE / 'dry-run',args.prioritize), indent=2))
        return 0
    return run_prepared()


if __name__ == '__main__':
    raise SystemExit(main())
