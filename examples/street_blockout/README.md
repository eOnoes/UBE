# UBE movement course

Run from the repository root: `cargo run --release --bin engine-street-blockout`.

WASD move; hold right mouse to look; V changes camera; Space jumps; Ctrl/Z change stance. Third-person starts by default; the visible avatar is still a later engine milestone. Gold blocks provide a 20 cm curb and stairs up/down; green ramps demonstrate 30/60-degree slopes; the red block is a 50 cm obstacle. This is a test course, not game art.

The example depends only on the public engine facade and tracing for example diagnostics. It uses CharacterConfig with a custom 2.5 m/s walk speed, no audio, and scene/model assets produced together by `tools/generate_street_blockout.py`. Original procedural assets use the repository MIT license. `--no-step` disables autostep for the negative control; it must block the same curb.

Native verification: `python tools/street_smoke.py --executable target/release/engine-street-blockout.exe --output-dir artifacts/phase-2/character/release-street`. Run debug/release sequentially. The check exercises inspector edits/save/reload and the deprecated no-op physics feedback flag before walking, then requires the configured speed, curb/stair traversal and grounded descent. Disabling autostep must block traversal. Screenshots/telemetry are recorded under the output directory. Generic input/HUD and explicit eye heights remain later Phase 2 work.
