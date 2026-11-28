"""Build a relocatable Windows game directory from a locked Cargo game and UBE assets."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile

ENGINE = Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"


def run(args, cwd):
    return subprocess.run(args, cwd=cwd, check=True, text=True, encoding="utf-8",
                          errors="replace", stdout=subprocess.PIPE).stdout


def package_name(value):
    reserved = {"CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"}
    reserved.update(f"{prefix}{i}" for prefix in ("COM", "LPT") for i in range(1, 10))
    if (not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9 ._-]{0,95}", value)
            or value.endswith((" ", ".")) or value.partition(".")[0].upper() in reserved):
        raise ValueError(f"invalid Windows game name: {value!r}")
    return value


def metadata(manifest):
    return json.loads(run(["cargo", "metadata", "--no-deps", "--frozen", "--format-version", "1",
                           "--manifest-path", manifest], manifest.parent))


def game_target(manifest, name, binary):
    meta = metadata(manifest)
    packages = [p for p in meta["packages"] if
                (p["name"] == name if name else Path(p["manifest_path"]).resolve() == manifest)]
    if len(packages) != 1:
        raise ValueError("select a workspace game with --package or pass its Cargo.toml with --manifest")
    pkg = packages[0]
    candidates = [t["name"] for t in pkg["targets"] if "bin" in t["kind"]]
    target = binary or pkg.get("default_run") or (candidates[0] if len(candidates) == 1 else pkg["name"])
    if target not in candidates:
        raise ValueError(f"select --bin from {candidates}")
    return pkg, target, Path(meta["workspace_root"])


def build(manifest, package, binary, features, *, standalone=False):
    command = ["cargo", "build", "--release", "--frozen", "--target", TARGET,
               "--manifest-path", manifest, "-p", package, "--bin", binary,
               "--message-format=json-render-diagnostics", *features]
    if standalone:
        command.extend(["--config", 'target.x86_64-pc-windows-msvc.rustflags=["-C","target-feature=+crt-static"]'])
    artifacts = [json.loads(line) for line in run(command, manifest.parent).splitlines()]
    paths = [Path(row["executable"]) for row in artifacts
             if row.get("reason") == "compiler-artifact" and row.get("executable")
             and row["target"]["name"] == binary and "bin" in row["target"]["kind"]]
    if len(paths) != 1 or not paths[0].is_file():
        raise ValueError(f"Cargo did not report a single executable for {binary}")
    return paths[0]


def dependency_notices(manifest, features, destination):
    run(["cargo", "about", "generate", "--manifest-path", manifest, "--frozen",
         "--target", TARGET, "--config", ENGINE / "about.toml", *features,
         "--output-file", destination, ENGINE / "tools/third_party_notices.hbs"], manifest.parent)


def is_asset_notice(relative):
    name = relative.name.lower()
    if "licenses" in (part.lower() for part in relative.parts[:-1]) or name.endswith(".source.md"):
        return True
    if name.partition(".")[0] in {"copying", "license", "notice", "ofl", "credits"}:
        return True
    # Vendor packs often qualify the license by name, such as LICENSE-APACHE-2.0.
    # A mesh such as license-plate.glb is still an ordinary game asset.
    extension = relative.suffix.lower()
    if extension not in {"", ".md", ".txt", ".rst", ".html", ".pdf"} and not extension[1:].isdigit():
        return False
    label = re.split(r"[. _-]", name, maxsplit=1)[0]
    return label in {"license", "licence", "copying", "notice", "ofl", "credits", "authors",
                     "copyright", "attribution", "attributions", "acknowledgments", "acknowledgements"}


def asset_notices(assets, distribution):
    for folder, dirs, files in os.walk(assets):
        root = Path(folder)
        for directory in dirs:
            candidate = root / directory
            if candidate.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                raise ValueError(f"linked asset directory: {candidate}")
        for name in files:
            source = root / name
            relative = source.relative_to(assets)
            if not is_asset_notice(relative):
                continue
            if source.is_symlink() or not source.is_file():
                raise ValueError(f"invalid asset notice: {source}")
            dest = distribution / "ASSET_NOTICES" / relative
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, dest)


def asset_list_files(root, listing):
    """Expand explicit files, their companions, and directory entries ending in /."""
    names = ["budgets.toml"]
    names.extend(line.strip() for line in listing.read_text(encoding="utf-8-sig").splitlines()
                 if line.strip() and not line.lstrip().startswith("#"))
    for name in dict.fromkeys(names):
        relative = Path(name)
        if not relative.parts or relative.anchor or ".." in relative.parts or ":" in name:
            raise ValueError(f"invalid asset-list path: {name}")
        source = root / relative
        if name.endswith(("/", "\\")):
            if not source.resolve(strict=True).is_relative_to(root) or not source.is_dir():
                raise ValueError(f"expected an asset directory: {name}")
            pending = [source]
            while pending:
                folder = pending.pop()
                if folder.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                    raise ValueError(f"linked asset directory: {folder}")
                for entry in folder.iterdir():
                    if entry.is_dir():
                        pending.append(entry)
                    else:
                        yield entry
            continue
        yield source
        companions = [Path(str(source) + ".meta")]
        if (relative != Path("budgets.toml") and relative.suffix.lower() != ".meta"
                and not is_asset_notice(relative)):
            companions.append(source.with_suffix(".SOURCE.md"))
        yield from (path for path in companions if path.exists())


def select_assets(root, listing, selected):
    """Stage selected files at their original asset-root-relative paths."""
    selected.mkdir()
    for original in asset_list_files(root, listing):
        if not original.resolve(strict=True).is_relative_to(root) or not original.is_file():
            raise ValueError(f"asset-list entry outside source directory or not a file: {original}")
        destination = selected / original.relative_to(root)
        if not destination.exists():
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(original, destination)
    return selected


def assemble(args):
    if os.name != "nt":
        raise ValueError("run the Windows packager on a Windows x64 build host")
    manifest = args.manifest.resolve(strict=True)
    pkg, binary, workspace = game_target(manifest, args.package, args.bin)
    game_manifest = Path(pkg["manifest_path"])
    # The built-in examples share the engine workspace's assets and dist.
    # Independent game packages own their inputs and portable distributions.
    game_root = ENGINE if workspace.resolve() == ENGINE else game_manifest.parent
    assets = (args.assets or game_root / "assets").resolve(strict=True)
    if not assets.is_dir():
        raise ValueError("--assets must be a loose asset directory")
    name = package_name(args.name or binary)
    dist = (args.dist or game_root / "dist").resolve()
    destination = dist / name
    if dist.is_relative_to(assets):
        raise ValueError("choose a distribution folder outside the source assets")
    if os.path.lexists(destination):
        raise ValueError(f"destination already exists: {destination}")
    local_license = game_manifest.parent / "LICENSE"
    default_license = local_license if local_license.is_file() else workspace / "LICENSE"
    license_path = args.license or pkg.get("license_file") or default_license
    license_path = (game_manifest.parent / license_path).resolve(strict=True)
    features = ["--features", args.features] if args.features else []
    exe = build(game_manifest, pkg["name"], binary, features, standalone=True)
    asset_tool = args.asset_tool.resolve(strict=True) if args.asset_tool else build(
        ENGINE / "crates/ube_asset/Cargo.toml", "ube-asset", "ube-asset", [])
    dist.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".ube-package-", dir=dist) as temporary:
        stage = Path(temporary) / "game"
        stage.mkdir()
        shutil.copyfile(exe, stage / (name + ".exe"))
        pack = stage / "assets.pak"
        source = select_assets(assets, args.asset_list, Path(temporary) / "source") if args.asset_list else assets
        run([asset_tool, "pack", "--json", "--root", source, "--output", pack, "--cache",
             Path(temporary) / "cache"], ENGINE)
        run([asset_tool, "check-pack", pack], ENGINE)
        dependency_notices(game_manifest, features, stage / "THIRD_PARTY_NOTICES.html")
        shutil.copyfile(license_path, stage / "LICENSE")
        engine_license = ENGINE / "LICENSE"
        if license_path.read_bytes() != engine_license.read_bytes():
            shutil.copyfile(engine_license, stage / "UBE-LICENSE")
        asset_notices(source, stage)
        version = {"game": name, "package": pkg["name"], "version": pkg["version"],
                   "binary": binary, "target": TARGET, "features": args.features.split(",") if args.features else []}
        (stage / "version.json").write_text(json.dumps(version, indent=2) + chr(10), encoding="utf-8")
        # Windows rename refuses to replace a concurrently published destination.
        stage.rename(destination)
    return destination


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, default=ENGINE / "Cargo.toml")
    parser.add_argument("--package", help="Cargo game package")
    parser.add_argument("--bin", help="game binary target")
    parser.add_argument("--name", help="distribution directory and executable name")
    parser.add_argument("--assets", type=Path, help="loose assets, defaults to the game's assets directory")
    parser.add_argument("--asset-list", type=Path, help="one asset-relative file or folder/ per line; files include adjacent .meta and same-stem .SOURCE.md")
    parser.add_argument("--dist", type=Path, help="output parent, defaults to the game's dist directory")
    parser.add_argument("--license", type=Path, help="game license, relative to its manifest or absolute")
    parser.add_argument("--features", default="", help="comma-separated Cargo features")
    parser.add_argument("--asset-tool", type=Path, help="game-registry-aware replacement for ube-asset pack/check-pack")
    args = parser.parse_args()
    try:
        print(assemble(args))
    except subprocess.CalledProcessError as error:
        if error.stdout:
            print(error.stdout, file=sys.stderr)
        parser.exit(1, f"packaging command failed ({error.returncode}): {error.cmd}\n")
    except (OSError, ValueError) as error:
        parser.exit(1, f"packaging failed: {error}\n")


if __name__ == "__main__":
    main()
