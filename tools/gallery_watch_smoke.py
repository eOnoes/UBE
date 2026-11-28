"""Visible normal gallery: watched texture edits, failed-edit preservation, recovery.

This supplements the full native suite; it never changes that suite's results.
Prepare is window-free. The owner starts --run-prepared from the desktop.
"""
import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import time
import traceback
from PIL import Image, ImageChops
import desktop_acceptance as d
from generate_resource_fixture import generate
from local_verification_lock import verification_lock
from movement_smoke import require_focus
from native_env import native_env
from native_test_monitor import current_identity
from input_smoke import post_message
from render_smoke import WM_CLOSE, wait_for_window
from window_capture import capture_client_image

POINTER=d.BASE/'gallery-watch-prepared.json'
LAUNCHER='Run-Texture-Reload-Check.cmd'
TITLE='Unbiased Bob Engine Gallery — nerd 0.1'


def sources():
    result=d.sources()
    result[LAUNCHER]=d.sha(d.ROOT/LAUNCHER)
    return result


def fixture(out):
    original=generate(out/'source-fixture',d.ROOT/'target/debug/ube-asset.exe')
    root=out/'game-data';models=root/'models';models.mkdir(parents=True)
    raw=(original/'a.glb').read_bytes();length=struct.unpack_from('<I',raw,12)[0]
    doc=json.loads(raw[20:20+length]);material=doc['materials'][0]
    material['doubleSided']=True
    material['pbrMetallicRoughness']['baseColorFactor']=[1,1,1,1]
    encoded=json.dumps(doc,separators=(',',':')).encode();encoded+=b' '*(-len(encoded)%4)
    rest=raw[20+length:]
    (models/'BoxTextured.glb').write_bytes(struct.pack('<III',0x46546c67,2,20+len(encoded)+len(rest))
        +struct.pack('<II',len(encoded),0x4e4f534a)+encoded+rest)
    inputs=out/'edit-inputs';inputs.mkdir()
    for name,color in [('red',(255,0,0,255)),('green',(0,255,0,255)),('blue',(0,0,255,255))]:
        Image.new('RGBA',(128,128),color).save(inputs/(name+'.png'))
    (inputs/'invalid.png').write_bytes(b'UBE deliberately invalid PNG')
    shutil.copyfile(inputs/'red.png',models/'shared.png')
    fonts=root/'fonts';fonts.mkdir()
    shutil.copyfile(d.ROOT/'assets/fonts/IBMPlexMono-Regular.ttf',fonts/'IBMPlexMono-Regular.ttf')
    subprocess.run([str(d.ROOT/'target/debug/ube-asset.exe'),'new-meta','--root',str(root)],
                   check=True,capture_output=True,creationflags=subprocess.CREATE_NO_WINDOW)
    return root


def prepare(executable):
    with verification_lock():
        executable=executable.resolve()
        if not executable.is_relative_to(d.ROOT) or not executable.is_file():
            raise ValueError('Expected the locally built watched gallery binary')
        out=d.BASE/('desktop-local-watch-'+datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%S%fZ'))
        out.mkdir(parents=True);root=fixture(out)
        stable={p.relative_to(root).as_posix():d.sha(p) for p in root.rglob('*')
                if p.is_file() and p!=root/'models/shared.png'}
        d.write_json(out/'manifest.json',dict(kind='visible-gallery-watch',executable=str(executable),
            executable_sha256=d.sha(executable),sources=sources(),default_binaries=d.binaries(),
            stable_fixture=stable,initial_texture_sha256=d.sha(root/'models/shared.png')))
        d.write_json(out/'state.json',dict(status='PREPARED',pid=None,count=1,completed=0,native_checks='NOT RUN'))
        d.write_json(POINTER,dict(session=out.name))
    print('Prepared one visible gallery reload check; no windows opened:',out)
    return out


def selected():
    name=json.loads(POINTER.read_text(encoding='utf-8'))['session'];out=(d.BASE/name).resolve()
    if out.parent!=d.BASE.resolve() or not out.name.startswith('desktop-local-watch-'):
        raise ValueError('Expected the owned gallery-watch session')
    return out


def color_counts(image):
    channels=image.convert('RGB').split();masks=[]
    for channel in range(3):
        mask=channels[channel].point(lambda value:255 if value>70 else 0)
        for other in range(3):
            if other!=channel:
                mask=ImageChops.multiply(mask,channels[other].point(lambda value:255 if value<35 else 0))
        masks.append(mask)
    halves=[]
    for left,right in [(0,image.width//2),(image.width//2,image.width)]:
        halves.append([mask.crop((left,0,right,image.height)).histogram()[255] for mask in masks])
    return halves


def run(out,manifest,lifecycle):
    root=out/'game-data';texture=root/'models/shared.png';stdout=out/'stdout.log';stderr=out/'stderr.log'
    exe=Path(manifest['executable']);captures={}
    with stdout.open('wb') as so,stderr.open('wb') as se:
        child=subprocess.Popen([str(exe)],cwd=out,env=native_env({'UBE_ASSET_ROOT':str(root)}),stdout=so,stderr=se)
        lifecycle.update(pid=child.pid,cleanup_confirmed=False)
        try:
            hwnd=wait_for_window(TITLE,child,20)
            def guard(stage):
                if child.poll() is not None:
                    raise AssertionError('Gallery exited during '+stage+': '+stderr.read_text(encoding='utf-8')[-1500:])
                require_focus(hwnd,child.pid,out,stage)
            def frame(color,stage,seconds=25):
                deadline=time.monotonic()+seconds
                while True:
                    guard(stage);image=capture_client_image(hwnd);counts=color_counts(image)
                    if all(half[color]>100 and all(half[c]<10 for c in range(3) if c!=color) for half in counts):
                        image.save(out/(stage+'.png'));captures[stage]=counts;return
                    if time.monotonic()>deadline:
                        raise TimeoutError('Gallery did not show '+stage+' in both instances: '+str(counts))
                    time.sleep(.05)
            frame(0,'initial-red')
            shutil.copyfile(out/'edit-inputs/green.png',texture)
            frame(1,'watched-green')
            after=len(stdout.read_text(encoding='utf-8'))
            shutil.copyfile(out/'edit-inputs/invalid.png',texture)
            deadline=time.monotonic()+25
            while True:
                guard('await-invalid-edit')
                failures=[line for line in stdout.read_text(encoding='utf-8')[after:].splitlines()
                          if 'asset request failed' in line and 'BoxTextured.glb' in line]
                if failures:break
                if time.monotonic()>deadline:
                    raise TimeoutError('Invalid watched edit was not reported: '+stdout.read_text(encoding='utf-8')[-1800:])
                time.sleep(.05)
            for index in range(5):
                frame(1,'invalid-preserved-'+str(index),5);time.sleep(.15)
            shutil.copyfile(out/'edit-inputs/blue.png',texture)
            frame(2,'recovered-blue')
            for name,expected in manifest['stable_fixture'].items():assert d.sha(root/name)==expected,name
            assert child.poll() is None
            guard('close');post_message(hwnd,WM_CLOSE);assert child.wait(timeout=8)==0
        finally:
            if child.poll() is None:child.kill();child.wait(timeout=5)
            lifecycle['cleanup_confirmed']=child.poll() is not None
    assert not stderr.read_text(encoding='utf-8').strip()
    result=dict(passed=True,window_created=True,output_device_opened=False,same_process_and_hwnd=True,
        both_instances_changed_after_real_file_events=True,invalid_edit_logged_and_old_pixels_retained=True,
        repaired_edit_recovered=True,stable_ids_and_sources_unchanged=True,captures=captures,
        invalid_edit_warnings=failures,clean_exit=True)
    d.write_json(out/'results.json',result)
    return result


def run_prepared():
    out=selected();manifest=json.loads((out/'manifest.json').read_text(encoding='utf-8'))
    assert json.loads((out/'state.json').read_text())['status']=='PREPARED','Session already used'
    print('One visible texture-reload check, about 30 seconds. Keep Codex minimized and the PC idle.')
    input('Press Enter to start: ')
    with verification_lock():
        assert sources()==manifest['sources'] and d.binaries()==manifest['default_binaries']
        assert d.sha(Path(manifest['executable']))==manifest['executable_sha256']
        root=out/'game-data'
        assert d.sha(root/'models/shared.png')==manifest['initial_texture_sha256']
        assert all(d.sha(root/name)==expected for name,expected in manifest['stable_fixture'].items())
        state=dict(status='RUNNING',pid=os.getpid(),process_identity=current_identity(),count=1,completed=0,
                   active=dict(profile='debug-watch',check='gallery_texture_reload'),native_checks='IN PROGRESS')
        d.write_json(out/'state.json',state);passed=False;lifecycle=dict(cleanup_confirmed=True)
        try:
            run(out,manifest,lifecycle);passed=True
        except BaseException:
            (out/'check.log').write_text(traceback.format_exc(),encoding='utf-8')
        unchanged=sources()==manifest['sources'] and d.binaries()==manifest['default_binaries']
        passed=passed and unchanged and lifecycle['cleanup_confirmed']
        state.update(status='PASSED' if passed else 'FAILED',active=None,completed=1,
                     inputs_unchanged=unchanged,cleanup_confirmed=lifecycle['cleanup_confirmed'],
                     child_pid=lifecycle.get('pid'),native_checks='PASS' if passed else 'INCOMPLETE')
        d.write_json(out/'state.json',state)
    print('FINISHED:','PASSED' if passed else 'FAILED',' Evidence:',out)
    print('You may use the PC normally now; tell Codex the check finished.')
    return 0 if passed else 1


if __name__=='__main__':
    if not __debug__:raise RuntimeError('Verification requires Python assertions')
    parser=argparse.ArgumentParser();group=parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--prepare',type=Path,metavar='WATCHED_GALLERY_EXE');group.add_argument('--run-prepared',action='store_true')
    args=parser.parse_args()
    if args.prepare:prepare(args.prepare)
    else:raise SystemExit(run_prepared())
