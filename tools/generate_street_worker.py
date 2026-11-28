"""Bake five in-place clips onto the pinned Quaternius Worker. Requires numpy and scipy."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import struct

import numpy as np
from scipy.spatial.transform import Rotation


SOURCE_SHA = "1c07d49d6ef060fb3d69897d91334093d389f0e729a874d7647fdb6b59f92127"
# Half the ankle's travel in metres, planted fraction, reference motor speed.
GAITS = {"Walk": (0.46, 0.56, 3.0), "Run": (0.52, 0.42, 5.1)}
CLIPS = {"Idle": 2.4, **{name: 2 * reach / (stance * speed)
                          for name, (reach, stance, speed) in GAITS.items()},
         "Attack": 0.75, "Death": 1.2}


def turn(axis, degrees):
    return Rotation.from_euler(axis, degrees, degrees=True)


def keyed(phase, keys):
    return np.interp(phase, [k[0] for k in keys], [k[1] for k in keys])


def posture(clip, phase):
    """Specify local joint changes in the model's upright bind frame (+Z forward)."""
    cycle = math.tau * phase
    gait = clip in ("Walk", "Run")
    running = clip == "Run"
    breath = math.sin(cycle)
    bob = (0.055 if running else 0.043) * -math.cos(2 * cycle) if gait else 0
    sink = (-0.135 if running else -0.105) + bob if gait else -0.02 + 0.007 * breath
    strike = keyed(phase, [(0, 0), (.3, -.45), (.48, 1), (.62, .85), (1, 0)]) if clip == "Attack" else 0
    fall = keyed(phase, [(0, 0), (.14, .02), (.40, .25), (.78, 1), (.86, .96), (1, 1)]) if clip == "Death" else 0
    if clip in ("Death", "Attack"):
        sink = -0.02 - 0.73 * fall - .05 * abs(strike)
    turns = {
        "Hips": turn("x", -87 * fall),
        "Torso": turn("y", (7 * breath if gait else 0) - 27 * strike) * turn("x", (12 if running else 2) + 7 * strike),
        "Head": turn("y", (3 if gait else 6) * breath) * turn("x", (-8 if running else -2) + 12 * fall),
    }
    for side, sign in [("L", 1), ("R", -1)]:
        p = (phase + (0 if sign == 1 else 0.5)) % 1
        stride, stance, _ = GAITS[clip] if gait else (0, 0.56, 0)
        if p < stance:
            z, lift = stride * (1 - 2 * p / stance), 0
        else:
            t = (p - stance) / (1 - stance)
            z = stride * (2 * t * t * (3 - 2 * t) - 1)
            lift = (0.23 if running else 0.12) * math.sin(math.pi * t) ** 2 if gait else 0
        # Solve thigh/shin angles to hold each sole level through its support interval.
        thigh, shin = 0.433, 0.511
        down = 0.941 + (sink if not fall else -0.02) - lift
        forward = 0.017 + z
        reach = min(math.hypot(forward, down), thigh + shin - 1e-6)
        upper = math.atan2(forward, down) + math.acos(np.clip((thigh**2 + reach**2 - shin**2) / (2 * thigh * reach), -1, 1))
        lower = math.atan2(forward - thigh * math.sin(upper), down - thigh * math.cos(upper))
        upper_delta = 5.56 - math.degrees(upper)
        lower_delta = -2.81 - math.degrees(lower)
        turns["UpperLeg." + side] = turn("x", upper_delta + (12 + sign * 8) * fall)
        turns["LowerLeg." + side] = turn("x", lower_delta - upper_delta)
        turns["Foot." + side] = turn("x", -lower_delta)
        swing = (34 if running else 22) * math.cos(math.tau * p) if gait else 0
        punch = strike if side == "R" else -0.25 * strike
        turns["UpperArm." + side] = turn("x", swing - 75 * punch) * turn("z", -sign * (77 - 36 * fall))
        turns["LowerArm." + side] = turn("y", -sign * ((58 if running else 15) + abs(swing) * 0.25 - 12 * punch))
    return turns, np.array([0, sink, -0.18 * fall])


def floor_sampler(doc, binary):
    """Measure the lowest deformed vertex so the baked fall lands on the floor."""
    def read(index, dtype, width):
        entry = doc["accessors"][index]
        view = doc["bufferViews"][entry["bufferView"]]
        offset = view.get("byteOffset", 0) + entry.get("byteOffset", 0)
        return np.frombuffer(binary, dtype, entry["count"] * width, offset).reshape(-1, width)

    parts = []
    for node in doc["nodes"]:
        if "skin" not in node:
            continue
        skin = doc["skins"][node["skin"]]
        inverse = read(skin["inverseBindMatrices"], "<f4", 16).reshape(-1, 4, 4).transpose(0, 2, 1)
        for primitive in doc["meshes"][node["mesh"]]["primitives"]:
            attr = primitive["attributes"]
            xyz = read(attr["POSITION"], "<f4", 3)
            points = np.column_stack((xyz, np.ones(len(xyz))))
            joints = read(attr["JOINTS_0"], "<u2", 4)
            weights = read(attr["WEIGHTS_0"], "<f4", 4)
            local_points = np.einsum("vsij,vj->vsi", inverse[joints], points)
            parts.append((np.asarray(skin["joints"])[joints], local_points * weights[:, :, None]))

    nodes = doc["nodes"]
    parents = {child: i for i, node in enumerate(nodes) for child in node.get("children", [])}
    def minimum(translations, rotations):
        matrices = np.empty((len(nodes), 4, 4))
        for i, node in enumerate(nodes):  # Parents precede children in this pinned asset.
            local = np.eye(4)
            local[:3, :3] = rotations[i].as_matrix() @ np.diag(node["scale"])
            local[:3, 3] = translations[i]
            matrices[i] = matrices[parents[i]] @ local if i in parents else local
        return min(np.einsum("vsi,vsi->v", matrices[joints, 1, :], points).min()
                   for joints, points in parts)
    return minimum


def bake_import_scale(doc, binary):
    """Move the pinned export's 100x scale into mesh, skeleton and bind coordinates."""
    root, = doc["scenes"][doc.get("scene", 0)]["nodes"]
    parts = doc["nodes"][root]["children"]
    for index in parts:
        node = doc["nodes"][index]
        if node["scale"] != [100, 100, 100]:
            raise ValueError("Unexpected unit convention in the worker export")
        node["scale"] = [1.0, 1.0, 1.0]
    # Siblings directly under the scene root keep their original translations.
    # Translations deeper in the skeleton were authored in the scaled units.
    pending = [child for i in parts for child in doc["nodes"][i].get("children", [])]
    while pending:
        node = doc["nodes"][pending.pop()]
        node["translation"] = [v * 100 for v in node["translation"]]
        pending.extend(node.get("children", []))

    def floats(index, width):
        acc = doc["accessors"][index]
        view = doc["bufferViews"][acc["bufferView"]]
        offset = view.get("byteOffset", 0) + acc.get("byteOffset", 0)
        return np.ndarray((acc["count"], width), dtype="<f4", buffer=binary, offset=offset,
                          strides=(view.get("byteStride", width * 4), 4))

    positions = {p["attributes"]["POSITION"] for m in doc["meshes"] for p in m["primitives"]}
    for index in positions:
        xyz = floats(index, 3)
        xyz *= 100
        doc["accessors"][index].update(min=xyz.min(axis=0).tolist(), max=xyz.max(axis=0).tolist())
    for index in {skin["inverseBindMatrices"] for skin in doc["skins"]}:
        # Both the mesh and joint spaces change units. Only the translation
        # column of each column-major inverse bind matrix changes under S M S^-1.
        floats(index, 16)[:, 12:15] *= 100


def bake(source, destination):
    raw = source.read_bytes()
    if hashlib.sha256(raw).hexdigest() != SOURCE_SHA:
        raise ValueError("Expected the Worker.glb revision recorded in StreetWorker.SOURCE.md")
    size = struct.unpack_from("<I", raw, 12)[0]
    doc = json.loads(raw[20:20 + size])
    binary = bytearray(raw[28 + size:28 + size + doc["buffers"][0]["byteLength"]])
    bake_import_scale(doc, binary)
    nodes = doc["nodes"]
    indices = {n["name"]: i for i, n in enumerate(nodes)}
    local = [Rotation.from_quat(n.get("rotation", [0, 0, 0, 1])) for n in nodes]
    world = {}
    parent_matrix = {}

    def visit(i, rotation, basis):
        world[i] = rotation * local[i]
        parent_matrix[i] = basis
        basis = basis @ local[i].as_matrix() @ np.diag(nodes[i].get("scale", [1, 1, 1]))
        for child in nodes[i].get("children", []):
            visit(child, world[i], basis)

    for root in doc["scenes"][doc.get("scene", 0)]["nodes"]:
        visit(root, Rotation.identity(), np.eye(3))

    def accessor(values, kind):
        values = np.asarray(values, dtype="<f4")
        binary.extend(bytes(-len(binary) % 4))
        offset = len(binary)
        binary.extend(values.tobytes())
        view = len(doc["bufferViews"])
        doc["bufferViews"].append({"buffer": 0, "byteOffset": offset, "byteLength": values.nbytes})
        entry = {"bufferView": view, "componentType": 5126, "count": len(values), "type": kind}
        if kind == "SCALAR":
            entry.update(min=[float(values[0])], max=[float(values[-1])])
        doc["accessors"].append(entry)
        return len(doc["accessors"]) - 1

    hips = indices["Hips"]
    minimum = floor_sampler(doc, binary)
    rest_position = np.array([n["translation"] for n in nodes])
    doc["animations"] = []
    for name, duration in CLIPS.items():
        times = np.linspace(0, duration, 33)
        timeline = accessor(times, "SCALAR")
        tracks = {}
        for time in times:
            turns, offset = posture(name, time / duration)
            rotations = local.copy()
            for joint, change in turns.items():
                i = indices[joint]
                samples = tracks.setdefault((i, "rotation"), [])
                rotations[i] = local[i] * world[i].inv() * change * world[i]
                quat = rotations[i].as_quat()
                if samples and np.dot(quat, samples[-1]) < 0:
                    quat = -quat
                samples.append(quat)
            positions = rest_position.copy()
            positions[hips] += np.linalg.solve(parent_matrix[hips], offset)
            floor = minimum(positions, rotations)
            positions[hips] += np.linalg.solve(parent_matrix[hips], [0, -floor, 0])
            tracks.setdefault((hips, "translation"), []).append(positions[hips])
        samplers, channels = [], []
        for (joint, path), values in tracks.items():
            output = accessor(values, "VEC4" if path == "rotation" else "VEC3")
            channels.append({"sampler": len(samplers), "target": {"node": joint, "path": path}})
            samplers.append({"input": timeline, "output": output, "interpolation": "LINEAR"})
        doc["animations"].append({"name": name, "samplers": samplers, "channels": channels})

    doc["buffers"][0]["byteLength"] = len(binary)
    metadata = json.dumps(doc, separators=(",", ":")).encode()
    metadata += b" " * (-len(metadata) % 4)
    binary.extend(bytes(-len(binary) % 4))
    destination.write_bytes(struct.pack("<4sII", b"glTF", 2, 28 + len(metadata) + len(binary))
                            + struct.pack("<I4s", len(metadata), b"JSON") + metadata
                            + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    bake(args.source, args.destination)
