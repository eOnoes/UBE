"""Generate a graph fixture from the attributed Khronos BoxTextured sample.
The generated derivative remains under ignored assets/test/generated; source provenance stays in assets/models/BoxTextured.SOURCE.md.
"""
import copy
import json
import math
import struct
from pathlib import Path


def generate(repo: Path) -> Path:
    sample = (repo / 'assets/models/BoxTextured.glb').read_bytes()
    length = struct.unpack_from('<I', sample, 12)[0]
    document = json.loads(sample[20:20 + length])
    start = 20 + length
    count = struct.unpack_from('<I', sample, start)[0]
    binary = sample[start + 8:start + 8 + count]
    primitive = document['meshes'][0]['primitives'][0]
    document['meshes'][0]['primitives'].append(copy.deepcopy(primitive))
    unused = copy.deepcopy(primitive)
    unused['mode'] = 0
    document['meshes'].append({'primitives': [unused]})
    document['nodes'] = [
        {'name': 'Root', 'scale': [2., .65, .75], 'children': [1, 2, 3]},
        {'name': 'Left', 'mesh': 0, 'translation': [-1.1, 0, 0], 'rotation': [0, math.sin(.4), 0, math.cos(.4)], 'scale': [.65, 1., .65]},
        {'name': 'Mirror', 'mesh': 0, 'translation': [0, 0, 0], 'rotation': [0, math.sin(.4), 0, math.cos(.4)], 'scale': [-.65, 1., .65]},
        {'name': 'Shear', 'mesh': 0, 'matrix': [.6, 0, 0, 0, .35, 1., 0, 0, .2, 0, .6, 0, 1.1, 0, 0, 1]},
        {'name': 'Unused', 'mesh': 1}]
    document['scenes'] = [{'nodes': [4]}, {'nodes': [0]}]
    document['scene'] = 1
    document['images'].append({'uri': 'unused-missing.png'})
    document['buffers'].append({'uri': 'unused-missing.bin', 'byteLength': 4})
    encoded = json.dumps(document, separators=(',', ':')).encode()
    encoded += b' ' * (-len(encoded) % 4)
    binary += b'\0' * (-len(binary) % 4)
    target = repo / 'assets/test/generated/graph.glb'
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(struct.pack('<III', 0x46546c67, 2, 28 + len(encoded) + len(binary)) + struct.pack('<II', len(encoded), 0x4e4f534a) + encoded + struct.pack('<II', len(binary), 0x004e4942) + binary)
    return target


if __name__ == '__main__':
    print(generate(Path(__file__).resolve().parent.parent))
