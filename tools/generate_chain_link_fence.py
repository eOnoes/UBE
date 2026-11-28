"""Generate the original masked chain-link panel used in UBE's dusk lighting study."""
import io
import json
from pathlib import Path
import struct
import subprocess
import tempfile

from PIL import Image, ImageDraw


def fence_texture():
    width, height = 384, 256
    image = Image.new("RGBA", (width, height), (120, 121, 109, 0))
    draw = ImageDraw.Draw(image)
    for x in range(-height, width + height, 32):
        for direction, color in [(1, (143, 138, 121)), (-1, (93, 99, 94))]:
            draw.line((x, 0, x + direction * height, height), fill=(*color, 255), width=3)
    for x in [0, width - 7]:
        draw.rectangle((x, 0, x + 6, height - 1), fill=(91, 97, 94, 255))
        draw.line((x + 2, 0, x + 2, height - 1), fill=(146, 151, 144, 255))
    for y in [0, height - 5]:
        draw.rectangle((0, y, width - 1, y + 4), fill=(113, 110, 98, 255))
    png = io.BytesIO()
    image.save(png, format="PNG")
    return png.getvalue()


def build():
    png = fence_texture()
    with tempfile.TemporaryDirectory(prefix="ube-fence-") as folder:
        root = Path(folder)
        (root / "fence.png").write_bytes(png)
        dds_file = root / "fence.dds"
        subprocess.run(
            ["cargo", "run", "--quiet", "--locked", "-p", "ube-asset", "--", "cook-texture",
             "--root", str(root), "--format", "rgba8", "--space", "srgb",
             "--output", str(dds_file), "fence.png"],
            cwd=Path(__file__).resolve().parents[1], check=True,
        )
        dds = dds_file.read_bytes()
    positions = [-1.25, -0.9, 0, 1.25, -0.9, 0, 1.25, 0.9, 0, -1.25, 0.9, 0]
    chunks = [struct.pack("<12f", *positions), struct.pack("<12f", *([0, 0, 1] * 4)),
              struct.pack("<8f", 0, 1, 1, 1, 1, 0, 0, 0), struct.pack("<6H", 0, 1, 2, 0, 2, 3),
              png, dds]
    payload, views = bytearray(), []
    for chunk in chunks:
        payload.extend(bytes(-len(payload) % 4))
        views.append(dict(buffer=0, byteOffset=len(payload), byteLength=len(chunk)))
        payload.extend(chunk)
    accessors = [dict(bufferView=i, componentType=5126, count=4, type=t)
                 for i, t in enumerate(["VEC3", "VEC3", "VEC2"])]
    accessors[0].update(min=[-1.25, -0.9, 0], max=[1.25, 0.9, 0])
    accessors.append(dict(bufferView=3, componentType=5123, count=6, type="SCALAR"))
    pbr = dict(baseColorTexture=dict(index=0), metallicFactor=0.55, roughnessFactor=0.58)
    doc = dict(asset=dict(version="2.0", generator="UBE lighting study"), scene=0,
               scenes=[dict(nodes=[0])], nodes=[dict(name="Chain-link panel", mesh=0)],
               meshes=[dict(primitives=[dict(attributes=dict(POSITION=0, NORMAL=1, TEXCOORD_0=2),
                                             indices=3, material=0)])],
               materials=[dict(name="Galvanized wire", alphaMode="MASK", alphaCutoff=0.5,
                               doubleSided=True, pbrMetallicRoughness=pbr)],
               extensionsUsed=["MSFT_texture_dds"],
               textures=[dict(source=0, extensions={"MSFT_texture_dds": {"source": 1}})],
               images=[dict(bufferView=4, mimeType="image/png"),
                       dict(bufferView=5, mimeType="image/vnd-ms.dds")],
               buffers=[dict(byteLength=len(payload))], bufferViews=views, accessors=accessors)
    header = json.dumps(doc, separators=(",", ":")).encode()
    header += b" " * (-len(header) % 4)
    payload.extend(bytes(-len(payload) % 4))
    return (struct.pack("<4sII", b"glTF", 2, 28 + len(header) + len(payload))
            + struct.pack("<I4s", len(header), b"JSON") + header
            + struct.pack("<I4s", len(payload), b"BIN\0") + payload)


if __name__ == "__main__":
    path = Path(__file__).resolve().parents[1] / "assets/models/ChainLinkFence.glb"
    path.write_bytes(build())
