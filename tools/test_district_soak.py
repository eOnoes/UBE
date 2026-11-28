"""Regression checks for evidence reconstructed from the native microsecond trace."""
import json
from pathlib import Path
import tempfile
import unittest

if __package__:
    from .benchmark import verify_crossing_camera
    from .district_soak import district_workload, summarize
else:
    from benchmark import verify_crossing_camera
    from district_soak import district_workload, summarize


class DistrictSoakTraceTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)
        assets = self.folder / "assets"
        assets.mkdir()
        for name in ("east", "west"):
            (assets / f"{name}.scene.json").write_text("{}")
        self.report = {
            "samples": 1, "frames": 4, "transitions": 4, "workers": 50,
            "sample_cadence_met": True, "all_full_intervals_active": True,
            "requested_seconds": 10, "elapsed_seconds": 10.01, "legs": 2,
            "frame_budget": {"met": False, "over_16_7_ms": 1, "over_33_3_ms": 0, "transitions_over_50_ms": 0},
        }
        interval = {
            "frames": 4, "tick": 103, "transitions": 4, "west_east": [True, False], "seconds": 10.01,
            "legs": 2, "moving_workers": 50, "frame_ms": {"samples": 4},
        }
        (self.folder / "samples.jsonl").write_text(json.dumps(interval))
        (self.folder / "frames.csv").write_text(
            "tick,west,east,residency_changed,update_and_load_us,render_and_wait_us\n"
            "100,1,1,1,9700,7000\n101,0,1,1,2000,9000\n"
            "102,1,1,1,11000,1000\n103,1,0,1,3000,5000\n"
        )

    def read(self):
        (self.folder / "report.json").write_text(json.dumps(self.report))
        return summarize(self.folder)

    def test_submicrosecond_rounding_preserves_native_verdict_and_same_tick_split(self):
        data = self.read()
        self.assertFalse(data["frame_budget"]["met"])
        self.assertEqual(data["complete_frame"]["p95_ms"], 16.7)
        self.assertEqual(data["crossings"]["load_east"]["slowest"], {
            "tick": 100, "frame_ms": 16.7, "update_and_load_ms": 9.7, "render_and_wait_ms": 7.0,
        })

    def test_steady_frames_keep_their_resident_districts_and_same_tick_cost(self):
        trace = self.folder / "frames.csv"
        trace.write_text(
            "tick,west,east,residency_changed,update_and_load_us,render_and_wait_us\n"
            "99,1,0,0,600,4000\n100,1,1,1,9700,7000\n"
            "101,1,1,0,500,6000\n102,1,1,0,1900,5000\n"
            "103,0,1,1,2000,9000\n104,0,1,0,400,4000\n"
            "105,1,1,1,11000,1000\n106,1,0,1,3000,5000\n"
        )
        samples = self.folder / "samples.jsonl"
        interval = json.loads(samples.read_text())
        interval.update(frames=8, tick=106, frame_ms={"samples": 8})
        samples.write_text(json.dumps(interval))
        self.report["frames"] = 8
        data = self.read()
        steady = data["steady_by_residency"]
        self.assertEqual({key: group["frame"]["samples"] for key, group in steady.items()},
                         {"west": 1, "east": 1, "both": 2})
        self.assertEqual(steady["both"]["slowest"], {"tick": 102, "frame_ms": 6.9,
                         "update_and_load_ms": 1.9, "render_and_wait_ms": 5.0})
        self.assertEqual(steady["both"]["render_and_wait"]["max_ms"], 6.0)
        self.assertEqual(sum(group["frame"]["samples"] for group in data["crossings"].values()), 4)

    def test_moving_camera_matches_both_turns_and_the_crossing_ticks(self):
        xs = [-1.5, 0.1, 3.1, 3.25, -0.05, -3.05, -3.25, 0.1, 0.2]
        events = [{"tick": 40 + i, "x": xs[i]} for i in (1, 2, 4, 5, 7)]
        camera = {"path": "follow_crossing", "eye_x": xs, "eye_yz": [14, 21],
                  "target": [0, 0, -8], "first_tick": 40}
        data = {"frames": len(xs), "camera": camera, "crossing": {"frames": events}}
        verify_crossing_camera(data)
        for change in ({"eye_x": [0] * len(xs)}, {"first_tick": 41},
                       {"eye_x": xs[:-1]}, {"eye_x": [float("nan"), *xs[1:]]}):
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, "camera"):
                verify_crossing_camera(dict(data, camera=dict(camera, **change)))

    def test_counts_the_streamed_models_in_each_half(self):
        assets = self.folder / "assets"
        for side, sign, count in (("west", -1, 2), ("east", 1, 1)):
            entities = [
                {"model": model, "transform": {"translation": [sign, 0, index]}}
                for model, total in (("models/BoxTextured.glb", count), ("models/ModularBuilding.glb", 5))
                for index in range(total)
            ]
            (assets / f"{side}.scene.json").write_text(json.dumps({"entities": entities}))
        self.assertEqual(district_workload(assets, 3),
                         {"west": {"props": 2, "buildings": 5}, "east": {"props": 1, "buildings": 5}})
        west = assets / "west.scene.json"
        original = west.read_bytes()
        for error in ("overlapping", "expected half", "expected 2 props", "invalid", "unexpected"):
            with self.subTest(error=error):
                doc = json.loads(original)
                rows = doc["entities"]
                if error == "overlapping":
                    rows[1] = rows[0]
                elif error == "expected half":
                    rows[0]["transform"]["translation"][0] = 1
                elif error == "expected 2 props":
                    rows.pop(0)
                elif error == "invalid":
                    rows[0]["transform"]["translation"] = [0]
                else:
                    rows[0]["model"] = "models/Other.glb"
                west.write_text(json.dumps(doc))
                with self.assertRaisesRegex(ValueError, error):
                    district_workload(assets, 3)

    def test_lit_workload_checks_the_authored_lamps_on_each_curb(self):
        assets = self.folder / "assets"
        for side, x in (("east", 9), ("west", -9)):
            buildings = [{"model": "models/ModularBuilding.glb", "transform": {"translation": [x, 0, z]}}
                         for z in range(5)]
            lamps = [{"model": None, "transform": {"translation": [x, 3.5, z]},
                      "components": [{"type_name": "engine.light.v1", "value": {
                          "kind": "point", "color": [1, 0.53, 0.22], "intensity": 9, "range": 11}}]}
                     for z in (-21, -7, 7, 21)]
            (assets / f"{side}.scene.json").write_text(json.dumps({"entities": buildings + lamps}))
        self.assertEqual(district_workload(assets, 0, require_street_lamps=True)["west"]["street_lamps"], 4)
        west = assets / "west.scene.json"
        doc = json.loads(west.read_bytes())
        last = doc["entities"][-1]
        last["transform"]["translation"][2] = 7
        west.write_text(json.dumps(doc))
        with self.assertRaisesRegex(ValueError, "distinct street lamps"):
            district_workload(assets, 0, require_street_lamps=True)
        last["components"][0]["value"]["intensity"] = 0
        west.write_text(json.dumps(doc))
        with self.assertRaisesRegex(ValueError, "invalid street lamp"):
            district_workload(assets, 0, require_street_lamps=True)

    def test_contradictory_native_threshold_count_is_rejected(self):
        self.report["frame_budget"]["over_16_7_ms"] = 2
        with self.assertRaisesRegex(ValueError, "over_16_7_ms"):
            self.read()


if __name__ == "__main__":
    unittest.main()
