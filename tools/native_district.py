"""Run and audit the Windows district route using the game's own window and frame trace."""
from bisect import bisect_right
import csv
import json
import math
import os
from pathlib import Path
import re
import subprocess

if __package__:
    from .district_soak import CROSSINGS, REFERENCE_PROPS, asset_hashes, distribution, district_workload
else:
    from district_soak import CROSSINGS, REFERENCE_PROPS, asset_hashes, distribution, district_workload


def inspect_asset_ticks(folder, report, seconds, samples, fields, crossing_ticks=None):
    path = folder / "native-assets.csv"
    if "asset_ticks" not in report and not path.exists():
        return None  # Historical captures only recorded asset usage every ten seconds.
    sample_ticks = {row["tick"]: row for row in samples}
    warm, late = {}, {}
    previous_tick, previous_seconds, previous_changes = None, -1.0, 0
    count = 0
    with path.open(encoding="ascii", newline="") as handle:
        reader = csv.reader(handle)
        if next(reader, []) != ["tick", "seconds", "changes", "live", "cached", "cpu_bytes", "gpu_bytes"]:
            raise ValueError("invalid native asset trace header")
        for raw in reader:
            tick_s, time_s, changes_s, *usage_s = raw
            tick, time, changes = int(tick_s), float(time_s), int(changes_s)
            usage = list(map(int, usage_s))
            if (len(usage) != 4 or min(usage) < 0 or not math.isfinite(time)
                    or not 0 <= time <= seconds + 1 or time < previous_seconds
                    or previous_tick is None and (time > 1 or changes or tick < 1)
                    or previous_tick is not None and tick != previous_tick + 1
                    or changes - previous_changes not in (0, 1)):
                raise ValueError("discontinuous or invalid native asset ticks")
            if crossing_ticks is not None and changes != previous_changes:
                crossing_ticks.append(tick)
            phase = (changes % 4, changes != previous_changes)
            for group, active in ((warm, 60 <= time < 180), (late, time >= seconds - 180)):
                if active:
                    group[phase] = [max(a, b) for a, b in zip(group.get(phase, usage), usage)]
            sample = sample_ticks.pop(tick, None)
            if sample is not None and (time != sample["seconds"] or
                    [sample[key] for key in fields] != usage or
                    sample["resident"] != [[True,False],[True,True],[False,True],[True,True]][changes % 4]):
                raise ValueError("periodic memory sample disagrees with asset tick")
            previous_tick, previous_seconds, previous_changes = tick, time, changes
            count += 1
    if (count != report.get("asset_ticks") or type(report.get("asset_ticks")) is not int
            or previous_changes != report["residency_changes"] or previous_seconds < seconds - 1
            or sample_ticks):
        raise ValueError("incomplete native asset trace")
    if seconds < 900:
        return None
    ceiling = [max(peaks[i] for peaks in warm.values()) for i in range(4)]
    bounded = len(warm) == len(late) == 8 and all(
        value <= baseline for phase, peaks in late.items()
        for value, baseline in zip(peaks, warm[phase]))
    return ceiling, bounded


def tracked_pool_peaks(rows, schema, min_gpu_bytes):
    """Summarize sampled engine pools independently of private process bytes."""
    if schema is None and all("tracked_memory" not in row and "presented_tick" not in row for row in rows):
        return None  # Historic captures predate presented-frame counters.
    if type(schema) is not int or schema != 2:
        raise ValueError("unknown native memory schema")
    peaks = {}
    previous_sample_tick = -1
    for row in rows:
        tick, pools = row.get("presented_tick"), row.get("tracked_memory")
        if type(tick) is not int or not previous_sample_tick < tick <= row["tick"]:
            raise ValueError("missing or stale presented memory tick")
        previous_sample_tick = row["tick"]
        if not isinstance(pools, list) or len(pools) != 3:
            raise ValueError("missing native memory pools")
        for name, counter in zip(("CPU", "GPU", "Audio"), pools):
            if not isinstance(counter, dict) or counter.get("pool") != name:
                raise ValueError("unexpected native memory pool")
            used, budget = counter.get("used_bytes"), counter.get("budget_bytes")
            if (any(type(value) is not int or not 0 <= value < 2**64 for value in (used, budget))
                    or counter.get("over_budget") is not (used > budget)):
                raise ValueError(f"invalid {name} memory counter")
            if name == "GPU" and used < min_gpu_bytes:
                raise ValueError("tracked GPU memory cannot hold the native HDR color target")
            peak = peaks.setdefault(name, dict(peak_used_bytes=0, budget_bytes=budget, over_budget_samples=0))
            if budget != peak["budget_bytes"]:
                raise ValueError(f"{name} memory budget changed during the route")
            peak["peak_used_bytes"] = max(peak["peak_used_bytes"], used)
            peak["over_budget_samples"] += int(used > budget)
    return peaks


def inspect_memory(folder, report, seconds, *, min_gpu_bytes=0, crossing_ticks=None):
    path = folder / "native-memory.jsonl"
    if ("memory_schema" not in report and "memory_samples" not in report and "asset_ticks" not in report
            and not path.exists() and not (folder / "native-assets.csv").exists()):
        return  # Previously recorded runs contain timing evidence only.
    rows = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]
    if (type(report["memory_samples"]) is not int or len(rows) != report["memory_samples"]
            or not (math.ceil(seconds / 10) <= len(rows) <= seconds // 10 + 1)):
        raise ValueError("incomplete native memory samples")
    fields = ("assets_live", "assets_cached", "asset_cpu_bytes", "asset_gpu_bytes")
    previous_tick = previous_leg = -1
    for i, row in enumerate(rows):
        resident = row["resident"]
        if (type(row["seconds"]) not in (int, float) or not 10*i <= row["seconds"] <= 10*i + 1
                or any(type(row[key]) is not int or row[key] < 0
                       for key in (*fields, "tick", "legs", "private_bytes", "working_set_bytes"))
                or row["tick"] <= previous_tick or row["legs"] <= previous_leg
                or row["private_bytes"] == 0 or row["working_set_bytes"] == 0
                or not isinstance(resident, list) or len(resident) != 2
                or any(type(flag) is not bool for flag in resident) or not any(resident)):
            raise ValueError("invalid native memory sample")
        previous_tick, previous_leg = row["tick"], row["legs"]
    peaks = tracked_pool_peaks(rows, report.get("memory_schema"), min_gpu_bytes)
    tick_bounds = inspect_asset_ticks(folder, report, seconds, rows, fields, crossing_ticks)
    if report["memory_cadence_met"] is not True:
        raise ValueError("reported native memory cadence disagrees with samples")
    plateau = report["memory_plateau"]
    if seconds < 900:
        # Older executables reported a successful sample cadence as memory_met=True.
        if plateau is not None or (report["memory_met"] is not None and report["memory_met"] is not True):
            raise ValueError("short route cannot establish a memory plateau")
        return peaks
    warm = [row for row in rows if 60 <= row["seconds"] < 180]
    late = [row for row in rows if row["seconds"] >= seconds-180]
    warm_peak = max(row["private_bytes"] for row in warm)
    ceiling = [max(row[key] for row in warm) for key in fields]
    peak_ok = max(row["private_bytes"] for row in rows) <= warm_peak + 128*1024**2
    bounded = all(row[key] <= cap for row in late for key, cap in zip(fields, ceiling))
    if tick_bounds is not None:
        ceiling, bounded = tick_bounds
    private = [row["private_bytes"] for row in late]
    spread = max(private) - min(private)
    avg_t = sum(row["seconds"] for row in late) / len(late)
    avg_b = sum(private) / len(late)
    slope = (sum((row["seconds"]-avg_t)*(row["private_bytes"]-avg_b) for row in late)
             / sum((row["seconds"]-avg_t)**2 for row in late))
    passed = len(late) >= 18 and bounded and peak_ok and spread <= 32*1024**2 and slope <= 64*1024
    expected = dict(passed=passed, warm_private_peak=warm_peak, late_private_range=spread,
                    within_warm_peak_plus_128_mib=peak_ok, asset_counters_bounded=bounded,
                    warm_asset_ceiling=ceiling)
    if (not isinstance(plateau, dict) or any(plateau.get(k) != v for k, v in expected.items())
            or not math.isclose(plateau["late_private_slope_bytes_per_second"], slope, abs_tol=1e-5)
            or report["memory_met"] is not passed):
        raise ValueError("reported memory plateau disagrees with captured samples")
    return peaks


def inspect_run(folder, log, seconds, size, *, require_memory=False):
    data = json.loads((folder / "native.json").read_bytes())
    if data["failure"] or not data["route_passed"]:
        raise ValueError(data["failure"] or "native traversal failed")
    if require_memory and (data.get("memory_schema") != 2 or "asset_ticks" not in data or "memory_samples" not in data):
        raise ValueError("this executable lacks current district memory measurements; rebuild engine-neighborhood-check")
    # One RGBA16F color target is always present, including when antialiasing is off.
    crossing_ticks = [] if "asset_ticks" in data else None
    pools = inspect_memory(folder, data, seconds, min_gpu_bytes=size[0] * size[1] * 8,
                           crossing_ticks=crossing_ticks)
    if seconds < 900 and "memory_met" in data:
        data["memory_met"] = None
    if pools is not None:
        data["tracked_memory_peaks"] = pools
    console = log.read_text(encoding="utf-8", errors="replace")
    header = next((line for line in console.splitlines() if "renderer initialized adapter=" in line), "")
    renderer = re.search(r"renderer initialized adapter=(.+?) backend=(\S+) format=(\S+) "
                         r"width=(\d+) height=(\d+) [^\r\n]*?actual_present=(\S+)", header)
    if not renderer or list(map(int, renderer.group(4, 5))) != list(size):
        raise ValueError("renderer log does not identify the requested client size")
    if renderer[6] != data["present_mode"] or renderer[6] != "Immediate":
        raise ValueError("uncapped immediate presentation was unavailable")
    samples = re.findall(r"^NATIVE_SAMPLE tick=(\d+) legs=(\d+) .*? moving=(\d+) ", console, re.M)
    if ("NATIVE_ROUTE CLOSE" not in console.splitlines() or data["seconds_requested"] != seconds
            or len(samples) != data["moving_worker_windows"] or len(samples) < seconds // 10 - 1
            or data["workers"] != 50 or data["moving_workers"] != 50 or data["legs"] < 2):
        raise ValueError("incomplete district route or worker observations")
    last_tick = last_leg = 0
    for tick, leg, moving in samples:
        if int(moving) != 50 or int(tick) <= last_tick or int(leg) <= last_leg:
            raise ValueError("worker sample lacks progress")
        last_tick, last_leg = int(tick), int(leg)
    if last_leg > data["legs"]:
        raise ValueError("final leg count disagrees with the worker samples")

    intervals, crossing = [], []
    steady = {"west": [], "east": [], "both": []}
    resident_names = {(1, 0): "west", (0, 1): "east", (1, 1): "both"}
    changes = gap_ns = longest_gap_ns = previous_tick = 0
    min_skinned, max_skinned = math.inf, 0
    with (folder / "native-frames.csv").open(newline="", encoding="utf-8") as trace:
        for row in csv.DictReader(trace):
            tick, ns, changed, west, east, draws, triangles, skinned = (
                int(row[key]) for key in ("tick", "interval_ns", "residency_changes", "west",
                                          "east", "draw_calls", "triangles", "visible_skinned_primitives"))
            if min(ns, draws, triangles, skinned) <= 0 or changed < 0 or tick < previous_tick:
                raise ValueError(f"invalid frame at tick {tick}")
            previous_tick = tick
            changes += changed
            # Several fixed updates can feed one presentation; one tick can also be presented twice.
            if crossing_ticks is not None and changes != bisect_right(crossing_ticks, tick):
                raise ValueError(f"presented crossing count disagrees with fixed-tick streaming trace at tick {tick}")
            expected = CROSSINGS[(changes - 1) % len(CROSSINGS)][1] if changes else (1, 0)
            if (west, east) != expected:
                raise ValueError(f"district residency disagrees with the crossing count at tick {tick}")
            intervals.append(ns)
            gap_ns += ns
            longest_gap_ns = max(longest_gap_ns, gap_ns)
            if changed:
                crossing.append(ns)
                gap_ns = 0
            else:
                steady[resident_names[expected]].append(ns)
            min_skinned = min(min_skinned, skinned)
            max_skinned = max(max_skinned, skinned)
    elapsed = sum(intervals) / 1e9
    if (not intervals or not crossing or changes < 4 or changes != data["residency_changes"]
            or previous_tick < last_tick or longest_gap_ns > 10_000_000_000
            or elapsed < seconds - 0.1 or elapsed > seconds + 0.5
            or min_skinned != data["min_visible_skinned_primitives"]
            or max_skinned != data["max_visible_skinned_primitives"]):
        raise ValueError("frame trace does not substantiate the district traversal")
    for key, values in (("intervals", intervals), ("crossing_intervals", crossing)):
        for metric, actual in distribution(values, units_per_ms=1_000_000).items():
            if not math.isclose(actual, data[key][metric], rel_tol=0, abs_tol=1e-6):
                raise ValueError(f"{key}.{metric} disagrees with the frame trace")
    pacing_groups = {}
    for name, values in {**steady, "boundary": crossing}.items():
        if values:
            pacing_groups[name] = dict(distribution(values, units_per_ms=1_000_000),
                                       over_16_7_ms=sum(ns > 16_700_000 for ns in values),
                                       over_33_3_ms=sum(ns > 33_300_000 for ns in values))
    pacing = (sum(group["over_16_7_ms"] for group in pacing_groups.values()) <= len(intervals) // 20
              and sum(group["over_33_3_ms"] for group in pacing_groups.values()) <= len(intervals) // 100
              and max(crossing) <= 50_000_000)
    if pacing != data["pacing_met"]:
        raise ValueError("reported pacing disagrees with the frame trace")
    vram = re.search(r"\bdedicated_video_memory_bytes=(\d+)\b", header)
    aa = re.search(r"\bactive_aa=(\w+)", header)
    return dict(data, dedicated_video_memory_bytes=int(vram[1]) if vram else None,
                active_aa=aa[1] if aa else None, adapter=renderer[1], backend=renderer[2], surface_format=renderer[3],
                intervals_by_residency=pacing_groups, measured_seconds=elapsed,
                longest_residency_gap_seconds=longest_gap_ns / 1e9)


def compile_driver(root, driver):
    framework = Path(os.environ["SystemRoot"]) / "Microsoft.NET"
    compiler = next((path for name in ("Framework64", "Framework")
                     if (path := framework / name / "v4.0.30319/csc.exe").is_file()), None)
    if compiler is None:
        raise RuntimeError("Windows .NET Framework C# compiler missing")
    compile_result = subprocess.run([compiler, "/nologo", "/optimize+", f"/out:{driver}",
                    root / "tools/NativeDistrictWindow.cs"])
    if compile_result.returncode:
        raise RuntimeError(f"Windows benchmark driver compilation failed ({compile_result.returncode})")


def run_pair(exe, root, output, seconds, resolutions, runs):
    cases = output.parent / (output.stem + "-runs")
    cases.mkdir()
    # The portable kit carries the driver built from its own source revision.
    driver = root / "tools/NativeDistrictWindow.exe"
    if not driver.is_file():
        driver = (cases / "NativeDistrictWindow.exe").resolve()
        compile_driver(root, driver)
    failed = 0
    for width, height in resolutions:
        folder = cases / f"{width}x{height}"
        log = folder.with_suffix(".log")
        row = {"size": [width, height], "props": REFERENCE_PROPS, "evidence": folder.relative_to(output.parent).as_posix()}
        try:
            with log.open("xb") as dest:
                process = subprocess.run([driver, exe, root / "assets", folder.resolve(), "50", str(REFERENCE_PROPS),
                                          str(seconds), str(width), str(height)], cwd=root,
                                         stdout=dest, stderr=subprocess.STDOUT)
            row["exit_code"] = process.returncode
            row.update(inspect_run(folder, log, seconds, row["size"], require_memory=True))
            if row["props"] != REFERENCE_PROPS:
                raise ValueError("mismatched native prop count")
            row["district_contents"] = district_workload(folder / "assets", REFERENCE_PROPS, require_street_lamps=True)
            row["asset_sha256"] = asset_hashes(folder / "assets")
            if runs and "asset_sha256" in runs[0] and any(
                    row[key] != runs[0][key] for key in ("adapter", "backend", "surface_format", "dedicated_video_memory_bytes", "active_aa", "asset_sha256")):
                raise ValueError("the two runs used different graphics devices, formats or assets")
            if row.get("memory_met") is False:
                plateau = row.get("memory_plateau") or {}
                if plateau.get("asset_counters_bounded") is False:
                    raise ValueError("late asset counts or bytes exceeded the warmed ceiling")
                raise ValueError("native memory growth exceeded the district budget")
            if not row["pacing_met"]:
                frame = row["intervals"]
                change = row["crossing_intervals"]
                raise ValueError(
                    f"native frame pacing exceeded the district budget "
                    f"(p95 {frame['p95_ms']:.3f}/16.7 ms, p99 {frame['p99_ms']:.3f}/33.3 ms, "
                    f"longest crossing {change['max_ms']:.3f}/50.0 ms)"
                )
            if process.returncode:
                raise ValueError(f"native driver exited with status {process.returncode}")
            print(f"{width}x{height}: {row['legs']} legs, p99 {row['intervals']['p99_ms']:.3f} ms", flush=True)
        except (OSError, ValueError, KeyError, TypeError) as error:
            row["error"] = str(error)
            print(f"{width}x{height}: {error}", flush=True)
            failed += 1
        runs.append(row)
    return failed
