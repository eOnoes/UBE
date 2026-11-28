"""Original synthesized demo assets. Writes source WAVs to a fresh artifact directory."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import wave


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def generate(output, assets, cooker):
    output.mkdir(parents=True, exist_ok=False)
    root = output / 'source'
    root.mkdir()
    for name, seconds in [('audio-lab', 90), ('audio-lab-probe', 1)]:
        with wave.open(str(root / (name + '.wav')), 'wb') as audio:
            audio.setparams((1, 2, 48000, 0, 'NONE', 'not compressed'))
            for second in range(seconds):
                data = bytearray()
                for i in range(48000):
                    t = second + i / 48000
                    if seconds == 90:
                        # Integer cycle counts over 90s, modest amplitude and edge fades.
                        value = 0.06 * math.sin(math.tau * 110 * t) + 0.035 * math.sin(math.tau * (13215 / 90) * t) + 0.025 * math.sin(math.tau * 220 * t)
                        value *= (0.8 + 0.2 * math.sin(math.tau * t / 15)) * min(1, t / 0.1, (seconds - t) / 0.1)
                    else:
                        value = 0.16 * math.sin(math.tau * (660 * t + 220 * t * t)) * math.sin(math.pi * t / 0.35)**2 if t < 0.35 else 0
                    data.extend(struct.pack('<h', round(value * 32767)))
                audio.writeframesraw(data)
    commands = []
    for cmd in [[str(cooker), 'new-meta', '--root', str(root), '--json'], [str(cooker), 'cook', '--root', str(root), '--cache', str(output / 'cache'), '--json', 'audio-lab.wav', '--output', str(output / 'audio-lab.ogg')]]:
        r = subprocess.run(cmd, capture_output=True, text=True, encoding='utf-8', timeout=180)
        commands.append(dict(command=cmd, exit_code=r.returncode, stdout=r.stdout, stderr=r.stderr))
        (output / 'commands.json').write_text(json.dumps(commands, indent=2))
        assert r.returncode == 0, commands[-1]
    target = assets / 'audio'
    receipts = {}
    for source, name in [(output / 'audio-lab.ogg', 'audio-lab.ogg'), (root / 'audio-lab-probe.wav', 'audio-lab-probe.wav')]:
        dest = target / name
        if dest.exists():
            assert sha(dest) == sha(source), 'Existing asset differs: ' + str(dest)
        else:
            shutil.copyfile(source, dest)
        receipts[name] = dict(sha256=sha(dest), bytes=dest.stat().st_size)
    (output / 'assets.json').write_text(json.dumps(dict(original_synthesis=True, music_seconds=90, probe_seconds=1, assets=receipts), indent=2))
    print(json.dumps(receipts, indent=2))


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('output', type=Path)
    p.add_argument('--assets', type=Path, default=Path('assets'))
    p.add_argument('--cooker', type=Path, default=Path('target/release/ube-asset.exe'))
    args = p.parse_args()
    generate(args.output.resolve(), args.assets.resolve(), args.cooker.resolve())
