"""Generate UBE's original glTF metallic/roughness reference chart (MIT)."""
import json
import math
from pathlib import Path
import struct


def chart_maps(binary, views):
    """Embed a packed R/G/B occlusion, roughness and metal texture plus a tangent-space normal map."""
    from io import BytesIO
    from PIL import Image
    size = 128
    orm, normal = Image.new("RGB", (size, size)), Image.new("RGB", (size, size))
    for y in range(size):
        for x in range(size):
            u, v = (x + 0.5) / size, (y + 0.5) / size
            # Periodic grooves and alternating strips of exposed metal.
            phase = math.tau * (4 * u + 2 * v)
            groove = (1 + math.cos(phase)) / 2
            edge = math.sin(phase)
            orm.putpixel((x, y), (round(255 * (1 - groove ** 8)),
                                 round(255 * (0.12 + 0.87 * groove)), 240 if edge > 0 else 8))
            nx, ny = 0.72 * edge, 0.36 * edge
            nz = math.sqrt(1 - nx * nx - ny * ny)
            normal.putpixel((x, y), tuple(round(127.5 * (1 + c)) for c in (nx, ny, nz)))
    images = []
    for bitmap in [orm, normal]:
        encoded = BytesIO()
        bitmap.save(encoded, format="PNG")
        data = encoded.getvalue()
        binary.extend(bytes(-len(binary) % 4))
        views.append(dict(buffer=0, byteOffset=len(binary), byteLength=len(data)))
        binary.extend(data)
        images.append(dict(bufferView=len(views) - 1, mimeType="image/png"))
    return images


def build_chart(mapped=False):
    rings, slices = 32, 64
    normals, positions, uv, tangents, indices = [], [], [], [], []
    for row in range(rings + 1):
        lat = math.pi * row / rings
        for column in range(slices + 1):
            lon = math.tau * column / slices
            n = (math.sin(lat) * math.cos(lon), math.cos(lat), math.sin(lat) * math.sin(lon))
            normals.append(n)
            positions.append(tuple(0.52 * v for v in n))
            uv.append((column / slices, row / rings))
            tangents.append((-math.sin(lon), 0, math.cos(lon), 1))
            if row < rings and column < slices:
                a = row * (slices + 1) + column
                b = a + slices + 1
                if row > 0:
                    indices.extend((a, a + 1, b))
                if row + 1 < rings:
                    indices.extend((a + 1, b + 1, b))

    binary = bytearray()
    views, accessors = [], []

    def add(values, shape, fmt, component):
        while len(binary) % 4:
            binary.append(0)
        start = len(binary)
        pack = struct.Struct("<" + fmt).pack
        for value in values:
            binary.extend(pack(*value))
        views.append(dict(buffer=0, byteOffset=start, byteLength=len(binary) - start))
        accessors.append(dict(bufferView=len(views) - 1, componentType=component,
                              count=len(values), type=shape))
        return len(accessors) - 1

    attributes = {"POSITION": add(positions, "VEC3", "3f", 5126),
                  "NORMAL": add(normals, "VEC3", "3f", 5126),
                  "TEXCOORD_0": add(uv, "VEC2", "2f", 5126),
                  "TANGENT": add(tangents, "VEC4", "4f", 5126)}
    accessors[0].update(min=[-0.52] * 3, max=[0.52] * 3)
    index = add([(i,) for i in indices], "SCALAR", "H", 5123)
    if mapped:
        # Rotate UV1 so an incorrect choice of normal-map UVs or tangents is visible.
        attributes["TEXCOORD_1"] = add([(v, 1 - u) for u, v in uv], "VEC2", "2f", 5126)
        images = chart_maps(binary, views)
    materials, meshes, nodes = [], [], []
    for metal, row_name, height in [(0, "Paint", 1.95), (1, "Metal", 0.7)]:
        for col, rough in enumerate([0.12, 0.26, 0.44, 0.68, 1.0]):
            name = f"{row_name} roughness {rough}"
            material = dict(baseColorFactor=[0.72, 0.28, 0.11, 1],
                            metallicFactor=metal, roughnessFactor=rough)
            entry = dict(name=name, pbrMetallicRoughness=material)
            if mapped:
                entry["name"] = ("Mapped " if metal else "Control ") + [
                    "roughness and metal", "normal UV0", "normal UV1", "occlusion", "all maps"][col]
                material.update(metallicFactor=1 if col in (0, 4) else 0, roughnessFactor=1 if col in (0, 4) else 0.42)
                if metal:
                    if col in (0, 4):
                        material["metallicRoughnessTexture"] = dict(index=0)
                    if col in (1, 2, 4):
                        entry["normalTexture"] = dict(index=1, texCoord=int(col == 2), scale=1.0)
                    if col in (3, 4):
                        entry["occlusionTexture"] = dict(index=0, strength=1.0)
            materials.append(entry)
            meshes.append(dict(name=name, primitives=[
                dict(attributes=attributes, indices=index, material=len(materials) - 1)]))
            nodes.append(dict(name=name, mesh=len(meshes) - 1, translation=[(col - 2) * 1.25, height, 0]))
    doc = dict(asset=dict(version="2.0", generator="UBE material study"), scene=0,
               scenes=[dict(nodes=list(range(len(nodes))))], nodes=nodes, meshes=meshes,
               buffers=[dict(byteLength=len(binary))], bufferViews=views, accessors=accessors,
               materials=materials)
    if mapped:
        doc.update(images=images, textures=[dict(source=i) for i in range(len(images))])
    header = json.dumps(doc, separators=(",", ":")).encode("utf-8")
    header += b" " * (-len(header) % 4)
    binary += bytes(-len(binary) % 4)
    return (struct.pack("<4sII", b"glTF", 2, 28 + len(header) + len(binary))
            + struct.pack("<I4s", len(header), b"JSON") + header
            + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


if __name__ == "__main__":
    path = Path(__file__).resolve().parents[1] / "assets/models/MaterialSpheres.glb"
    path.write_bytes(build_chart())
    path.with_name("MaterialMaps.glb").write_bytes(build_chart(mapped=True))
