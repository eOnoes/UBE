"""Exercise the portable Depot Row game on a disposable Windows Sandbox desktop."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import time
import tomllib
import uuid
from xml.etree import ElementTree as ET


def verify_settings_menu(results):
    foreign_log = (results / "settings-foreign.stdout.log").read_text()
    if ("source=Some(Backup1)" not in foreign_log or "game settings save failed" not in foreign_log
            or (results / "settings-foreign.toml").read_text().strip() != "damaged test settings"):
        raise RuntimeError("unidentified settings were not protected after backup recovery")
    buses = ("master", "music", "sfx", "ambient", "ui", "voice")
    mixes = {}
    phases = ("settings-first", "settings-restore", "settings-recovery")
    for generation, phase in enumerate(phases, start=1):
        log = (results / (phase + ".stdout.log")).read_text()
        if phase == "settings-recovery" and not all(marker in log for marker in (
                "settings checksum mismatch", "source=Some(Backup1)")):
            raise RuntimeError("damaged primary settings did not restore from the first backup")
        if "game settings cancelled" not in log or "game settings applied" not in log:
            raise RuntimeError(f"{phase}: missing native settings result")
        record = (results / (phase + ".toml")).read_text(encoding="utf-8")
        if f"# generation {generation}" not in record.splitlines()[:6]:
            raise RuntimeError(f"{phase}: incorrect saved settings generation")
        if "saved volume settings could not reach audio output" in log:
            raise RuntimeError(f"{phase}: the active audio output rejected the mix")
        settings = tomllib.loads(record)
        if settings["input"]["pointer"]["invert_y"] != (phase == "settings-first"):
            raise RuntimeError(f"{phase}: incorrect saved mouse preference")
        mix = settings["audio"]
        for index, bus in enumerate(buses):
            steps = index if phase == "settings-restore" else index + 1
            expected = 1.0 - 0.05 * steps
            if not math.isclose(mix[bus], expected, rel_tol=0, abs_tol=0.00001):
                raise RuntimeError(f"{phase}: expected {bus} at {expected}, got {mix[bus]}")
        mixes[phase] = mix
    (results / "volume-settings.json").write_text(json.dumps(mixes, indent=2))


def verify_silent_game(results, expect_recovery):
    service = (results / "audio-service.txt").read_text().strip()
    if service != "Stopped":
        raise RuntimeError(f"guest audio service state: {service}")
    receipt = {"audio_service": service}
    for phase, outcome in [("native", "Saved"), ("native-restore", "Loaded")]:
        log = (results / f"{phase}.stdout.log").read_text()
        silent = log.find("audio output unavailable; continuing silently and retrying")
        active = log.find("audio initialized output=Some(")
        recovery = expect_recovery and phase == "native-restore"
        if silent < 0 or (active >= 0) != recovery or (recovery and active < silent):
            raise RuntimeError(f"{phase}: unavailable audio output was not verified")
        events = [json.loads(line.removeprefix("PERSISTENCE_INPUT "))
                  for line in (results / f"{phase}.stderr.log").read_text().splitlines()
                  if line.startswith("PERSISTENCE_INPUT ")]
        event = next((e for e in events if e.get("kind") == "event"
                      and f"Ok({outcome} {{" in e["event"] and "generation: 1," in e["event"]), None)
        if event is None:
            raise RuntimeError(f"{phase}: missing successful generation-one {outcome} event")
        receipt[outcome.lower()] = event
    if expect_recovery:
        if "Native game continued after its audio output reopened" not in (results / "steps.log").read_text():
            raise RuntimeError("missing gameplay confirmation after audio device recovery")
        restore_log = (results / "native-restore.stdout.log").read_text()
        opened = restore_log.index("audio initialized output=Some(")
        if "footstep playback requested" not in restore_log[opened:]:
            raise RuntimeError("no native footstep admission after output reopened")
        receipt["reopened_while_running"] = True
        receipt["footstep_admitted_after_recovery"] = True
    slot = (results / "native-saved.bin").read_bytes()
    if not slot:
        raise RuntimeError("native save slot is empty")
    from persistence_desktop_check import verify_save_restore
    receipt["native_state"] = verify_save_restore(results / "native-saved.bin", results / "native-resaved.bin",
                                                 results / "native-restore.stdout.log", results / "native-backup.bin")
    receipt["save_sha256"] = hashlib.sha256(slot).hexdigest()
    (results / "silent-game.json").write_text(json.dumps(receipt, indent=2), encoding="utf-8")


def verify_graphics_recovery(results):
    notice = (results / "graphics-dialog.txt").read_text(encoding="utf-8-sig")
    detail = (results / "graphics-failure.log").read_text(encoding="utf-8-sig")
    stderr = (results / "graphics-failure.stderr.log").read_text(encoding="utf-8-sig")
    def snapshot(name):
        lines = (results / name).read_text(encoding="utf-8-sig").splitlines()
        return dict(line.split("\t", 1) for line in lines)
    before = snapshot("graphics-before.tsv")
    after = snapshot("graphics-after.tsv")
    if before != after or not {"settings.toml", "saves\\package-check.save"}.issubset(before):
        raise RuntimeError("graphics failure altered the saved profile")
    if "could not find a usable DirectX 12 graphics adapter" not in notice or "game-0.log" not in notice:
        raise RuntimeError("native error dialog did not identify DirectX 12 and the active game log")
    expected = "Graphics startup failed: failed to select a DirectX 12 adapter"
    if expected not in detail or expected not in stderr:
        raise RuntimeError("graphics initialization cause missing from fatal diagnostics")
    if "panicked at" in stderr or "PERSISTENCE_INPUT " in stderr:
        raise RuntimeError("unavailable graphics reached gameplay or the panic hook")
    report = (results / "native-exit-report.txt").read_bytes()
    retained = results / "proof/profile/ube-examples/persistence/logs/native-exit-0.txt"
    notice = (results / "native-exit-dialog.txt").read_text()
    if (report != retained.read_bytes() or b"Windows exit code: 0xC0000005" not in report
            or "0xC0000005" not in notice or "native-exit-0.txt" not in notice):
        raise RuntimeError("native incident dialog and retained report differ from the test exit")
    restored = (results / "graphics-relaunch.stdout.log").read_text()
    if "renderer initialized" not in restored or "startup settings recovery status=Loaded" not in restored:
        raise RuntimeError("the next native launch did not restore graphics and settings")


def verify_bindings(results):
    baseline = tomllib.loads((results / "bindings-original.toml").read_text(encoding="utf-8"))
    row = next(r for r in baseline["input"]["bindings"] if r["context"] == "gameplay" and r["action"] == "demo.save")
    if row["bindings"] != [{"Key": "F6"}]:
        raise RuntimeError("unexpected default save binding")
    row["bindings"] = [{"Key": "P"}, {"Key": "U"}, {"GamepadButton": "West"},
                       {"GamepadAxis": {"axis": "RightTrigger", "direction": "Positive"}}]
    for phase, count in [("bindings-first", 3), ("bindings-restore", 2)]:
        profile = tomllib.loads((results / (phase + ".toml")).read_text(encoding="utf-8"))
        if profile != baseline:
            raise RuntimeError(f"{phase}: saved bindings or unrelated preferences differ")
        events = [json.loads(line.removeprefix("PERSISTENCE_INPUT ")) for line in
                  (results / (phase + ".stderr.log")).read_text().splitlines() if line.startswith("PERSISTENCE_INPUT ")]
        if sum(e.get("save_pressed") is True for e in events) != count:
            raise RuntimeError(f"{phase}: wrong live save action count")
    if (results / "bindings-first.toml").read_bytes() != (results / "bindings-restore.toml").read_bytes():
        raise RuntimeError("relaunch rewrote the saved profile")


def verify_display_menu(results):
    expected = {
        "display-first": ["Vsync", "Uncapped", "Mailbox", "Uncapped"],
        "display-fullscreen": ["Uncapped", "Vsync"],
        "display-windowed": ["Vsync"],
    }
    observations = {}
    for phase, requests in expected.items():
        log = (results / (phase + ".stdout.log")).read_text()
        modes = re.findall(r"requested_present=(\w+) actual_present=(\w+) presentation_fallback=(true|false)", log)
        if phase == "display-first":
            failed = log.index("game settings save failed")
            if log.index("requested_present=Mailbox") < failed:
                raise RuntimeError("failed save changed native presentation before retry")
        if [requested for requested, _, _ in modes] != requests:
            raise RuntimeError(f"{phase}: unexpected native presentation sequence {modes}")
        for requested, actual, fallback in modes:
            allowed = {"Vsync": {"Fifo", "FifoRelaxed"}, "Uncapped": {"Immediate", "Mailbox", "Fifo"}, "Mailbox": {"Mailbox", "Fifo"}}
            if actual not in allowed[requested] or (fallback == "true") != (requested != "Vsync" and actual == "Fifo"):
                raise RuntimeError(f"{phase}: inconsistent presentation status {(requested, actual, fallback)}")
        observations[phase] = modes
    (results / "display.json").write_text(json.dumps(observations, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--disable-vgpu", action="store_true",
                        help="exercise the guest without host graphics acceleration")
    parser.add_argument("--settings-menu", action="store_true", help="verify mouse and six volume settings across save, relaunch and backup recovery")
    parser.add_argument("--display-menu", action="store_true", help="verify live resolution, fullscreen and presentation plus restoration across game launches")
    parser.add_argument("--binding-menu", action="store_true", help="remap the native save action and verify the controls on relaunch")
    parser.add_argument("--graphics-unavailable", action="store_true",
                        help="disable the graphics backend for one native child, then relaunch and restore its save")
    audio_modes = parser.add_mutually_exclusive_group()
    audio_modes.add_argument("--no-audio-output", action="store_true",
                        help="stop audio in the disposable guest and exercise native save and restore")
    audio_modes.add_argument("--recover-audio-output", action="store_true",
                             help="restore guest audio after a silent native save/load and wait for live recovery")
    args = parser.parse_args()
    if args.binding_menu and any((args.settings_menu, args.display_menu, args.no_audio_output, args.recover_audio_output, args.graphics_unavailable)):
        # Windows can decline foreground activation after several successive native processes.
        # Give the input-routing scenario a fresh desktop and keep every check intact.
        primary = argparse.Namespace(**vars(args))
        primary.binding_menu = False
        run_guest(primary)
        args.output = args.output / "bindings"
        args.settings_menu = args.display_menu = args.no_audio_output = args.recover_audio_output = args.graphics_unavailable = False
    run_guest(args)


def run_guest(args):
    package = args.package.resolve(strict=True)
    meta = json.loads((package / "version.json").read_bytes())
    if meta["package"] != "engine-persistence":
        raise ValueError("the desktop scenario exercises the persistence game")
    cli = shutil.which("wsb")
    if not cli:
        raise ValueError("Windows Sandbox CLI is unavailable")
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9 ._-]{0,95}",meta["game"]):
        raise ValueError("invalid executable name")
    results = out / "guest"
    results.mkdir()
    driver = out / "driver"
    driver.mkdir()
    shutil.copyfile(Path(__file__).with_name("package_guest_check.cmd"), driver / "check.cmd")
    compiler = Path(os.environ["SystemRoot"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    subprocess.run([str(compiler), "/nologo", "/optimize+", "/reference:System.ServiceProcess.dll", f"/out:{driver / 'window.exe'}",
                    str(Path(__file__).with_name("PackageGuestWindow.cs")),
                    str(Path(__file__).with_name("PackageGuestDisplay.cs")),
                    str(Path(__file__).with_name("PackageGuestBindings.cs")),
                    str(Path(__file__).with_name("PackageGuestGraphics.cs"))], check=True)
    config = ET.Element("Configuration")
    for setting in ("Networking", "ClipboardRedirection", "AudioInput", "VideoInput", "PrinterRedirection"):
        ET.SubElement(config, setting).text = "Disable"
    ET.SubElement(config, "vGPU").text = "Disable" if args.disable_vgpu else "Enable"
    folders = ET.SubElement(config, "MappedFolders")
    for source, dest, readonly in [(package, r"C:\Package", True),
                                   (driver, r"C:\Check", True),
                                   (results, r"C:\Results", False)]:
        folder = ET.SubElement(folders, "MappedFolder")
        ET.SubElement(folder, "HostFolder").text = str(source)
        ET.SubElement(folder, "SandboxFolder").text = dest
        ET.SubElement(folder, "ReadOnly").text = str(readonly).lower()
    # The guest runs the shipped game directly. It needs no script interpreter
    # extensions, test libraries, source tree or changes to its execution policy.
    ET.SubElement(ET.SubElement(config, "LogonCommand"), "Command").text = (
        rf'cmd.exe /d /c C:\Check\check.cmd "{meta["game"]}"'
        + (" recover" if args.recover_audio_output else " silent" if args.no_audio_output else ' ""')
        + (" settings" if args.settings_menu else ' ""')
        + (" display" if args.display_menu else ' ""')
        + (" bindings" if args.binding_menu else ' ""')
        + (" unavailable" if args.graphics_unavailable else ""))
    xml = ET.tostring(config, encoding="unicode")
    (out / "check.wsb").write_text(xml, encoding="utf-8")
    session = str(uuid.uuid4())
    (out / "session.txt").write_text(session, encoding="ascii")
    # Operate only on this new session. Never stop another Sandbox environment.
    with (out / "controller.log").open("w", encoding="utf-8") as log:
        try:
            subprocess.run([cli, "start", "--id", session, "--config", xml, "--raw"],
                           stdout=log, stderr=subprocess.STDOUT, check=True, timeout=180)
            subprocess.Popen([cli,"connect","--id",session],stdout=log,stderr=subprocess.STDOUT)
            deadline = time.monotonic() + 240
            while not (results / "finished.txt").is_file() and time.monotonic() < deadline:
                time.sleep(1)
            if not (results / "finished.txt").is_file():
                raise TimeoutError("clean desktop did not return its acceptance result")
            code = int((results/"code.txt").read_text().strip())
            if code != 0:
                raise RuntimeError(f"clean Windows game exited {code}; see the guest logs")
            for phase in ("save","restore"):
                proof = json.loads((results / "proof" / (phase+".json")).read_bytes())
                if proof.get("passed") is not True or proof["game"]["carried"]!=1:
                    raise RuntimeError(f"guest {phase} failed")
                if args.disable_vgpu and proof.get("adapter") != "Microsoft Basic Render Driver":
                    raise RuntimeError(f"guest {phase} did not use WARP: {proof.get('adapter')}")
            frames = [json.loads(line.removeprefix("PERSISTENCE_INPUT "))
                      for line in (results / "native.stderr.log").read_text().splitlines()
                      if line.startswith("PERSISTENCE_INPUT ")]
            if not any(frame.get("kind") == "frame" and frame["tick"] > 0 for frame in frames):
                raise RuntimeError("native first launch did not reach a gameplay tick")
            if "Native game window closed normally" not in (results / "steps.log").read_text():
                raise RuntimeError("native window close was not verified")
            if args.graphics_unavailable:
                verify_graphics_recovery(results)
            if args.binding_menu:
                verify_bindings(results)
            if args.display_menu:
                verify_display_menu(results)
            if args.settings_menu:
                verify_settings_menu(results)
            if args.no_audio_output or args.recover_audio_output:
                verify_silent_game(results, args.recover_audio_output)
            user_files = json.loads((results / "uninstall.json").read_text(encoding="utf-8-sig"))
            profile = results / "proof/profile/ube-examples/persistence"
            for name in (r"saves\package-check.save", "settings.toml", r"logs\game-0.log"):
                if hashlib.sha256((profile / name).read_bytes()).hexdigest() != user_files[name].lower():
                    raise RuntimeError(f"post-uninstall profile did not reproduce guest hash for {name}")
            print(results / "uninstall.json")
        finally:
            subprocess.run([cli, "stop", "--id", session, "--raw"], stdout=log,
                           stderr=subprocess.STDOUT, timeout=90)


if __name__ == "__main__":
    main()
