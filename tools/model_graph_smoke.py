"""Incremental DX12 graph/bake equivalence, mirror/shared instances and named edit proof."""
import argparse
import json
import re
import subprocess
import time
from pathlib import Path
from asset_root_smoke import changed
from generate_model_graph_fixture import generate
from input_smoke import post_message
from native_env import native_env
from render_smoke import wait_for_window, WM_CLOSE
from window_capture import capture_client_image


def run(exe: Path, out: Path) -> dict:
    repo = exe.parent.parent.parent
    generate(repo)
    out.mkdir(parents=True, exist_ok=True)
    for name in ['request.signal', 'view.txt']:
        (out / name).unlink(missing_ok=True)
    stdout, stderr = out / 'stdout.log', out / 'stderr.log'
    with stdout.open('wb') as so, stderr.open('wb') as se:
        child = subprocess.Popen([str(exe), 'graph', str(out)], cwd=repo, env=native_env(), stdout=so, stderr=se)
        def wait(marker: str) -> None:
            deadline = time.monotonic() + 25
            while marker not in stderr.read_text(encoding='utf-8'):
                if child.poll() is not None:
                    raise AssertionError(stderr.read_text(encoding='utf-8'))
                if time.monotonic() > deadline:
                    raise TimeoutError(marker)
                time.sleep(.01)
        try:
            hwnd = wait_for_window('UBE Model Graph Check', child, 20)
            wait('GRAPH_BOOTSTRAP')
            (out / 'request.signal').touch()
            wait('GRAPH_READY')
            markers = stderr.read_text(encoding='utf-8')
            match = re.search(r'GRAPH_READY unique=(\d+) instances=(\d+) gpu=(\d+) baked=(\d+) partial=(\d+) max_upload=(\d+)', markers)
            assert match, markers
            unique, instances, gpu, baked, partial, maximum = map(int, match.groups())
            assert unique == 2 and instances == 6 and gpu < baked < gpu * 3 and partial > 0 and 0 < maximum <= 4096
            for index, name in enumerate(['graph', 'baked', 'wrong-normal', 'edited', 'edited-baked']):
                (out / 'view.txt').write_text(str(index), encoding='utf-8')
                wait('GRAPH_VIEW ' + str(index))
                time.sleep(.25)
                capture_client_image(hwnd).save(out / (name + '.png'))
            equivalent = changed(out / 'graph.png', out / 'baked.png')
            wrong = changed(out / 'graph.png', out / 'wrong-normal.png')
            edited = changed(out / 'graph.png', out / 'edited.png')
            edited_equivalent = changed(out / 'edited.png', out / 'edited-baked.png')
            assert equivalent < .002, equivalent
            assert wrong > .002, wrong
            assert edited > .005, edited
            assert edited_equivalent < .002, edited_equivalent
            text = stderr.read_text(encoding='utf-8')
            assert 'panicked at' not in text and 'GRAPH_ERROR' not in text
            post_message(hwnd, WM_CLOSE)
            assert child.wait(timeout=8) == 0
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=5)
    result = {'passed': True, 'unique_primitives': unique, 'instances': instances,
        'actual_graph_gpu_bytes': gpu, 'baked_payload_gpu_bytes': baked, 'max_upload_bytes': maximum,
        'partial_frames': partial, 'graph_bake_pixel_difference': equivalent,
        'wrong_normal_negative_control_pixel_difference': wrong, 'named_edit_pixel_difference': edited,
        'edited_graph_bake_pixel_difference': edited_equivalent, 'clean_exit': True}
    (out / 'results.json').write_text(json.dumps(result, indent=2), encoding='utf-8')
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--executable', type=Path, required=True)
    parser.add_argument('--output-dir', type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.executable.resolve(), args.output_dir.resolve()), indent=2))
