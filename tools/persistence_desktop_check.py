"""Owner-driven native save/load acceptance; no desktop automation or profile IO.

Preparation and verification are window-free. Only --run-prepared launches games;
the owner supplies all game input. Each profile uses an isolated child APPDATA.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import traceback
import uuid

import desktop_acceptance as desktop
from local_verification_lock import verification_lock
from native_env import native_env

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / 'artifacts/phase-4'
POINTER = BASE / 'persistence-desktop-prepared.json'
REFERENCE = BASE / 'assertions-final/verified-build.json'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def frozen_inputs(reference_path=REFERENCE):
    reference_path = Path(reference_path).resolve()
    require(reference_path.is_relative_to(BASE.resolve()) and reference_path.is_file(),
            'Build reference must be a phase-4 evidence file')
    reference = json.loads(reference_path.read_text(encoding='utf-8'))
    require(reference.get('passed') is True and reference.get('inputs_unchanged') is True,
            'Build reference is not a passing frozen build receipt')
    sources = desktop.sources()
    for name, digest in reference['sources'].items():
        require(sources.get(name) == digest, 'Changed verified input: ' + name)
    require(set(sources) - set(reference['sources']) <=
            {'tools/persistence_desktop_check.py'}, 'Unreviewed additional product/tool input')
    binaries = {**reference['binaries'], **reference['example_binaries']}
    for name, digest in binaries.items():
        require(desktop.sha(ROOT / name) == digest, 'Changed verified binary: ' + name)
    return dict(sources=sources, binaries=binaries, reference_sha256=desktop.sha(reference_path))


def decode(path):
    require(path.is_file() and not path.is_symlink(), 'Save is not a regular file')
    require(path.stat().st_size <= 56 + 4096 + 32 * 1024 * 1024, 'Oversized save')
    raw = path.read_bytes()
    require(len(raw) >= 56 and raw[:8] == b'UBESAVE\0', 'Invalid save framing')
    version, h, p = struct.unpack('<IIQ', raw[8:24])
    require(version == 1 and h <= 4096 and p <= 32 * 1024 * 1024 and
            len(raw) == 56 + h + p, 'Invalid save version or lengths')
    require(hashlib.sha256(raw[:24] + raw[56:]).digest() == raw[24:56],
            'Save checksum mismatch')
    header = json.loads(raw[56:56+h])
    snapshot = json.loads(raw[56+h:])
    require(header['identity'] == dict(studio='ube-examples', game='persistence') and
            header['game_version'] == '0.1', 'Unexpected game identity/version')
    require(snapshot['version'] == 3 and snapshot['game']['version'] == 1 and
            snapshot['scene']['version'] == 5, 'Unexpected world/game schema')
    game = json.loads(bytes(snapshot['game']['bytes']))
    session = snapshot['session']
    require(game['ticks'] == session['completed_tick'], 'Incoherent game/session clock')
    require(header['playtime_millis'] == session['completed_tick'] *
            session['fixed_step_nanos'] // 1_000_000, 'Incoherent header clock')
    entities = {e['persistent_id']: e for e in snapshot['scene']['entities']}
    require(len(entities) == len(snapshot['scene']['entities']), 'Duplicate entity identity')
    require(len(game['containers']) == 2 and len(set(game['containers'])) == 2 and
            len(game['buildings']) == 2 and len(set(game['buildings'])) == 2,
            'Expected two distinct building/container identities')
    total = game['carried']
    for i, owner in enumerate(game['containers']):
        records = [c for c in entities[owner]['components']
                   if c['type_name'] == 'persistence-demo.container.v1']
        require(len(records) == 1, 'Missing/duplicate registered container')
        value = records[0]['value']
        require(value['partner'] == game['containers'][1-i] and
                value['partner'] in entities, 'Unresolved/corrupt persistent link')
        total += value['supplies']
    require(total == 20 and 0 <= game['carried'] <= 20, 'Supplies not conserved')
    prefabs = snapshot['scene']['prefabs']
    require(len(prefabs) == 2 and {v['root'] for v in prefabs} == set(game['buildings']),
            'Missing/duplicate prefab instance')
    for instance in prefabs:
        require(instance['asset'] == '00000000000000000000000000000841', 'Wrong prefab asset')
        q = instance.get('overrides', {}).get('nodes/door', {}).get('rotation', [0, 0, 0, 1])
        expected = [0, math.sin(math.pi/4), 0, math.cos(math.pi/4)] if game['open'] else [0, 0, 0, 1]
        require(len(q) == 4 and abs(abs(sum(a*b for a, b in zip(q, expected))) - 1) < 1e-5,
                'Door intent and actual prefab rotation disagree')
    return header, snapshot, game


def verify_profile(folder):
    return verify_save_restore(folder / 'first.save', folder / 'restored.save',
                               folder / 'restore.stdout.log',
                               folder / 'data/ube-examples/persistence/saves/demo.bak1')


def verify_save_restore(first_path, second_path, log_path, backup_path):
    first = decode(first_path)
    second = decode(second_path)
    h1, a, ga = first
    h2, b, gb = second
    require(h1['generation'] == 1 and h2['generation'] == 2, 'Wrong native save generations')
    require(ga['open'] is True, 'Press E once before the first save to open the doors')
    require(a['session']['view']['mode'] != 'ThirdPerson', 'Press V once before the first save')
    require(abs(a['session']['motor']['position'][0]) > .5,
            'Hold D for about one second before the first save')
    require(a['scene'] == b['scene'], 'Restored persistent world differs')
    require({k: v for k, v in ga.items() if k != 'ticks'} ==
            {k: v for k, v in gb.items() if k != 'ticks'}, 'Restored game data differs')
    for field in ['seed', 'rng_version', 'fixed_step_nanos', 'character', 'camera', 'view']:
        require(a['session'][field] == b['session'][field], 'Restored session field differs: ' + field)
    pa, pb = a['session']['motor']['position'], b['session']['motor']['position']
    require(all(math.isfinite(v) for v in pa + pb) and
            all(abs(pa[i]-pb[i]) < (.01 if i == 1 else 1e-4) for i in range(3)),
            'Restored player position differs beyond idle contact-settling tolerance')
    log = log_path.read_text(encoding='utf-8')
    ticks = re.findall(r'saved session published[^\r\n]*\bcompleted_tick=(\d+)', log)
    require(ticks == [str(a['session']['completed_tick'])],
            'Expected exactly one actual native publication of the saved tick')
    require(b['session']['completed_tick'] > a['session']['completed_tick'],
            'Restored game did not resume its saved clock')
    require(backup_path.read_bytes() == first_path.read_bytes(), 'Native backup differs from the first saved generation')
    return dict(passed=True, first_generation=1, restored_generation=2,
                saved_tick=a['session']['completed_tick'], resaved_tick=b['session']['completed_tick'],
                complete_scene_and_game_equal=True, persistent_links_resolve=True,
                player_position_restored=True, camera_restored=True,
                native_publication_log_verified=True, fresh_process_load=True)


def prepare(reference_path=REFERENCE):
    with verification_lock():
        frozen = frozen_inputs(reference_path)
        folder = BASE / ('persistence-desktop-' + uuid.uuid4().hex)
        folder.mkdir()
        prepared = dict(folder=str(folder), reference=str(Path(reference_path).resolve()),
                        frozen=frozen, profiles=['release', 'debug'],
                        windows_started=False, passed=False)
        desktop.write_json(folder / 'prepared.json', prepared)
        desktop.write_json(POINTER, prepared)
        print('Prepared; no windows opened. Evidence:', folder)


def run_game(profile, folder, name):
    executable = ROOT / f'target/{profile}/engine-persistence.exe'
    with (folder / f'{name}.stdout.log').open('wb') as stdout, \
            (folder / f'{name}.stderr.log').open('wb') as stderr:
        process = subprocess.Popen([str(executable), '--root', str(ROOT / 'assets')], cwd=ROOT,
                                   env=native_env({'APPDATA': str(folder / 'data')}),
                                   stdout=stdout, stderr=stderr,
                                   creationflags=subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0)
        desktop.write_json(folder / f'{name}.process.json', dict(pid=process.pid, executable=str(executable)))
        try:
            require(process.wait(timeout=600) == 0, 'Native game exited with an error')
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=10)
        for log in [folder / f'{name}.stdout.log', folder / f'{name}.stderr.log']:
            require(' ERROR ' not in log.read_text(encoding='utf-8'), 'Native ERROR log: ' + str(log))


def run_prepared():
    prepared = json.loads(POINTER.read_text(encoding='utf-8'))
    folder = Path(prepared['folder']).resolve()
    require(folder.parent == BASE.resolve() and folder.name.startswith('persistence-desktop-'),
            'Evidence root must be a prepared direct phase-4 child')
    require(prepared == json.loads((folder / 'prepared.json').read_text(encoding='utf-8')),
            'Prepared receipt mismatch')
    require(not (folder / 'acceptance.json').exists() and
            not any((folder / profile).exists() for profile in ['release', 'debug']),
            'This prepared check has already started; preserve it and prepare a new check')
    reference_path = prepared.get('reference', REFERENCE)
    result = dict(passed=False, full_engine_complete=False, phase_4_complete=False, profiles=[])
    with verification_lock():
        require(frozen_inputs(reference_path) == prepared['frozen'], 'Inputs changed; prepare a new check')
        try:
            print('Four short game windows: save and fresh-process restore in RELEASE and DEBUG.')
            print('You control every key; this checker never clicks, focuses or sends input.')
            print('Test saves are isolated. Normal profile saves remain untouched.')
            for profile in prepared['profiles']:
                case = folder / profile
                case.mkdir()
                (case / 'data').mkdir()
                print('\n' + profile.upper() + ' / FIRST WINDOW:')
                print('Press E once, V once, then hold D about one second and release it.')
                print('Wait a second; press F6. Wait for HUD "Saved generation 1", then close the game using X.')
                input('Press Enter to open this first window: ')
                run_game(profile, case, 'first')
                save = case / 'data/ube-examples/persistence/saves/demo.save'
                (case / 'first.save').write_bytes(save.read_bytes())
                h, snap, game = decode(case / 'first.save')
                require(h['generation'] == 1 and game['open'] is True and
                        snap['session']['view']['mode'] != 'ThirdPerson' and
                        abs(snap['session']['motor']['position'][0]) > .5,
                        'First window did not save the required door/camera/movement changes')
                print('\n' + profile.upper() + ' / SECOND WINDOW:')
                print('Fresh startup has closed doors and the default third-person camera.')
                print('Press F7; wait for "Loaded generation 1" and observe the restored doors/camera/position.')
                print('Do not press E, V or movement keys. Press F6, wait for "Saved generation 2", then close using X.')
                input('Press Enter to open this second window: ')
                run_game(profile, case, 'restore')
                (case / 'restored.save').write_bytes(save.read_bytes())
                proof = verify_profile(case)
                proof['owner_reported_visual_restore'] = input(
                    'Did the second window visibly restore the changed scene/camera/position? [y/N] ').strip().lower() == 'y'
                require(proof['owner_reported_visual_restore'], 'Visual acceptance was not confirmed')
                proof['profile'] = profile
                result['profiles'].append(proof)
                print(profile.upper(), 'PASSED')
            require(frozen_inputs(reference_path) == prepared['frozen'], 'Inputs changed during acceptance')
            result['passed'] = True
            result['frozen_inputs'] = prepared['frozen']
        except Exception as error:
            result['error'] = str(error)
            traceback.print_exc()
        finally:
            result['files'] = [{'path': str(p.relative_to(ROOT)), 'sha256': desktop.sha(p)}
                               for p in sorted(folder.rglob('*')) if p.is_file() and p.name != 'acceptance.json']
            desktop.write_json(folder / 'acceptance.json', result)
            print('\nFINISHED:', 'PASSED' if result['passed'] else 'FAILED', 'Evidence:', folder)
    return 0 if result['passed'] else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument('--prepare', action='store_true')
    mode.add_argument('--run-prepared', action='store_true')
    parser.add_argument('--reference', type=Path, default=REFERENCE,
                        help='Passing frozen build receipt to bind when preparing a new check')
    args = parser.parse_args()
    if args.prepare:
        prepare(args.reference)
        return 0
    return run_prepared()


if __name__ == '__main__':
    raise SystemExit(main())
