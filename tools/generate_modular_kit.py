"""Original metre-scale modular content, distributed under UBE's MIT license.

All geometry dimensions are applied to vertices; node transforms contain rotations/
translations only. Regeneration never touches existing .meta identities.
"""
import argparse
import json
import math
from pathlib import Path
import struct

FACES = [((1, 0, 0), [(1, -1, -1), (1, 1, -1), (1, 1, 1), (1, -1, 1)]),
         ((-1, 0, 0), [(-1, -1, 1), (-1, 1, 1), (-1, 1, -1), (-1, -1, -1)]),
         ((0, 1, 0), [(-1, 1, -1), (-1, 1, 1), (1, 1, 1), (1, 1, -1)]),
         ((0, -1, 0), [(-1, -1, 1), (-1, -1, -1), (1, -1, -1), (1, -1, 1)]),
         ((0, 0, 1), [(-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1)]),
         ((0, 0, -1), [(1, -1, -1), (-1, -1, -1), (-1, 1, -1), (1, 1, -1)])]

# Boxes are authored in module-local metres: center, half extents.
MODULES = [
    ('floor', [([0, -.08, 0], [1, .08, 1])], 0),
    ('wall', [([0, 1.6, 0], [1, 1.6, .09])], 1),
    ('door_frame', [([-.8, 1.2, 0], [.2, 1.2, .09]),
                    ([.8, 1.2, 0], [.2, 1.2, .09]), ([0, 2.8, 0], [1, .4, .09])], 1),
    ('window_frame', [([-.8, 1.6, 0], [.2, .8, .09]),
                      ([.8, 1.6, 0], [.2, .8, .09]), ([0, .4, 0], [1, .4, .09]),
                      ([0, 2.8, 0], [1, .4, .09]), ([0, 1.6, .02], [.025, .8, .12])], 1),
    ('window_glass', [([0, 1.6, 0], [.6, .8, .025])], 2),
    ('door_leaf', [([.55, 1.15, 0], [.55, 1.15, .04])], 3),
    ('parapet', [([0, .25, 0], [1, .25, .12])], 0),
]


def transform(position=(0, 0, 0), yaw=0):
    return {'translation': list(position),
            'rotation': [0, math.sin(yaw / 2), 0, math.cos(yaw / 2)], 'scale': 1}


def generate(root):
    binary = bytearray()
    views, accessors, meshes = [], [], []

    def accessor(values, dimensions, kind, component=5126):
        binary.extend(b'\0' * (-len(binary) % 4))
        data = struct.pack('<' + ('f' if component == 5126 else 'H') * len(values), *values)
        views.append({'buffer': 0, 'byteOffset': len(binary), 'byteLength': len(data)})
        binary.extend(data)
        entry = {'bufferView': len(views) - 1, 'componentType': component,
                 'count': len(values) // dimensions, 'type': kind}
        if kind == 'VEC3':
            entry.update(min=[min(values[i::3]) for i in range(3)],
                         max=[max(values[i::3]) for i in range(3)])
        accessors.append(entry)
        return len(accessors) - 1

    for name, boxes, material in MODULES:
        positions, normals, uv, indices = [], [], [], []
        for center, half in boxes:
            for normal, corners in FACES:
                start = len(positions) // 3
                for corner, tex in zip(corners, [(0, 1), (1, 1), (1, 0), (0, 0)]):
                    positions.extend(center[i] + half[i] * corner[i] for i in range(3))
                    normals.extend(normal)
                    uv.extend(tex)
                indices.extend(start + i for i in [0, 1, 2, 0, 2, 3])
        meshes.append({'name': name, 'primitives': [{
            'attributes': {'POSITION': accessor(positions, 3, 'VEC3'),
                           'NORMAL': accessor(normals, 3, 'VEC3'),
                           'TEXCOORD_0': accessor(uv, 2, 'VEC2')},
            'indices': accessor(indices, 1, 'SCALAR', 5123), 'material': material}]})

    nodes = [{'name': 'building', 'children': []}]
    worlds = [([0, 0, 0], 0)]
    instances = []

    def node(name, position, yaw=0, mesh=None, parent=0):
        entry = {'name': name, 'translation': list(position),
                 'rotation': transform(yaw=yaw)['rotation']}
        if mesh is not None:
            entry['mesh'] = mesh
        index = len(nodes)
        nodes.append(entry)
        nodes[parent].setdefault('children', []).append(index)
        parent_position, parent_yaw = worlds[parent]
        c, sn = math.cos(parent_yaw), math.sin(parent_yaw)
        world = [parent_position[0] + c * position[0] + sn * position[2],
                 parent_position[1] + position[1],
                 parent_position[2] - sn * position[0] + c * position[2]]
        worlds.append((world, parent_yaw + yaw))
        if mesh is not None:
            instances.append({'node': index, 'name': name, 'mesh': mesh,
                              'parent': parent, 'position': world, 'yaw': parent_yaw + yaw})
        return index

    for level in range(3):
        for x in [-2, 0, 2]:
            for z in [-2, 0, 2]:
                node(f'floor_{level}_{x}_{z}', [x, level * 3.2, z], mesh=0)
    for level in range(2):
        for side, yaw in [('front', 0), ('right', math.pi / 2),
                          ('back', math.pi), ('left', -math.pi / 2)]:
            for slot in [-2, 0, 2]:
                position = [slot, level * 3.2, 3] if side == 'front' else (
                    [3, level * 3.2, -slot] if side == 'right' else (
                        [-slot, level * 3.2, -3] if side == 'back' else [-3, level * 3.2, slot]))
                door = side == 'front' and slot == level == 0
                mesh = 2 if door else (1 if side == 'back' and slot == 0 else 3)
                parent = node(f'{side}_{level}_{slot}', position, yaw, mesh)
                if door:
                    hinge = node('door_hinge', [-.55, .05, 0], parent=parent)
                    node('door_leaf', [0, 0, 0], mesh=5, parent=hinge)
                elif mesh == 3:
                    node(f'glass_{side}_{level}_{slot}', [0, 0, 0], mesh=4, parent=parent)
                if level == 1:
                    node(f'parapet_{side}_{slot}', [position[0], 6.4, position[2]], yaw, 6)

    doc = {'asset': {'version': '2.0', 'generator': 'UBE original modular kit'},
           'scene': 0, 'scenes': [{'name': 'two_storey_shell', 'nodes': [0]}],
           'nodes': nodes, 'meshes': meshes, 'buffers': [{'byteLength': len(binary)}],
           'bufferViews': views, 'accessors': accessors, 'materials': [
               {'name': 'concrete', 'pbrMetallicRoughness': {'baseColorFactor': [.31, .34, .36, 1], 'metallicFactor': 0, 'roughnessFactor': .9}},
               {'name': 'masonry', 'pbrMetallicRoughness': {'baseColorFactor': [.56, .34, .23, 1], 'metallicFactor': 0, 'roughnessFactor': .85}},
               {'name': 'glass', 'alphaMode': 'BLEND', 'doubleSided': True,
                'pbrMetallicRoughness': {'baseColorFactor': [.18, .48, .61, .45], 'metallicFactor': 0, 'roughnessFactor': .2}},
               {'name': 'door', 'pbrMetallicRoughness': {'baseColorFactor': [.13, .24, .22, 1], 'metallicFactor': .3, 'roughnessFactor': .6}}]}
    encoded = json.dumps(doc, separators=(',', ':')).encode()
    encoded += b' ' * (-len(encoded) % 4)
    binary.extend(b'\0' * (-len(binary) % 4))
    glb = (struct.pack('<III', 0x46546C67, 2, 28 + len(encoded) + len(binary))
           + struct.pack('<II', len(encoded), 0x4E4F534A) + encoded
           + struct.pack('<II', len(binary), 0x004E4942) + binary)
    model_path = root / 'models/ModularBuilding.glb'
    model_path.parent.mkdir(parents=True, exist_ok=True)
    model_path.write_bytes(glb)

    # The same two-metre floor module tiles the visible pavement without scale.
    pavement = dict(doc)
    pavement['meshes'] = [meshes[0]]
    pavement['nodes'] = [{'name': f'pavement_{x}_{z}', 'mesh': 0,
                          'translation': [x, -.16, z]}
                         for x in range(-9, 10, 2) for z in range(-9, 10, 2)]
    pavement['scenes'] = [{'nodes': list(range(100))}]
    pavement_json = json.dumps(pavement, separators=(',', ':')).encode()
    pavement_json += b' ' * (-len(pavement_json) % 4)
    (root / 'models/ModularPavement.glb').write_bytes(
        struct.pack('<III', 0x46546C67, 2, 28 + len(pavement_json) + len(binary))
        + struct.pack('<II', len(pavement_json), 0x4E4F534A) + pavement_json
        + struct.pack('<II', len(binary), 0x004E4942) + binary)

    entities = []
    for offset in [-4, 4]:
        parent = len(entities)
        entities.append({'id': parent, 'parent': None, 'transform': transform([offset, 0, 0]),
                         'model': 'models/ModularBuilding.glb'})
        hinge_id = len(entities)
        entities.append({'id': hinge_id, 'parent': parent, 'transform': transform([-.55, .05, 3]), 'model': None})
        entities.append({'id': len(entities), 'parent': hinge_id, 'transform': transform([.55, 1.15, 0]),
                         'model': None, 'collider': {'half_extents': [.55, 1.15, .04]}})

        def collision(position, half, yaw=0):
            entities.append({'id': len(entities), 'parent': parent,
                             'transform': transform(position, yaw), 'model': None,
                             'collider': {'half_extents': half}})

        for instance in instances:
            if instance['mesh'] == 5:
                continue
            for center, half in MODULES[instance['mesh']][1]:
                c, s = math.cos(instance['yaw']), math.sin(instance['yaw'])
                x, y, z = instance['position']
                collision([x + c * center[0] + s * center[2], y + center[1],
                           z - s * center[0] + c * center[2]], half, instance['yaw'])
    entities.append({'id': len(entities), 'parent': None, 'transform': transform(),
                     'model': 'models/ModularPavement.glb'})
    entities.append({'id': len(entities), 'parent': None, 'transform': transform([0, -.24, 0]),
                     'model': None, 'collider': {'half_extents': [10, .08, 10]}})
    scene = root / 'scenes/modular-kit.scene.json'
    scene.parent.mkdir(parents=True, exist_ok=True)
    scene.write_text(json.dumps({'version': 4, 'entities': entities}, indent=2) + '\n', encoding='utf-8')
    return {'primitive_count': len(meshes), 'node_count': len(nodes),
            'instances_per_building': len(instances), 'scene_entities': len(entities),
            'colliders': sum('collider' in e for e in entities), 'glb_bytes': len(glb)}


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--root', type=Path, default=Path('assets'))
    print(json.dumps(generate(parser.parse_args().root)))
