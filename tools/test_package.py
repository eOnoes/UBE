"""Fast package input/output isolation checks. No compiler or renderer required."""
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

if __package__:
    from . import package
else:
    import package


@unittest.skipUnless(package.os.name == "nt", "Windows portable packaging")
class PackageNotices(unittest.TestCase):
    def test_directory_entry_stages_one_complete_vendor_tree(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            assets = base / "assets"
            files = ("budgets.toml", "kit/door.gltf", "kit/door.gltf.meta",
                     "kit/mesh/data.bin", "kit/images/a.png", "kit/LICENSE", "other/unused.glb")
            for name in files:
                path = assets / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(name.encode())
            listing = base / "inputs.txt"
            listing.write_text("kit/\nkit/door.gltf\n")
            selected = package.select_assets(assets, listing, base / "selected")
            self.assertEqual({p.relative_to(selected).as_posix(): p.read_bytes()
                              for p in selected.rglob("*") if p.is_file()},
                             {n: n.encode() for n in files if not n.startswith("other/")})
            for i, entry in enumerate(("./", "kit", "kit/door.gltf/", "missing/")):
                with self.subTest(entry=entry):
                    listing.write_text(entry)
                    with self.assertRaises((ValueError, FileNotFoundError)):
                        package.select_assets(assets, listing, base / f"invalid-{i}")

    def test_selected_asset_keeps_its_adjacent_source_notice(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            assets = base / "assets"
            models = assets / "models"
            models.mkdir(parents=True)
            (assets / "budgets.toml").touch()
            for filename in ("Door.glb", "Door.glb.meta", "Door.SOURCE.md", "Wall.SOURCE.md",
                             "Doorway.SOURCE.md", "Lamp.glb"):
                (models / filename).write_bytes(filename.encode())
            listing = base / "inputs.txt"
            listing.write_text("models/Door.glb\nmodels/Lamp.glb\n")
            selected = package.select_assets(assets, listing, base / "selected")
            output = base / "dist"
            package.asset_notices(selected, output)
            notices = {p.name: p.read_bytes() for p in (output / "ASSET_NOTICES").rglob("*")
                       if p.is_file()}
            self.assertEqual(notices, {"Door.SOURCE.md": b"Door.SOURCE.md"})
            self.assertEqual((selected / "models/Door.glb.meta").read_bytes(), b"Door.glb.meta")

    def test_selected_third_party_credits_survive_packaging(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary).resolve()
            assets = base / "assets"
            vendor = assets / "models"
            vendor.mkdir(parents=True)
            (assets / "budgets.toml").touch()
            notices = ["LICENSE-MIT", "License-Apache-2.0.txt", "LICENSE-MPL-2.0",
                       "COPYING_LESSER", "ATTRIBUTION.txt", "ThirdParty.SOURCE.md", "OFL.txt",
                       "licenses/vendor-terms.dat"]
            (vendor / "licenses").mkdir()
            other = ["license-plate.glb", "license-plate.glb.meta", "authorship.txt"]
            for name in notices + other + ["CREDITS.txt"]:
                (vendor / name).write_bytes(name.encode("ascii"))
            listing = base / "inputs.txt"
            listing.write_text("\n".join(f"models/{name}" for name in notices + other))
            selected = package.select_assets(assets, listing, base / "selected")
            output = base / "dist"
            package.asset_notices(selected, output)
            copied = output / "ASSET_NOTICES" / "models"
            files = {p.relative_to(copied).as_posix(): p.read_bytes()
                     for p in copied.rglob("*") if p.is_file()}
            self.assertEqual(files, {n: n.encode("ascii") for n in notices})


@unittest.skipUnless(package.os.name == "nt", "Windows portable packaging")
class PackageDirectories(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name).resolve()
        self.engine = self.base / "engine"
        (self.engine / "assets").mkdir(parents=True)
        self.workspace = self.base / "games"
        self.game = self.workspace / "supply-room"
        self.game.mkdir(parents=True)
        self.manifest = self.game / "Cargo.toml"
        self.manifest.touch()
        self.args = SimpleNamespace(manifest=self.manifest, package=None, bin=None,
                                    name="Supply Room", assets=None, dist=None)
        self.enterContext(patch.object(package, "ENGINE", self.engine))
        self.target = self.enterContext(patch.object(package, "game_target"))
        self.build = self.enterContext(patch.object(package, "build"))

    def check_destination(self, workspace, parent):
        self.target.return_value = ({"manifest_path": self.manifest}, "supply-room", workspace)
        existing = parent / "Supply Room"
        existing.mkdir(parents=True)
        with self.assertRaises(ValueError) as error:
            package.assemble(self.args)
        self.assertEqual(str(error.exception), f"destination already exists: {existing}")
        self.build.assert_not_called()

    def test_independent_workspace_member_owns_its_assets_and_distribution(self):
        (self.game / "assets").mkdir()
        self.check_destination(self.workspace, self.game / "dist")

    def test_missing_game_assets_do_not_fall_back_to_other_roots(self):
        (self.workspace / "assets").mkdir()
        self.target.return_value = ({"manifest_path": self.manifest}, "supply-room", self.workspace)
        with self.assertRaises(FileNotFoundError) as error:
            package.assemble(self.args)
        self.assertEqual(Path(error.exception.filename), self.game / "assets")
        self.build.assert_not_called()

    def test_builtin_examples_share_their_workspace_defaults(self):
        self.check_destination(self.engine, self.engine / "dist")

    def test_explicit_directories_override_game_defaults(self):
        self.args.assets = self.base / "selected-assets"
        self.args.assets.mkdir()
        self.args.dist = self.base / "candidate"
        self.check_destination(self.workspace, self.args.dist)


if __name__ == "__main__":
    unittest.main()
