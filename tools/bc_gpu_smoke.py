"""Explicit window-free DX12 upload regressions in both build profiles."""
import argparse
import hashlib
import json
import subprocess
import time
from pathlib import Path
from local_verification_lock import verification_lock


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('output', type=Path)
    out = parser.parse_args().output
    out.mkdir(parents=True, exist_ok=False)
    rows = []
    with verification_lock():
        for profile in ['debug', 'release']:
            command = ['cargo', 'test', '-p', 'engine_render', '--locked', '--offline']
            if profile == 'release':
                command.append('--release')
            command += ['gpu_tests::', '--', '--ignored', '--nocapture', '--test-threads=1']
            start = time.monotonic()
            log = out / f'{profile}.log'
            with log.open('w', encoding='utf-8') as stream:
                result = subprocess.run(command, stdout=stream, stderr=subprocess.STDOUT, timeout=180)
            text = log.read_text(encoding='utf-8')
            harnesses = list((Path('target') / profile / 'deps').glob('engine_render-*.exe'))
            # The exact executable is printed by Cargo; do not guess from latest timestamps.
            used = [p for p in harnesses if str(p) in text]
            row = {'profile': profile, 'command': command, 'exit_code': result.returncode,
                   'elapsed_s': round(time.monotonic() - start, 2), 'log': str(log),
                   'harnesses': {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in used},
                   'markers': [line for line in text.splitlines()
                               if line.startswith(('BC_GPU_', 'MIP_GPU_', 'DDS_GPU_'))]}
            rows.append(row)
            (out / 'results.json').write_text(json.dumps(rows, indent=2), encoding='utf-8')
            assert result.returncode == 0, log
            assert len(used) == 1, ('missing exact Cargo harness', log)
            assert '3 passed; 0 failed' in text and 'BC_GPU_PASS' in text, log
            print(f'{profile}: three explicit headless GPU tests PASS', flush=True)


if __name__ == '__main__':
    main()
