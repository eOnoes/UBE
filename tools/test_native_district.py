"""Check raw frame units, crossing order and independently reconstructed pacing."""
import copy
import csv
import json
from pathlib import Path
import tempfile
import unittest

if __package__:
    from .native_district import inspect_memory, inspect_run
else:
    from native_district import inspect_memory, inspect_run


class NativeDistrictTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.log = self.folder / "window.log"
        self.log.write_text("renderer initialized adapter=Test GPU backend=Dx12 format=Test "
                            "width=1280 height=720 requested_present=Uncapped actual_present=Immediate dedicated_video_memory_bytes=8589934592 active_aa=Fxaa\n"
                            "NATIVE_SAMPLE tick=1000 legs=2 position=[0,0,0] moving=50 resident=[true,false]\n"
                            "NATIVE_ROUTE CLOSE\n")
        stats = {"samples": 1000, "p50_ms": 10.0, "p95_ms": 10.0, "p99_ms": 10.0, "max_ms": 10.0}
        self.report = {"failure": None, "route_passed": True, "present_mode": "Immediate",
                       "seconds_requested": 10, "moving_worker_windows": 1, "workers": 50, "moving_workers": 50,
                       "legs": 2, "residency_changes": 4, "min_visible_skinned_primitives": 7,
                       "max_visible_skinned_primitives": 7, "intervals": stats,
                       "crossing_intervals": dict(stats, samples=4), "pacing_met": True}
        self.trace = self.folder / "native-frames.csv"
        with self.trace.open("w", newline="") as output:
            writer = csv.writer(output)
            writer.writerow("tick interval_ns west east residency_changes draw_calls triangles visible_skinned_primitives".split())
            presence = ((1, 0), (1, 1), (0, 1), (1, 1), (1, 0))
            for tick in range(1, 1001):
                writer.writerow((tick, 10_000_000, *presence[tick // 250], int(tick % 250 == 0), 8, 96, 7))

    def inspect(self):
        (self.folder / "native.json").write_text(json.dumps(self.report))
        return inspect_run(self.folder, self.log, 10, [1280, 720])

    def test_nanoseconds_and_maximum_match_real_units(self):
        result = self.inspect()
        self.assertEqual(result["measured_seconds"], 10.0)
        self.assertEqual(result["dedicated_video_memory_bytes"], 8 * 1024**3)
        self.assertEqual(result["active_aa"], "Fxaa")
        self.report["intervals"]["max_ms"] *= 1000
        with self.assertRaisesRegex(ValueError, "intervals.max_ms"):
            self.inspect()

    def test_pacing_groups_count_each_presented_interval_once(self):
        with self.trace.open(newline="") as stream:
            frames = list(csv.DictReader(stream))
        # Two fixed-tick cell changes happened before the same presentation.
        for row in frames[249:500]:
            row.update(west=0, east=1, residency_changes=0)
        frames[249]["residency_changes"] = 2
        for tick, ns in [(3, 16_700_000), (4, 16_700_001), (250, 33_300_001),
                         (251, 33_300_000), (252, 50_000_001), (751, 55_000_000)]:
            frames[tick - 1]["interval_ns"] = ns
        with self.trace.open("w", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=frames[0].keys())
            writer.writeheader()
            writer.writerows(frames)
        self.report["intervals"]["max_ms"] = 55
        self.report["crossing_intervals"].update(samples=3, p95_ms=33.300001,
                                                p99_ms=33.300001, max_ms=33.300001)
        groups = self.inspect()["intervals_by_residency"]
        for name, samples, over_16, over_33 in [("west", 249, 1, 0), ("east", 499, 2, 1),
                                                ("both", 249, 1, 1), ("boundary", 3, 1, 1)]:
            group = groups[name]
            self.assertEqual((group["samples"], group["over_16_7_ms"], group["over_33_3_ms"]),
                             (samples, over_16, over_33))
        self.assertEqual(groups["both"]["max_ms"], 55)

    def test_short_route_does_not_claim_a_memory_pass(self):
        sample = dict(seconds=0.1, tick=1, legs=0, resident=[True, False],
                      assets_live=1, assets_cached=0, asset_cpu_bytes=128, asset_gpu_bytes=64,
                      private_bytes=4096, working_set_bytes=2048)
        (self.folder / "native-memory.jsonl").write_text(json.dumps(sample))
        self.report.update(memory_samples=1, memory_cadence_met=True, memory_plateau=None)
        for raw_verdict in (True, None):
            with self.subTest(raw_verdict=raw_verdict):
                self.report["memory_met"] = raw_verdict
                result = self.inspect()
                self.assertIsNone(result["memory_met"])
                self.assertTrue(result["memory_cadence_met"])
                self.assertTrue(result["pacing_met"])

    def test_sample_and_residency_evidence_are_checked(self):
        log = self.log.read_text()
        self.log.write_text(log.replace("moving=50", "moving=49"))
        with self.assertRaisesRegex(ValueError, "worker sample"):
            self.inspect()
        self.log.write_text(log)
        self.trace.write_text(self.trace.read_text().replace("250,10000000,1,1,", "250,10000000,1,0,", 1))
        with self.assertRaisesRegex(ValueError, "crossing count"):
            self.inspect()

    def test_presented_crossing_matches_the_simulation_tick(self):
        sample = dict(seconds=0.01, tick=1, legs=0, resident=[True, False],
                      assets_live=1, assets_cached=0, asset_cpu_bytes=128, asset_gpu_bytes=64,
                      private_bytes=4096, working_set_bytes=2048)
        (self.folder / "native-memory.jsonl").write_text(json.dumps(sample))
        self.report.update(asset_ticks=1000, memory_samples=1, memory_cadence_met=True,
                           memory_plateau=None, memory_met=None)
        with (self.folder / "native-assets.csv").open("w", newline="") as output:
            writer = csv.writer(output)
            writer.writerow("tick seconds changes live cached cpu_bytes gpu_bytes".split())
            for tick in range(1, 1001):
                writer.writerow((tick, tick / 100, tick // 250, 1, 0, 128, 64))
        self.inspect()
        original = self.trace.read_text()
        # The first frame after crossing can arrive a tick late, then repeat that tick.
        self.trace.write_text(original.replace("250,10000000,", "251,10000000,", 1))
        self.inspect()
        # Preserve all times, counts and residency flags. Only the tick disagrees.
        for old, new in [("250,10000000,", "249,10000000,"), ("249,10000000,", "250,10000000,")]:
            with self.subTest(old=old):
                self.trace.write_text(original.replace(old, new, 1))
                with self.assertRaisesRegex(ValueError, "fixed-tick streaming trace"):
                    self.inspect()

    def test_new_qualification_rejects_a_timing_only_executable(self):
        self.inspect()  # The historical timing trace stays readable.
        with self.assertRaisesRegex(ValueError, "lacks current district memory"):
            inspect_run(self.folder, self.log, 10, [1280, 720], require_memory=True)

    def test_pacing_is_recomputed(self):
        self.report["pacing_met"] = False
        with self.assertRaisesRegex(ValueError, "pacing"):
            self.inspect()

    def test_memory_counts_and_growth_are_reconstructed_from_samples(self):
        rows = [dict(seconds=10*i, tick=600*i, legs=4*i, resident=[True, False],
                     assets_live=1, assets_cached=2, asset_cpu_bytes=128, asset_gpu_bytes=64,
                     private_bytes=24*1024**2, working_set_bytes=12*1024**2) for i in range(90)]
        log = self.folder / "native-memory.jsonl"
        def save():
            log.write_text("".join(json.dumps(row) + "\n" for row in rows))
        plateau = dict(passed=True, warm_private_peak=24*1024**2, late_private_range=0,
                       late_private_slope_bytes_per_second=0, within_warm_peak_plus_128_mib=True,
                       asset_counters_bounded=True, warm_asset_ceiling=[1, 2, 128, 64])
        report = dict(memory_samples=90, memory_cadence_met=True, memory_met=True, memory_plateau=plateau)
        save()
        inspect_memory(self.folder, report, 900)
        rows[-1]["asset_gpu_bytes"] += 1
        save()
        with self.assertRaisesRegex(ValueError, "plateau"):
            inspect_memory(self.folder, report, 900)
        rows[-1]["asset_gpu_bytes"] -= 1
        for i, row in enumerate(rows[72:]):
            row["private_bytes"] += i * 10 * 80*1024
        save()
        with self.assertRaisesRegex(ValueError, "plateau"):
            inspect_memory(self.folder, report, 900)
        rows.pop()
        save()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            inspect_memory(self.folder, report, 900)

    def test_asset_ticks_distinguish_crossings_from_steady_residency(self):
        # Ten-second samples can miss a one-tick scene release at a boundary.
        trace = self.folder / "native-assets.csv"
        header = "tick,seconds,changes,live,cached,cpu_bytes,gpu_bytes"
        raw, periodic = [], []
        residents = [[True, False], [True, True], [False, True], [True, True]]
        for t in range(901):
            changes = t // 3
            crossing = t > 0 and t % 3 == 0
            cached = int(crossing)
            raw.append([t+1, t, changes, 1, cached, 100+cached*32, 64])
            if t % 10 == 0:
                periodic.append(dict(tick=t+1, seconds=t, legs=t//6, resident=residents[changes%4],
                                     private_bytes=1234, working_set_bytes=3000,
                                     assets_live=1, assets_cached=cached, asset_cpu_bytes=100+cached*32,
                                     asset_gpu_bytes=64))
        def write():
            trace.write_text(header + "\n" + "".join(",".join(map(str, row)) + "\n" for row in raw))
        (self.folder/"native-memory.jsonl").write_text("".join(json.dumps(row)+"\n" for row in periodic))
        plateau = dict(passed=True, warm_private_peak=1234, late_private_range=0,
                       late_private_slope_bytes_per_second=0, within_warm_peak_plus_128_mib=True,
                       asset_counters_bounded=True, warm_asset_ceiling=[1,1,132,64])
        report = dict(asset_ticks=len(raw), residency_changes=300, memory_samples=len(periodic),
                      memory_cadence_met=True, memory_met=True, memory_plateau=plateau)
        write()
        inspect_memory(self.folder, report, 900)
        raw[883][4:6] = [1, 132]  # Fits the crossing peak but exceeds the settled ceiling.
        write()
        with self.assertRaisesRegex(ValueError, "plateau"):
            inspect_memory(self.folder, report, 900)
        raw[883][4:6] = [0, 100]
        del raw[150]
        write()
        with self.assertRaisesRegex(ValueError, "discontinuous"):
            inspect_memory(self.folder, report, 900)

    def test_memory_sample_rejects_malformed_or_stalled_observations(self):
        rows = [dict(seconds=0, tick=12, legs=0, resident=[True, False], assets_live=1,
                     assets_cached=2, asset_cpu_bytes=64, asset_gpu_bytes=32,
                     private_bytes=4321, working_set_bytes=1234)]
        rows.append(dict(rows[0], seconds=10, tick=612, legs=4))
        report = dict(memory_samples=2, memory_cadence_met=True, memory_met=True, memory_plateau=None)
        path = self.folder / "native-memory.jsonl"
        for key, bad in (("private_bytes", True), ("working_set_bytes", 1.5), ("tick", 12.5),
                         ("seconds", float("nan")), ("legs", 0), ("resident", [1, 0])):
            with self.subTest(key=key):
                path.write_text(json.dumps(rows[0]) + "\n" + json.dumps(dict(rows[1], **{key: bad})))
                with self.assertRaisesRegex(ValueError, "invalid native memory sample"):
                    inspect_memory(self.folder, report, 15)

    def test_presented_memory_reports_advisory_budgets_and_rejects_stale_rows(self):
        report = dict(memory_samples=2, memory_schema=2, memory_met=True,
                      memory_cadence_met=True, memory_plateau=None)
        pools = [dict(pool=name, used_bytes=used, budget_bytes=budget, over_budget=used > budget)
                 for name, used, budget in (("CPU", 50, 40), ("GPU", 180, 200), ("Audio", 0, 0))]
        first = dict(seconds=0.1, assets_live=1, assets_cached=0, asset_cpu_bytes=10,
                     asset_gpu_bytes=11, private_bytes=900, working_set_bytes=700, resident=[True, False],
                     tick=9, legs=0, presented_tick=8, tracked_memory=pools)
        second = dict(copy.deepcopy(first), seconds=10.1, tick=609, legs=5, presented_tick=608)
        second["tracked_memory"][0].update(used_bytes=35, over_budget=False)

        def inspect(last, header=report):
            path = self.folder / "native-memory.jsonl"
            path.write_text("\n".join(map(json.dumps, (first, last))))
            return inspect_memory(self.folder, header, 15)

        self.assertEqual(inspect(second)["CPU"], dict(peak_used_bytes=50, budget_bytes=40,
                                                       over_budget_samples=1))
        self.assertEqual(inspect_memory(self.folder, report, 15, min_gpu_bytes=180)["GPU"]["peak_used_bytes"], 180)
        self.assertEqual(inspect(second, dict(report, memory_met=None)), inspect(second))
        for invalid in (False, 1, "true"):
            with self.subTest(invalid=invalid), self.assertRaisesRegex(ValueError, "short route"):
                inspect(second, dict(report, memory_met=invalid))
        with self.assertRaisesRegex(ValueError, "HDR color target"):
            inspect_memory(self.folder, report, 15, min_gpu_bytes=181)
        with self.assertRaisesRegex(ValueError, "stale"):
            inspect(dict(second, presented_tick=8))
        with self.assertRaisesRegex(ValueError, "pools"):
            inspect(dict(second, tracked_memory=[]))
        with self.assertRaisesRegex(ValueError, "schema"):
            inspect(second, {k: v for k, v in report.items() if k != "memory_schema"})
        for update in (dict(used_bytes=-1), dict(over_budget=True), dict(budget_bytes=41)):
            last = copy.deepcopy(second)
            last["tracked_memory"][0].update(update)
            with self.subTest(update=update), self.assertRaisesRegex(ValueError, "CPU"):
                inspect(last)

    def test_partial_duration_requires_last_complete_memory_interval(self):
        report = dict(memory_samples=0, memory_cadence_met=True, memory_met=True, memory_plateau=None)
        (self.folder / "native-memory.jsonl").write_text("")
        with self.assertRaisesRegex(ValueError, "incomplete"):
            inspect_memory(self.folder, report, 15)
