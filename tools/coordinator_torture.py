"""Kill real native save writers and recover in independent processes.

Actual public GameHost, input boundary, background worker and GPU publication certificate.
All files stay in unique phase-4 artifact roots; no owner-profile saves are used.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import queue
import random
import shutil
import subprocess
import threading
import time
import uuid

from local_verification_lock import verification_lock

ROOT = Path(__file__).resolve().parent.parent
PROBE = "acceptance::coordinator::coordinator_process_probe"
FILES = tuple("data/tests/public-persistence/saves/"+name for name in ("demo.save", "demo.bak1", "demo.bak2"))
HIDDEN = {"creationflags": subprocess.CREATE_NO_WINDOW} if os.name == "nt" else {}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sources():
    import desktop_acceptance as d
    return d.sources()


def environment(root, mode, gate=0):
    result = {k:v for k,v in os.environ.items() if not k.startswith("UBE_")}
    result.update(UBE_COORD_PROBE_ROOT=str(root), UBE_COORD_PROBE_MODE=mode,
                  UBE_COORD_PROBE_GATE=str(gate))
    return result


def command(executable):
    return [str(executable), "--ignored", "--exact", PROBE, "--nocapture", "--test-threads=1"]


def run_probe(executable, root, mode, log, gate=0):
    result = subprocess.run(command(executable), cwd=ROOT, env=environment(root, mode, gate),
                            capture_output=True, timeout=60, **HIDDEN)
    log.write_bytes(result.stdout + result.stderr)
    if result.returncode:
        raise RuntimeError(f"{mode} failed ({result.returncode}): {log}")
    return result.stdout.decode("utf-8", errors="strict")


def messages(output, marker):
    result = []
    for line in output.splitlines():
        if marker in line:
            result.append(json.loads(line.split(marker, 1)[1]))
    return result


def build(profile, folder):
    args = ["cargo", "test", "-p", "engine-persistence", "--features", "playtest-headless,asset-tools", "--lib", "--no-run", "--locked",
            "--offline", "--message-format=json"]
    if profile == "release":
        args.append("--release")
    result = subprocess.run(args, cwd=ROOT, capture_output=True, **HIDDEN)
    (folder / "build.jsonl").write_bytes(result.stdout)
    (folder / "build.stderr.log").write_bytes(result.stderr)
    if result.returncode:
        raise RuntimeError(f"{profile} probe build failed: {folder / 'build.stderr.log'}")
    executables = []
    for line in result.stdout.decode().splitlines():
        item = json.loads(line)
        if (item.get("reason") == "compiler-artifact" and item.get("executable")
                and item["target"]["name"] == "engine_persistence" and item["profile"]["test"]):
            executables.append(Path(item["executable"]))
    if len(executables) != 1:
        raise RuntimeError(f"expected one native test executable, got {executables}")
    return executables[0]


def select_points(events, count, seed):
    # Cover every before/after sync, create, flush, rotation, replacement and cleanup.
    mandatory = {item["index"] for item in events
                 if item["label"].split(":", 1)[0] in
                 {"create", "flush", "sync", "replace", "remove"}}
    for label in ("lock", "open", "read", "write", "close"):
        for phase in ("before", "after"):
            mandatory.add(next(item["index"] for item in events
                               if item["label"].split(":", 1)[0] == label
                               and item["phase"] == phase))
    if len(mandatory) > count:
        raise RuntimeError(f"{count} kills cannot cover the {len(mandatory)} required boundaries")
    rest = sorted({item["index"] for item in events} - mandatory)
    random.Random(seed).shuffle(rest)
    points = sorted(mandatory | set(rest[:count-len(mandatory)]))
    if len(points) != count:
        raise RuntimeError("not enough distinct kill boundaries")
    return points


def kill_at(executable, root, gate, log):
    process = subprocess.Popen(command(executable), cwd=ROOT,
                               env=environment(root, "write", gate),
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, **HIDDEN)
    incoming = queue.Queue()

    def collect():
        with log.open("xb") as handle:
            for line in iter(process.stdout.readline, b""):
                handle.write(line)
                handle.flush()
                incoming.put(line.decode("utf-8", errors="replace"))
        incoming.put(None)

    reader = threading.Thread(target=collect, daemon=True)
    reader.start()
    observed = []
    blocked = False
    try:
        deadline = time.monotonic() + 60
        while True:
            line = incoming.get(timeout=max(0.01, deadline-time.monotonic()))
            if line is None:
                raise RuntimeError(f"writer exited before gate {gate}: {log}")
            if "COORD_IO " in line:
                observed.append(json.loads(line.split("COORD_IO ", 1)[1]))
            if f"COORD_GATE {gate}" in line:
                break
        if process.poll() is not None:
            raise RuntimeError("writer not live at kill gate")
        if gate > 1:
            output = run_probe(executable, root, "blocked", log.with_name("locked-reader.log"))
            assert "COORD_LOCK_BLOCKED" in output
            blocked = True
        process.kill()
        exit_code = process.wait(timeout=10)
        if exit_code == 0:
            raise RuntimeError("forcibly terminated writer unexpectedly returned success")
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=10)
        process.stdin.close()
        reader.join(timeout=5)
        process.stdout.close()
    if reader.is_alive():
        raise RuntimeError("writer output reader did not finish")
    assert observed[-1]["index"] == gate
    return observed, blocked, exit_code


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kills-per-profile", type=int, default=50)
    parser.add_argument("--seed", type=int, default=20261117)
    parser.add_argument("--profiles", nargs="+", choices=["debug","release"], default=["debug","release"])
    args = parser.parse_args()
    folder = ROOT / "artifacts" / "phase-4" / f"coordinator-torture-{uuid.uuid4().hex}"
    folder.mkdir()
    receipt = {"storage_component_only": False, "runtime_publication_certified": True, "power_cut_certified": False,
               "seed": args.seed,"requested_profiles":args.profiles, "profiles": {}, "status": "RUNNING"}
    (folder / "acceptance.json").write_text(json.dumps(receipt, indent=2))
    print(f"COORD_TORTURE_ROOT {folder}", flush=True)
    os.environ["CARGO_INCREMENTAL"] = "0"
    with verification_lock():
        source = sources()
        for profile in args.profiles:
            profile_root = folder / profile
            profile_root.mkdir()
            executable = build(profile, profile_root)
            binary_sha = sha(executable)
            seed_root = profile_root / "seed"
            seed_root.mkdir()
            run_probe(executable, seed_root, "seed", profile_root / "seed.log")
            seed_hashes = {name: sha(seed_root / name) for name in FILES}
            baseline = profile_root / "baseline"
            shutil.copytree(seed_root, baseline)
            baseline_output = run_probe(executable, baseline, "write", profile_root / "baseline.log")
            for name in ("expected-4.json", "expected-4.rgba"):
                shutil.copyfile(baseline / name, seed_root / name)
            events = messages(baseline_output, "COORD_IO ")
            assert [item["index"] for item in events] == list(range(1, len(events)+1))
            points = select_points(events, args.kills_per_profile, args.seed + (profile == "release"))
            replacements = {item["label"]: item["index"] for item in events
                            if item["label"].startswith("replace:") and item["phase"] == "after"}
            cases = []
            for number, point in enumerate(points, 1):
                case = profile_root / f"kill-{number:03d}-step-{point:03d}"
                shutil.copytree(seed_root, case)
                unrelated = case / "unrelated-user-data.txt"
                unrelated.write_bytes(b"must survive unchanged")
                observed, blocked, exit_code = kill_at(executable, case, point, case / "writer.log")
                assert observed == events[:point], (profile, point, "trace changed")
                output = run_probe(executable, case, "read", case / "recovery.log")
                actual = messages(output, "COORD_RECOVERED ")
                assert len(actual) == 1
                expected = [3, 2, 1]
                if point >= replacements["replace:demo.bak2"]:
                    expected = [3, 2, 2]
                if point >= replacements["replace:demo.bak1"]:
                    expected = [3, 3, 2]
                if point >= replacements["replace:demo.save"]:
                    expected = [4, 3, 2]
                assert actual[0]["generations"] == expected, (profile, point, actual, expected)
                assert actual[0]["source"] == "Primary"
                assert actual[0]["loaded_generation"] == max(expected)
                assert actual[0]["completed_tick"] == max(expected)*2
                assert actual[0]["full_snapshot_and_player_match"] and actual[0]["actual_gpu_pixels_match"] and actual[0]["all_records_privately_prepared"]
                assert not actual[0]["window_created"] and not actual[0]["physical_device_opened"]
                assert unrelated.read_bytes() == b"must survive unchanged"
                cases.append({"gate": events[point-1], "writer_exit": exit_code,
                              "live_lock_blocked_reader": blocked, "recovery": actual[0],
                              "files": {name: sha(case / name) for name in FILES},
                              "writer_log": sha(case / "writer.log"),
                              "reader_log": sha(case / "recovery.log"),
                              "loaded_rgba": sha(case / "reader-loaded.rgba"),
                              "loaded_png": sha(case / "reader-loaded.png")})
                if number % 10 == 0:
                    print(f"{profile}: {number}/{len(points)} killed writers recovered", flush=True)
            assert seed_hashes == {name: sha(seed_root / name) for name in FILES}
            assert binary_sha == sha(executable)
            receipt["profiles"][profile] = {"binary": str(executable), "binary_sha256": binary_sha,
                                             "trace": events, "cases": cases}
            (folder / "acceptance.json").write_text(json.dumps(receipt, indent=2))
        assert source == sources(), "compiled inputs changed during verification"
        receipt.update(status="PASS", source_sha256=source,
                       total_kills=sum(len(v["cases"]) for v in receipt["profiles"].values()))
        (folder / "acceptance.json").write_text(json.dumps(receipt, indent=2))
    print(f"COORD_TORTURE_PASS {receipt['total_kills']} {folder / 'acceptance.json'}", flush=True)


if __name__ == "__main__":
    main()
