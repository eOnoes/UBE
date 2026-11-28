"""Summarize UBE's sustained district traversal from its per-frame trace."""
import csv
import hashlib
import json
import math
import subprocess


REFERENCE_PROPS = 5000

# Residency after each successive transition on the authored round trip.
CROSSINGS = (
    ("load_east", (1, 1)),
    ("unload_west", (0, 1)),
    ("load_west", (1, 1)),
    ("unload_east", (1, 0)),
)


def distribution(values, units_per_ms=1000):
    """Nearest-rank milliseconds, matching the neighborhood's native distribution."""
    ordered = sorted(values)
    def quantile(percent):
        return ordered[(len(ordered) * percent - 1) // 100] / units_per_ms
    return {"samples": len(ordered), "p50_ms": quantile(50), "p95_ms": quantile(95),
            "p99_ms": quantile(99), "max_ms": ordered[-1] / units_per_ms}


def frame_groups(groups):
    result = {}
    for name, rows in groups.items():
        if rows:
            total, tick, update, render = max(rows)
            result[name] = {
                "frame": distribution(row[0] for row in rows),
                "update_and_load": distribution(row[2] for row in rows),
                "render_and_wait": distribution(row[3] for row in rows),
                "slowest": {"tick": tick, "frame_ms": total / 1000,
                            "update_and_load_ms": update / 1000, "render_and_wait_ms": render / 1000},
            }
    return result


def summarize(folder):
    report = json.loads((folder / "report.json").read_bytes())
    with (folder / "samples.jsonl").open(encoding="utf-8") as samples:
        intervals = [json.loads(line) for line in samples]
    if len(intervals) != report["samples"] or not intervals:
        raise ValueError("interval file disagrees with the native sample count")
    seconds = report["requested_seconds"]
    cadence = (len(intervals) == (seconds + 9) // 10 and all(
        min(i * 10, seconds) <= sample["seconds"] <= min(i * 10, seconds) + 1
        for i, sample in enumerate(intervals, 1)))
    active = all(sample["moving_workers"] == report["workers"]
                 and sample["legs"] > (intervals[i-1]["legs"] if i else 0)
                 for i, sample in enumerate(intervals[:seconds // 10]))
    if (cadence != report["sample_cadence_met"] or active != report["all_full_intervals_active"]
            or intervals[-1]["legs"] != report["legs"] or intervals[-1]["seconds"] != report["elapsed_seconds"]):
        raise ValueError("native traversal summary disagrees with interval evidence")

    totals = []
    events = {name: [] for name, _ in CROSSINGS}
    steady = {}
    residency_names = {(1, 0): "west", (0, 1): "east", (1, 1): "both"}
    previous = (1, 0)
    previous_tick = None
    transition_count = interval_index = last_sample_frame = 0
    # Native counts use full precision. The CSV truncates two durations to
    # microseconds, so each reconstructed total lies less than 2 us below it.
    threshold_counts = [[0, 0] for _ in range(3)]
    with (folder / "frames.csv").open(newline="", encoding="utf-8") as trace:
        for frame, row in enumerate(csv.DictReader(trace), 1):
            tick = int(row["tick"])
            if previous_tick is not None and tick != previous_tick + 1:
                raise ValueError(f"nonconsecutive simulation tick {tick}")
            previous_tick = tick
            presence = (int(row["west"]), int(row["east"]))
            changed = presence != previous
            if int(row["residency_changed"]) != int(changed):
                raise ValueError(f"residency flag disagrees at tick {tick}")
            update = int(row["update_and_load_us"])
            render = int(row["render_and_wait_us"])
            if min(update, render) < 0:
                raise ValueError(f"negative frame timing at tick {tick}")
            total = update + render
            totals.append(total)
            if changed:
                name, expected = CROSSINGS[transition_count % len(CROSSINGS)]
                if presence != expected:
                    raise ValueError(f"unexpected district sequence at tick {tick}")
                events[name].append((total, tick, update, render))
                transition_count += 1
                previous = presence
            else:
                name = residency_names[presence]
                steady.setdefault(name, []).append((total, tick, update, render))
            for counts, limit in zip(threshold_counts, (16700, 33300, 50000)):
                if limit != 50000 or changed:
                    counts[0] += total > limit
                    counts[1] += total + 2 > limit
            if interval_index < len(intervals) and frame == intervals[interval_index]["frames"]:
                sample = intervals[interval_index]
                if (tick != sample["tick"] or transition_count != sample["transitions"]
                        or list(presence) != sample["west_east"]
                        or frame - last_sample_frame != sample["frame_ms"]["samples"]):
                    raise ValueError(f"frame and interval files disagree at tick {tick}")
                last_sample_frame = frame
                interval_index += 1
    if (not totals or len(totals) != report["frames"] or len(totals) != last_sample_frame
            or transition_count != report["transitions"] or interval_index != len(intervals)):
        raise ValueError("incomplete frame trace or interval file")
    budget = report["frame_budget"]
    for (lower, upper), key in zip(threshold_counts, ("over_16_7_ms", "over_33_3_ms", "transitions_over_50_ms")):
        if not lower <= budget[key] <= upper:
            raise ValueError(f"native {key} disagrees with frame trace")
    met = (budget["over_16_7_ms"] <= len(totals) // 20
           and budget["over_33_3_ms"] <= len(totals) // 100 and budget["transitions_over_50_ms"] == 0)
    if met != budget["met"]:
        raise ValueError("native pacing verdict disagrees with its threshold counts")

    return dict(report, complete_frame=distribution(totals), crossings=frame_groups(events),
                steady_by_residency=frame_groups(steady), asset_sha256=asset_hashes(folder / "assets"))


def district_workload(assets, expected_props, *, require_street_lamps=False):
    """Verify the generated reference scene files independently of the launch arguments."""
    counts = {}
    for side, expected in (("west", (expected_props + 1) // 2), ("east", expected_props // 2)):
        name = f"{side}.scene.json"
        scene = json.loads((assets / name).read_bytes())
        entities = scene["entities"]
        positions = {"props": set(), "buildings": set()}
        lamps = []
        lamp_x = -9 if side == "west" else 9
        for entity in entities:
            if require_street_lamps:
                for component in entity.get("components", []):
                    if component["type_name"] == "engine.light.v1":
                        light = component["value"]
                        if (light["kind"] != "point" or light["intensity"] != 9 or light["range"] != 11
                                or not any(v > 0 for v in light["color"])):
                            raise ValueError(f"{name}: invalid street lamp")
                        lamps.append(entity["transform"]["translation"])
            model = entity["model"]
            if model is None:
                continue
            if model == "models/BoxTextured.glb":
                kind = "props"
            elif model == "models/ModularBuilding.glb":
                kind = "buildings"
            else:
                raise ValueError(f"{name}: unexpected benchmark model {model!r}")
            at = entity["transform"]["translation"]
            if (not isinstance(at, list) or len(at) != 3
                    or not all(type(v) in (int, float) and math.isfinite(v) for v in at)):
                raise ValueError(f"{name}: invalid {kind} position")
            if (at[0] >= 0 if side == "west" else at[0] <= 0):
                raise ValueError(f"{name}: {kind} placed outside the expected half of the street")
            coordinate = tuple(at)
            if coordinate in positions[kind]:
                raise ValueError(f"{name}: overlapping benchmark {kind} at {coordinate}")
            positions[kind].add(coordinate)
        counts[side] = {kind: len(points) for kind, points in positions.items()}
        if counts[side] != {"props": expected, "buildings": 5}:
            raise ValueError(f"{name}: measured {counts[side]}, expected {expected} props and 5 buildings")
        if require_street_lamps:
            if sorted(lamps) != [[lamp_x, 3.5, z] for z in (-21, -7, 7, 21)]:
                raise ValueError(f"{name}: expected four distinct street lamps along the curb")
            counts[side]["street_lamps"] = len(lamps)
    return counts


def asset_hashes(assets):
    hashes = {}
    for path in sorted(assets.rglob("*")):
        if path.is_file():
            with path.open("rb") as source:
                hashes[path.relative_to(assets).as_posix()] = hashlib.file_digest(source, "sha256").hexdigest()
    if not {"west.scene.json", "east.scene.json"}.issubset(hashes):
        raise ValueError("authored district files missing from the run")
    return hashes


def run_pair(exe, root, output, seconds, resolutions, runs):
    cases = output.parent / (output.stem + "-runs")
    cases.mkdir()
    failed = 0
    for width, height in resolutions:
        name = f"{REFERENCE_PROPS}props-50agents-{width}x{height}"
        folder = cases / name
        command = [exe, "assets", folder.resolve(), "50", str(REFERENCE_PROPS), str(seconds), str(width), str(height), "--soak"]
        with (cases / (name + ".log")).open("x", encoding="utf-8") as log:
            process = subprocess.run(command, cwd=root, stdout=log, stderr=subprocess.STDOUT)
        row = {"props": REFERENCE_PROPS, "size": [width, height], "evidence": folder.relative_to(output.parent).as_posix()}
        try:
            data = summarize(folder)
            if (data["requested_seconds"] != seconds or data["workers"] != 50 or data["size"] != row["size"]
                    or data.get("props", REFERENCE_PROPS) != REFERENCE_PROPS or data["full_soak"] != (seconds >= 900)):
                raise ValueError("mismatched workload")
            row.update(data)
            row["district_contents"] = district_workload(folder / "assets", REFERENCE_PROPS, require_street_lamps=True)
            if runs and "asset_sha256" in runs[0]:
                if any(row.get(key) != runs[0].get(key) for key in
                       ("asset_sha256", "adapter", "dedicated_video_memory_bytes", "anti_aliasing_active")):
                    raise ValueError("the two resolutions used different assets, graphics adapters or anti-aliasing")
            if process.returncode or not data["passed"] or (height == 720 and not data["frame_budget"]["met"]):
                raise ValueError(f"exit {process.returncode}, traversal {data['passed']}, pacing {data['frame_budget']['met']}")
            print(f"{name}: {data['frames']} frames, p95 {data['complete_frame']['p95_ms']:.2f} ms, "
                  f"p99 {data['complete_frame']['p99_ms']:.2f} ms, pacing {data['frame_budget']['met']}", flush=True)
        except (OSError, ValueError, KeyError, TypeError) as error:
            row["error"] = str(error)
            failed += 1
            print(f"{name}: {error}", flush=True)
        runs.append(row)
    return failed
