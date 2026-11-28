"""Use exported CLI model bytes through the real asset worker and production GPU uploader."""
import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path
from local_verification_lock import verification_lock

p = argparse.ArgumentParser()
p.add_argument('model', type=Path)
p.add_argument('--material', action='store_true')
p.add_argument('output', type=Path)
a = p.parse_args()
a.output.mkdir(parents=True, exist_ok=False)
rows = []
env = os.environ.copy()
marker='MATERIAL_GPU_PASS' if a.material else 'MODEL_GPU_PASS'
env['UBE_MATERIAL_PROOF' if a.material else 'UBE_MODEL_PROOF'] = str(a.model.resolve())
with verification_lock():
    for profile in ['debug', 'release']:
        cmd = ['cargo', 'test', '-p', 'engine_render', '--locked', '--offline']
        if profile == 'release':
            cmd.append('--release')
        cmd += ['material_proof::' if a.material else 'model_proof::', '--', '--ignored', '--nocapture', '--test-threads=1']
        log = a.output / f'{profile}.log'
        with log.open('w', encoding='utf-8') as f:
            r = subprocess.run(cmd, env=env, stdout=f, stderr=subprocess.STDOUT, timeout=180)
        text = log.read_text(encoding='utf-8')
        used = [path for path in (Path('target') / profile / 'deps').glob('engine_render-*.exe') if str(path) in text]
        row = {'profile': profile, 'command': cmd, 'exit_code': r.returncode,
               'input_sha256': hashlib.sha256(a.model.read_bytes()).hexdigest(),
               'harnesses': {str(path): hashlib.sha256(path.read_bytes()).hexdigest() for path in used},
               'markers': [line[line.index(marker):] for line in text.splitlines() if marker in line]}
        rows.append(row)
        (a.output / 'results.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
        assert r.returncode == 0 and len(used) == 1 and marker in text, log
        print(f'{profile}: cooked resource worker/GPU readback PASS', flush=True)
