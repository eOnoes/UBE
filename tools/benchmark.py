"""Measure UBE's offscreen renderer or a populated, file-streamed neighborhood."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import subprocess
import sys

if __package__:
    from .district_soak import REFERENCE_PROPS, district_workload, run_pair as district_soak_pair
    from .native_district import run_pair as native_district_pair
else:
    from district_soak import REFERENCE_PROPS, district_workload, run_pair as district_soak_pair
    from native_district import run_pair as native_district_pair

ROOT = Path(__file__).resolve().parents[1]


def hardware():
    import ctypes
    import winreg

    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
        cpu = winreg.QueryValueEx(key, "ProcessorNameString")[0].strip()
    # Firmware labels can identify a guest even when its GPU and CPU report host names.
    system = {}
    for field, value in (("system_manufacturer", "SystemManufacturer"), ("system_model", "SystemProductName")):
        try:
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS") as bios:
                system[field] = winreg.QueryValueEx(bios, value)[0].strip() or None
        except OSError:
            system[field] = None

    class MemoryStatus(ctypes.Structure):
        _fields_ = [
            ("length", ctypes.c_uint32), ("load", ctypes.c_uint32),
            ("total_physical", ctypes.c_uint64), ("available_physical", ctypes.c_uint64),
            ("total_pagefile", ctypes.c_uint64), ("available_pagefile", ctypes.c_uint64),
            ("total_virtual", ctypes.c_uint64), ("available_virtual", ctypes.c_uint64),
            ("available_extended_virtual", ctypes.c_uint64),
        ]

    status = MemoryStatus()
    status.length = ctypes.sizeof(status)
    if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(status)):
        raise ctypes.WinError()
    ram_kib = ctypes.c_ulonglong()
    available = ctypes.windll.kernel32.GetPhysicallyInstalledSystemMemory(ctypes.byref(ram_kib))
    return {**system, "cpu": cpu, "logical_processors": os.cpu_count(), "os": platform.platform(),
            "physical_ram_bytes": status.total_physical,
            "installed_ram_bytes": ram_kib.value * 1024 if available else None}


def measure(exe, props, width, height, frames, warmup, profile):
    args = ["--props", str(props), "--width", str(width), "--height", str(height),
            "--frames", str(frames), "--warmup", str(warmup), "--staging-mib", "32",
            "--lights", "8", "--sun-cascades", "192", "--flashlight-shadow", "--sky", "--aa", "msaa4"]
    if profile:
        args.append("--profile")
    result = subprocess.run([exe, *args], cwd=ROOT, capture_output=True, text=True)
    if result.returncode:
        raise RuntimeError(f"{props} props at {width}x{height}: {result.stderr.strip()}")
    row = json.loads(result.stdout)
    hist = row["frame_time_histogram"]
    if (row["passed"] is not True or [row["props"], row["width"], row["height"]] != [props, width, height]
            or hist["samples"] != frames or sum(hist["counts"]) != frames):
        raise ValueError("Engine returned an incomplete or mismatched measurement")
    return row


PROP_COUNTS = (100, 1000, 5000, 20000)
RESOLUTIONS = ((1280, 720), (1920, 1080))
AGENT_COUNTS = (0, 10, 50, 100)


def verify_crossing_camera(data):
    camera = data["camera"]
    xs = camera["eye_x"]
    if (camera["path"] != "follow_crossing" or camera["eye_yz"] != [14, 21]
            or camera["target"] != [0, 0, -8] or len(xs) != data["frames"]
            or not xs or not all(math.isfinite(x) for x in xs)):
        raise ValueError("incomplete district camera path")
    # The scripted route starts in the west, turns in the east and west,
    # then stops just across the center line.
    if not (xs[0] < 0 and max(xs) >= 3.2 and min(xs) <= -3.2
            and xs.index(max(xs)) < xs.index(min(xs)) and 0 < xs[-1] < 1):
        raise ValueError("district camera did not complete the crossing route")
    events = data["crossing"]["frames"]
    if len(events) != 5:
        raise ValueError("district camera is missing a residency change")
    for event in events:
        index = event["tick"] - camera["first_tick"]
        if not 0 <= index < len(xs) or xs[index] != event["x"]:
            raise ValueError("district camera diverged from the player at a crossing")


def neighborhood_matrix(exe, output, frames, report):
    cases = output.parent / (output.stem + "-runs")
    cases.mkdir()
    failures = 0
    for props in PROP_COUNTS:
        for agents in AGENT_COUNTS:
            for width, height in RESOLUTIONS:
                name = f"{props}props-{agents}agents-{width}x{height}"
                folder = cases / name
                command = [exe, "assets", folder.resolve(), str(agents), str(props),
                           str(frames), str(width), str(height), "--streamed"]
                evidence = folder.relative_to(output.parent).as_posix()
                with (cases / (name + ".log")).open("x", encoding="utf-8") as log:
                    process = subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
                try:
                    data = json.loads((folder / "report.json").read_text(encoding="utf-8"))
                    if (data["scenario"] != "file_streamed_neighborhood"
                            or (data["props"], data["agents"], data["frames"]) != (props, agents, frames)
                            or data["size"] != [width, height] or data["complete_frame"]["samples"] != frames):
                        raise ValueError("mismatched neighborhood measurement")
                    verify_crossing_camera(data)
                    cascades = data["peak_shadow_draws"]["sun_cascades"]
                    if len(cascades) != 3 or not all(v > 0 for v in cascades) or data["peak_shadow_draws"]["flashlight"] <= 0:
                        raise ValueError("missing district shadow draws")
                    for change in data["crossing"]["frames"]:
                        if change["street_lamps"] != [4 * present for present in change["west_east"]]:
                            raise ValueError("live street lamps disagree with the resident districts")
                    contents = district_workload(folder / "assets", props, require_street_lamps=True)
                    row = dict(data, evidence=evidence, district_contents=contents)
                    if process.returncode or data["passed"] is not True:
                        row["passed"] = False
                        row["error"] = f"gameplay or rendering check failed (exit {process.returncode})"
                except (OSError, ValueError, KeyError, TypeError) as error:
                    row = {"props": props, "agents": agents, "size": [width, height], "passed": False,
                           "evidence": evidence, "error": f"exit {process.returncode}: {error}"}
                report["runs"].append(row)
                if "error" in row:
                    failures += 1
                    print(f"{name}  {row['error']}", flush=True)
                else:
                    pacing = "met" if row["pacing_targets_met"] else "missed"
                    print(f"{name}  p95 {row['complete_frame']['p95_ms']:.2f} ms"
                          f"  p99 {row['complete_frame']['p99_ms']:.2f} ms  pacing {pacing}", flush=True)
    return failures


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, help="Override the release executable for this workload")
    scenarios = parser.add_mutually_exclusive_group()
    scenarios.add_argument("--district-soak", type=int, metavar="SECONDS", nargs="?", const=900,
                           help="Run the 50-worker, 5,000-prop sustained route at 720p and 1080p (default 900 seconds each)")
    scenarios.add_argument("--native-district-soak", type=int, metavar="SECONDS", nargs="?", const=900,
                           help="Drive the native Windows game at both resolutions (default 900 seconds each)")
    scenarios.add_argument("--neighborhood", action="store_true",
                        help="Run two streamed districts with 0, 10, 50 and 100 moving workers")
    parser.add_argument("--output", type=Path, help="New JSON file, defaults to artifacts/bench/<UTC date-time>.json")
    parser.add_argument("--frames", type=int)
    parser.add_argument("--profile", action="store_true", help="Record CPU phases and available GPU pass timestamps")
    parser.add_argument("--warmup", type=int)
    args = parser.parse_args()
    native = args.native_district_soak is not None
    soak_seconds = args.native_district_soak if native else args.district_soak
    if soak_seconds is not None:
        program = "engine-neighborhood-check.exe"
        if not 10 <= soak_seconds <= 3600:
            parser.error("district soak requires 10..3600 seconds per resolution")
        if args.profile or args.warmup is not None or args.frames is not None:
            parser.error("the district soak measures elapsed seconds and warms up until workers move")
    elif args.neighborhood:
        program = "engine-neighborhood-check.exe"
        args.frames = 360 if args.frames is None else args.frames
        if not 320 <= args.frames <= 360:
            parser.error("neighborhood crossings require 320..360 measured frames")
        if args.profile or args.warmup is not None:
            parser.error("the neighborhood runner warms up until workers move; --profile and --warmup apply to the renderer")
    else:
        program = "engine-stress.exe"
        args.frames = 120 if args.frames is None else args.frames
        args.warmup = 30 if args.warmup is None else args.warmup
        if not (1 <= args.frames <= 36000 and 0 <= args.warmup <= 1000):
            parser.error("frames must be 1..36000 and warmup must be 0..1000")
    exe = (args.executable or ROOT / "target/release" / program).resolve(strict=True)
    stamp = datetime.now(timezone.utc)
    output = args.output or ROOT / "artifacts/bench" / stamp.strftime("%Y%m%dT%H%M%S%fZ.json")
    output.parent.mkdir(parents=True, exist_ok=True)
    report = {"started_utc": stamp.isoformat(), "hardware": hardware(),
              "executable_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(), "runs": []}
    if soak_seconds is not None:
        report.update(scenario="native_district_traversal" if native else "sustained_district_traversal", streamed_cells=2, props=REFERENCE_PROPS,
                      workers=50, requested_seconds=soak_seconds)
    elif args.neighborhood:
        report.update(scenario="file_streamed_neighborhood", streamed_cells=2,
                      agent_counts=AGENT_COUNTS, prop_counts=PROP_COUNTS)
    else:
        report.update(scenario="offscreen renderer", npc_count=0, streamed_cells=0)
    failures = 0
    with output.open("x", encoding="utf-8") as dest:
        try:
            if soak_seconds is not None:
                run_pair = native_district_pair if native else district_soak_pair
                failures = run_pair(exe, ROOT, output, soak_seconds, RESOLUTIONS, report["runs"])
                report["failed_cases"] = failures
            elif args.neighborhood:
                failures = neighborhood_matrix(exe, output, args.frames, report)
                report["failed_cases"] = failures
            else:
                for props in PROP_COUNTS:
                    for width, height in RESOLUTIONS:
                        row = measure(exe, props, width, height, args.frames, args.warmup, args.profile)
                        report["runs"].append(row)
                        print(f"{props:5} props {width}x{height}  p95 {row['frame_ms_p95']:.2f} ms"
                              f"  p99 {row['frame_ms_p99']:.2f} ms  max {row['frame_ms_max']:.2f} ms", flush=True)
            report["completed"] = True
        except (OSError, ValueError, KeyError, RuntimeError, KeyboardInterrupt) as error:
            report["completed"] = False
            report["error"] = str(error) or type(error).__name__
            raise
        finally:
            json.dump(report, dest, indent=2, allow_nan=False)
            dest.write("\n")
    print(output)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
