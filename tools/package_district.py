"""Build the Windows district benchmark and its portable reference-PC ZIP."""
import argparse
import hashlib
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile

if __package__:
    from .native_district import compile_driver
    from .package import ENGINE, build, dependency_notices
else:
    from native_district import compile_driver
    from package import ENGINE, build, dependency_notices


# Official Windows x64 embeddable archive from the CPython 3.14.10 release.
PYTHON_EMBED_SHA256 = "90905e64a840557d8c1bc4f5b74db3d7ee85e3ffb217611cac1c7813acea4159"


def assemble(output, python_embed=None):
    if os.name != "nt":
        raise ValueError("build the district benchmark on a Windows x64 build host")
    output = output.absolute()
    if os.path.lexists(output):
        raise FileExistsError(f"destination already exists: {output}")

    runtime = None
    if python_embed is not None:
        runtime = python_embed.read_bytes()
        if hashlib.sha256(runtime).hexdigest() != PYTHON_EMBED_SHA256:
            raise ValueError("expected the official CPython 3.14.10 x64 embeddable ZIP")

    manifest = ENGINE / "examples/street/Cargo.toml"
    features = ["--features", "playtest-headless"]
    executable = build(manifest, "engine-street", "engine-neighborhood-check", features)
    assets = ENGINE / "assets"
    templates = ENGINE / "tools/district_reference"
    files = {
        "UBE District Benchmark.exe": executable,
        "LICENSE": ENGINE / "LICENSE",
        "Run District Check.cmd": templates / "Run District Check.cmd",
        "README.md": templates / "README.md",
        "ASSET_NOTICES/OFL.txt": assets / "fonts/OFL.txt",
    }
    for name in ("benchmark.py", "native_district.py", "district_soak.py", "NativeDistrictWindow.cs"):
        files[f"tools/{name}"] = ENGINE / "tools" / name
    inputs = [Path("fonts/IBMPlexMono-Regular.ttf")]
    for model in ("BoxTextured", "ModularBuilding", "StreetWorker"):
        inputs.append(Path("models") / f"{model}.glb")
        files[f"ASSET_NOTICES/{model}.SOURCE.md"] = assets / "models" / f"{model}.SOURCE.md"
    for asset in inputs:
        for suffix in ("", ".meta"):
            name = asset.as_posix() + suffix
            files[f"assets/{name}"] = assets / name

    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix=".ube-district-") as temporary:
        stage = Path(temporary)
        notices = stage / "THIRD_PARTY_NOTICES.html"
        dependency_notices(manifest, features, notices)
        files[notices.name] = notices
        driver = stage / "NativeDistrictWindow.exe"
        compile_driver(ENGINE, driver)
        files[f"tools/{driver.name}"] = driver
        archive = stage / "district.zip"
        with ZipFile(archive, "x", ZIP_DEFLATED) as bundle:
            for name, source in sorted(files.items()):
                bundle.write(source, f"UBE District Reference/{name}")
            if runtime is not None:
                with ZipFile(io.BytesIO(runtime)) as python_files:
                    for name in python_files.namelist():
                        bundle.writestr(f"UBE District Reference/runtime/{name}", python_files.read(name))
        # Windows refuses replacement if another builder has published the same name.
        archive.rename(output)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ENGINE / "dist/UBE-District-Reference.zip")
    parser.add_argument("--python-embed", type=Path, metavar="ZIP",
                        help="Include the official CPython 3.14.10 Windows x64 embeddable ZIP for offline PCs")
    args = parser.parse_args()
    try:
        print(assemble(args.output, args.python_embed))
    except subprocess.CalledProcessError as error:
        if error.stdout:
            print(error.stdout, file=sys.stderr)
        parser.exit(1, f"benchmark packaging command failed ({error.returncode}): {error.cmd}\n")
    except (OSError, RuntimeError, ValueError) as error:
        parser.exit(1, f"benchmark packaging failed: {error}\n")


if __name__ == "__main__":
    main()
