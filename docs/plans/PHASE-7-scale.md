# District scale and frame budgets

The upgrade targets a single-player urban neighborhood spanning two districts. The reference workload must exercise 50 active NPCs, the character motors and navigation, the camera, lighting, asset streaming and persisted changes. The development PC and the proposed Ryzen 5 / 32 GB system RAM / 8 GB GPU are separate results. Record exact hardware for each run.

## Baseline and measurement

At `0c433e1`, the offscreen stress executable drew deterministic static props, with optional local lights, sun cascades, sky and a flashlight. It timed synchronized CPU work through GPU completion at each scripted camera position. Its p95 and mean excluded warmup. The native runtime logged one-second FPS, mean and maximum inter-frame times. The existing reference benchmark parses those native intervals. The visible-character crowd diagnostic samples animation and skin uploads separately. None of those runs exercises a two-district game with active NPCs.

Build the release benchmark with `cargo build --release --locked -p engine-stress` and run `python tools/benchmark.py` from the repository root. The JSON under `artifacts/bench` records the executable hash, CPU, RAM, operating system, adapter, backend, extent and actual AA setting. Each of the four prop counts (100, 1,000, 5,000 and 20,000) runs at 720p and 1080p. All eight use the same lighting, shadow, staging and warmup settings. Percentiles use the sorted sample at zero-based index `min(floor(n × p / 100), n − 1)`, matching historical stress p95. Bins count disjoint intervals, with their upper bound included. The final bin counts frames over 50 ms. Startup, preflight and warmup are recorded separately. Open F3 in the native runtime for the last completed interval.

The fixture uses 32 MiB of draw staging and the engine's default 64 MiB uniform budget, divided among color and shadow views. The default 16 MiB staging pool exhausted its per-view capacity at 20,000 fully visible props with four shadow maps on the development adapter. A truncated render fails the benchmark. Report both the configured capacity and observed resource use.

## Implementation and exit evidence

1. Instrument the input, fixed update, command, physics, motor, navigation, animation, transform, extraction, culling, upload, pass and presentation stages. Record whether GPU pass timestamps are supported. Keep frame interval, CPU phase time and GPU pass time distinct. Add the optional Tracy integration without making profiling a runtime requirement.
2. Exercise a reproducible neighborhood route with 0, 10, 50 and 100 simulated agents, a fixed seed and both district crossings. Validate that agents tick, navigate and render. Record cell transitions, loading spikes, and raw times separately so a boundary hitch cannot disappear into a run-wide percentile.
3. Stream authored cell scenes in the background and commit within a measured budget. Use hysteresis at unload boundaries. Resolve assets, colliders and nav regions before exposing them to gameplay. Verify that a looted container and a placed object survive an unload, reload and process restart.
4. Make CPU, GPU and audio budgets configurable and visible. Measure real bottlenecks before changing culling, transform propagation, animation or LOD. Keep an optimization only after an equivalent before/after route and a visual or gameplay comparison.
5. Traverse both districts for 15 minutes, retaining measurements every 10 seconds. Verify that memory and retained asset counts plateau as previously visited cells unload. At 720p on the reference PC, require p95 ≤ 16.7 ms, p99 ≤ 33.3 ms and no transition over 50 ms. Repeat at 1080p and on the minimum hardware. Report windowed results separately from offscreen GPU completion.

Until the representative world and actor runs pass, the prop matrix is a renderer baseline. For this phase, author cells within roughly 5 km of the world origin. Origin rebasing remains deferred.

## Development PC measurements

Release DX12 run on AMD Ryzen 9 7900X 12-Core Processor, 127 GiB OS-visible physical RAM and NVIDIA GeForce RTX 4080 SUPER. Each row includes 120 measured frames after 30 warmup frames. The runs requested MSAA4 and reported the active mode as Msaa4. Stage budgets and individual startup times are in the JSON.

| Props | Resolution | p50 ms | p95 ms | p99 ms | Maximum ms | Frames over 50 ms |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 100 | 1280 × 720 | 0.55 | 0.93 | 0.97 | 0.98 | 0 |
| 100 | 1920 × 1080 | 0.61 | 0.95 | 1.02 | 1.06 | 0 |
| 1,000 | 1280 × 720 | 1.51 | 2.01 | 2.17 | 2.20 | 0 |
| 1,000 | 1920 × 1080 | 1.45 | 2.05 | 2.13 | 2.18 | 0 |
| 5,000 | 1280 × 720 | 5.05 | 5.43 | 5.64 | 5.93 | 0 |
| 5,000 | 1920 × 1080 | 5.04 | 5.43 | 5.49 | 5.65 | 0 |
| 20,000 | 1280 × 720 | 17.18 | 18.67 | 19.32 | 20.47 | 0 |
| 20,000 | 1920 × 1080 | 16.87 | 17.84 | 18.57 | 18.70 | 0 |

Artifacts: `artifacts/phase-7/frame-distribution-1795056198704/final/renderer-baseline.json`. This table covers static renderer props and zero agents. Measure individual frame phases before choosing an optimization for the most expensive row.

## CPU zones in Tracy

Local commit `5f42538` integrates the optional CPU profiler. The normal district build has no Tracy dependency. The profiling feature enables on-demand collection, manual lifetime and loopback-only connections. The Windows dependencies are included in the generated third-party notices. Regenerating the notices again with frozen inputs produced an identical file.

Build the native development route with both optional features. Setting `UBE_TRACY=1` makes this example attach the Tracy layer when it starts. With the variable absent, the same executable uses its ordinary renderer logging. A game can attach `engine::profiling::tracy_layer()` to its own tracing subscriber when it needs a capture.

```powershell
cargo build --release --locked -p engine-street --bin engine-neighborhood-check --features playtest-headless,profiling
$env:UBE_TRACY = '1'
```

Run the native window driver described below and connect Tracy 0.14.1 on loopback. With the upstream command-line tools, `tracy-capture -a 127.0.0.1 -o street.tracy -s 10` records ten seconds, and `tracy-csvexport street.tracy` exports zone counts and timings. Clear the variable after capturing. The optional Windows profiling build requests Tracy’s standard-clock fallback so it can start on guests without an invariant CPU timestamp counter. Each zone measures CPU time on its issuing thread. Costs within a parent zone also appear in that parent's inclusive time. The renderer's per-pass GPU timestamps report device execution separately. Use a regular release for the frame-budget benchmark.

In a network-isolated Windows guest the feature-enabled game ran without a listening socket by default. With the profiler explicitly enabled, the listener bound to 127.0.0.1, the official Tracy 0.14.1 capture and CSV export tools produced a real trace, and all 16 named engine CPU phase groups recorded positive durations. The paired control and enabled game both completed the native district traversal. A guest running the external Tracy tools also needs the matching Microsoft Visual C++ runtime, including `msvcp140_atomic_wait.dll`. The evidence is `artifacts/tracy-0.14.1/checks-timer/verified.json` in the profiling checkout.

## CPU phases and GPU passes

Add `--profile` to `python tools/benchmark.py` or to a single `engine-stress` invocation. In the output, `profile.cpu_wall_phases` divides the timed work into lighting, color draw preparation, instance upload, shadow preparation/upload/encoding, color and tone-map encoding (including timestamp resolution), and submission through GPU completion. Each phase reports its sample count, mean, p50, p95, p99 and maximum. The CPU submission wait can overlap GPU execution. Adding GPU times to CPU wall times would count some work twice.

On a timestamp-capable adapter, `profile.gpu_passes` reports the three sun cascades, flashlight, color and tone map whenever those passes actually run. The benchmark reads the timestamps after the measured loop. A device without the query feature still reports CPU phases and identifies the missing GPU data. Compare total frame time with profiling disabled for final before/after results.

The native F3 inspector samples GPU passes about once a second while visible, including the HUD/inspector draw pass when present. It polls for completion without blocking the render loop; closing F3 releases the profiling buffers. Window acquisition and presentation are outside the GPU pass timings. Native system-level trace coverage and measurements on the target PC remain open.

## Shadow submission cost

The 20,000-prop case at 720p exposed CPU shadow work. In the isolated before/after profile the combined shadow preparation, upload and command encoding averaged 11.07 ms before and 6.90 ms after. Color submissions retain deterministic opaque tie breaking and back-to-front transparency. Shadow-only submissions now group compatible casters in a single sort because their minimum depth is independent of order.

Six alternating pairs with profiling disabled measured 19.40 ms before and 13.26 ms after (median of per-run p95s). Four further alternating pairs compared the original uninstrumented executable with the final executable: 18.93 ms before and 14.71 ms after. Both retained all 20,000 props. Draw/triangle counts and captured pixels matched. Measurements used the same RTX 4080 SUPER at 1280 × 720, three sun cascades, shadowed flashlight, eight fixed lights, sky and four-sample AA. The fixture has no simulated agents.

All 61 moving-camera frames and the remaining dusk reference images matched the previously accepted captures in all four source/pack and debug/release combinations. The GPU test also cycled sample layouts, reused its asynchronous readback buffer and exercised a device without the timestamp feature. Native window presentation and minimum-spec results remain open.

Evidence in the phase-6b-gait worktree: `artifacts/phase-7/pass-profile-1795056820895/paired-sort/results.json`, `final-accept/profile-matrix.json` and `final-accept/verified.json` under the same milestone.

## Tracked memory budgets

Games choose advisory CPU, GPU and audio thresholds with `AppConfig::with_memory_budgets`. F3 reports current use, threshold and any overage. The runtime logs the first over-budget completed frame for each pool and rearms the warning after recovery. Offscreen game views use the same accounting, including render-target size and the active sample count. The memory table in `docs/UBE-GAME-BUILDER-GUIDE.md` lists coverage. Process and driver measurements remain part of the soak exit evidence.

## Sustained district traversal

From the checkout root, build the windowless Windows benchmark and pass a fresh output directory to each run. The output directory's parent must exist.

```powershell
cargo build --release --locked -p engine-street --features playtest-headless --bin engine-neighborhood-check
.\target\release\engine-neighborhood-check.exe assets artifacts/soak-720p 50 5000 900 1280 720 --soak
```

To benchmark a PC at both reference resolutions, run `python tools/benchmark.py --district-soak` from the checkout after building the executable above. It runs the same 5,000 props and 50 animated workers for 900 seconds at each resolution, one run at a time. Use `--district-soak 30` for a rehearsal. A fresh aggregate under `artifacts/bench` records the executable hash, CPU, Windows version and system RAM. Each case includes the selected adapter, its DXGI dedicated video memory in bytes when available, active anti-aliasing, gameplay and memory results, and frame pacing. The tool hashes both district files and every staged asset and sidecar. It checks that inputs, adapter and anti-aliasing agree across the pair. A zero dedicated capacity is possible on integrated GPUs. Missing capacity is recorded as null.

The aggregate shows whole-run p50, p95, p99 and maximum frame time. Each of the four load and unload events has its own update/loading, rendering/wait and total distributions. For each event the slowest tick includes both timings from that same frame. These distributions use nearest rank as in the neighborhood runner. Adding the two recorded microsecond durations can understate a frame by less than two microseconds. The pacing verdict uses the native full-precision counts. Both resolutions retain functional failures. The 720p timing gate also affects the command’s exit status. The 1080p comparison records its own pacing verdict. A short rehearsal cannot establish a memory plateau.

With `--soak`, the number after the prop count is elapsed wall-clock seconds. Use 900 for the full measurement, or 30 to rehearse the route. The player crosses two loose-file districts until each one has actually left memory before reversing. Workers patrol nearby lanes. Every ten seconds the trace records both district markers, the number of moving workers, frames, crossings, private committed bytes, resident working set, asset counts and logical CPU/GPU asset bytes. The engine checks that all workers move during each full interval and that all worker meshes stay visible. Each interval is flushed to `samples.jsonl` so a failed run retains its history.

`frames.csv` records each simulation tick, the west and east residency markers, the transition flag, the update time including file readiness waits, and the time to render through GPU completion. The report counts complete frames over 16.7 and 33.3 ms and residency changes over 50 ms. Read `frame_budget.met` separately from the traversal and memory result. A windowed display can have additional presentation costs.

The full-run memory check uses seconds 60–180 as the warmed baseline and the final 180 seconds for the late trend. Logical asset counts and bytes must stay within their warmed high-water marks. The process-wide private-commit guard uses the resource churn test's tolerances for allocator and driver variation. Its peak allowance is 128 MiB over the warmed peak. Its final window allows a 32 MiB range and a growth slope up to 64 KiB/s. Short runs omit the plateau verdict. The working set is reported separately because Windows can page it in or out. Asset GPU bytes cover engine-managed asset storage. Use Windows per-process GPU counters for the driver footprint.


The dense 1080p district comparison used 20,000 props and 50 moving characters. With typed asset lookups bound once per pass and model poses retained during ID enrichment, median arrival loading in the repeated 45-second traversals fell from 22.644 to 19.175 ms. Arrival-frame p95 fell from 41.077 to 37.144 ms. The separate short-route comparison improved typical arrivals but had a higher median worst crossing. These are offscreen development-PC measurements. The checkpoint records the matched inputs, image check and individual run results.

## Windowed district measurement

From the repository root on the Windows PC being measured, use 100% display scaling and a desktop that fits the requested client sizes. Build once and run both resolutions with the same executable. Allow about 30 minutes for the two 15-minute traversals.

```powershell
cargo build --release --locked -p engine-street --features playtest-headless --bin engine-neighborhood-check
python tools/benchmark.py --native-district-soak
```

The command compiles the window driver with the local .NET Framework compiler. It records the CPU and RAM visible to Windows, adapter name, graphics backend, dedicated GPU bytes reported by DX12, active anti-aliasing, verified client sizes, frame and crossing times, and executable and district asset hashes. Each run keeps its original CSV and console log alongside the combined JSON under `artifacts/bench`. The command returns a failure if either route fails, the frame trace disagrees with its summary, or either resolution misses the pacing budget. Use `--native-district-soak 45` for a short rehearsal. Record whether the result came from a guest or a physical PC. If the driver does not report dedicated memory, supply the GPU memory separately when reporting minimum-hardware coverage. Both district modes measure asset counts and process memory. A current native run stores one flushed row in `native-memory.jsonl` at startup and approximately every ten seconds. Each row includes the fixed tick, completed legs, loaded districts, process private bytes and working set, live and cached assets, and logical CPU/GPU asset bytes. Logical asset bytes exclude driver allocations. The native run also writes `native-assets.csv` with asset counters on every fixed tick. For the 900-second check it compares the final three minutes with minutes one through three. Within each of the four district transitions, the change tick and the subsequent steady ticks have separate ceilings. All eight combinations need warm and late observations. One-tick changes and steady leaks therefore count even between process samples. The private-memory thresholds match the offscreen route. The Python verifier checks tick continuity, reconstructs each ceiling and cross-checks every periodic memory snapshot against its exact tick. A rehearsal reports a null `memory_plateau`. Historical timing-only captures remain readable. The current benchmark command requires an executable that records both the periodic measurements and the fixed-tick asset trace.

The driver checks the client area and sends A/D and close messages only to its own launched window. The startup log identifies the adapter, backend, surface dimensions and presentation mode. The timer samples consecutive successful calls to present a game frame. This includes the CPU, render-queue backpressure and Windows scheduling between submissions. Physical scanout latency requires an external display measurement. The game streams frame records through a bounded 256 KiB buffer during measurement and calculates exact percentiles after timing ends. The file `native-frames.csv` retains nanosecond intervals, the latest fixed tick, district residency changes and drawn geometry. A skipped surface frame extends the next interval. Check `route_passed` and `pacing_met` separately in `native.json`. The game tracks movement for every worker. Visible skinned counts vary with the player view and culling. Run on idle hardware and label virtualized results separately.

The native route requires a completed leg at least once every ten seconds and checks each worker for displacement in every complete ten-second window. It requests the intended A/D key again when the live action state loses it. The report records the number of retries and complete movement windows. A failed traversal retains its elapsed frame trace.

The 900-second paired native reference passed both resolutions on the development RTX 4080 SUPER through an accelerated Windows guest. The 720p case had 321,986 frame intervals and the 1080p case had 316,085. Each completed 396 legs and 793 residency changes. The 720p and 1080p p99 intervals were 4.823 ms and 4.948 ms. Their longest crossing intervals were 12.633 ms and 14.556 ms. See the [integrated checkpoint](../phase-5-checkpoint.md) for the raw CSV and hardware scope.

A repeat after correcting the walking motor completed 409 legs at 720p and 406 at 1080p. All 50 characters moved throughout each sampled window. The 720p and 1080p p99 frame intervals were 4.635 and 4.779 ms, with longest streaming-change intervals of 13.174 and 14.172 ms. One 720p frame away from a transition took 73.457 ms. The 1080p trace had no intervals above 50 ms. Raw CSVs and executable/asset hashes are in `artifacts/phase-7/patrol-floor-1795108838211`. These are accelerated guest measurements on the development GPU.

The public command also passed a 45-second rehearsal at both sizes on the corrected engine. Each completed 20 legs and 41 streaming changes. Its new startup diagnostics reported the selected DX12 adapter and active anti-aliasing mode (Off). The accelerated guest reported 33,937,162,240 dedicated video-memory bytes. This is the capacity DXGI exposed inside the guest. For a physical memory-capacity claim, collect the report directly on that PC. The CLI run and independent CSV/asset hash verification are in `artifacts/phase-7/native-cli-1795109325743`.

The 900-second pair after fixing district cache ownership passed the fixed-tick and process memory checks at both sizes. Each route recorded 818 residency changes and all 50 characters kept moving. The 1080p p99 was 4.730 ms and its slowest crossing took 12.398 ms. The 720p p99 was 4.471 ms, but three crossings took 56.342, 65.814 and 55.813 ms around elapsed second 525. The 720p timing gate remains open. Both raw route traces and the independent reconstruction are under `artifacts/phase-7/native-tick-memory-1795115876419`. A separate 45-second instrumented pair measured typical scene publication at 3.4–4.3 ms and reproduced none of the three spikes. Their cause remains undetermined.

A local transfer kit for the physical reference or minimum PC is available at `artifacts/phase-7/native-tick-memory-1795115876419/UBE-District-Reference.zip` (SHA-256 `b6e69cd3b49754dc4f2a7955b5e34c6fd3ae12a3c2cadf322f011c7ee7d11e8b`). Extract the full folder on a Windows PC with Python 3.11+, the .NET Framework compiler and the x64 Visual C++ runtime, then run `Run District Check.cmd`. It measures both resolutions for 15 minutes each. A clean guest launched the kit from a writable folder with spaces, completed 20 legs at each resolution in rehearsal mode, and regenerated matching measurements from both raw traces. File hashes, case counts and the archive digest are in the sibling `reference-kit-check/verified.json`. A physical target-PC result is still outstanding.

## Long-run crossing diagnosis

The diagnostic executable ran for 15 minutes at each resolution on the accelerated development guest. File hashes, adapter, backend, surface format, anti-aliasing, presentation mode, worker count and prop count matched the earlier run with three 720p crossing spikes. The diagnostic build adds timing measurements around publication and rendering. Each route completed 409 legs and 818 changes with all 50 NPCs moving. The independent reconstruction verified the frame trace, fixed-tick asset counters and all 90 process-memory samples per resolution.

| Client size | p95 frame | p99 frame | Slowest crossing | Slowest other frame |
| --- | ---: | ---: | ---: | ---: |
| 1280 × 720 | 3.99 ms | 4.84 ms | 13.96 ms | 14.40 ms |
| 1920 × 1080 | 4.72 ms | 5.87 ms | 17.51 ms | 31.75 ms |

Typical scene publication took 4.27–4.44 ms on loads and 3.49–3.64 ms on unloads. Inserting the district, capturing its baseline and calculating its content hash each took about 1.0–1.2 ms at the median. These are nested measurements inside publication. No crossing exceeded 50 ms in this pair. The earlier spikes remain unexplained. A fresh run using the regular release executable is queued after the current native audio checks. Raw frames and the hardware/workload comparison are in `artifacts/phase-7/crossing-attribution-1795119063111`.

## Regular release district recheck

The uninstrumented neighborhood executable, built from the integrated authored-emitter
sources at `a344cd2`, completed two 15-minute runs in a Windows guest on the
development Ryzen 9 7900X and RTX 4080 SUPER. Both runs used the same 5,000 props,
50 moving workers, asset hashes, presentation policy and route configuration as
the earlier crossing investigation.

| Resolution | Route legs | District changes | Frame p95 | Frame p99 | Slowest crossing | Slowest other frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1280 × 720 | 408 | 818 | 3.90 ms | 4.67 ms | 14.48 ms | 10.90 ms |
| 1920 × 1080 | 409 | 818 | 4.33 ms | 5.20 ms | 15.54 ms | 12.83 ms |

Both runs passed the route, frame-time, crossing and memory limits. Each supplied
90 process memory samples. The late private-memory ranges were 1.98 MiB and
2.11 MiB respectively. The raw frame records contain zero intervals above 50 ms.
The earlier cluster of three slow crossings at 720p remains in the historical
results. This recheck did not identify its cause. The Ryzen 5 / 32 GB / 8 GB
physical reference is still unmeasured.

In the integrated checkout, `artifacts/phase-7/integrated-district-reference-1795120610858` contains the
source and executable fingerprints, the raw CSV and memory files, the independent
reconstruction, and `comparison.json` for the same-configuration comparison.

## District timing with clip events and street impacts

The regular release with clip events and spatial crate impacts completed both
900-second district runs on the development Ryzen 9 7900X and RTX 4080 SUPER in
a Windows guest. The verifier matched the route configuration and asset hashes
to the earlier ordinary and instrumented comparisons. Both runs exercised
5,000 props and 50 moving workers.

| Resolution | Route legs | District changes | Frame p95 | Frame p99 | Slowest crossing | Slowest other frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1280 × 720 | 408 | 817 | 3.92 ms | 4.69 ms | 14.86 ms | 16.13 ms |
| 1920 × 1080 | 409 | 818 | 4.16 ms | 4.99 ms | 17.91 ms | 9.02 ms |

The frame and memory checks passed at both resolutions. All 647,098 timed
frame intervals stayed below 50 ms. Each resolution had 90 process memory
samples. Late private-memory ranges were 3.18 MiB and 2.19 MiB, and the
per-tick asset counts remained bounded. The three over-budget crossings in
the earlier 720p run retain their original evidence.

The measured executable's SHA-256 is
`c7064bf0a988878464a11fae2a730d3845f276707319ffa2fe67d4fd891f28f5`.
The integrated evidence directory is
`artifacts/phase-7/clip-events-district-1795125703535`. It contains the
source fingerprints, raw frame and memory traces, `windows-900/independent.json`
and `comparison.json`. The Ryzen 5, 32 GB RAM, 8 GB GPU target still requires
a physical run.

The portable `UBE-District-Reference.zip` in that evidence directory includes
the measured executable and the target-specific third-party notices. The archive
SHA-256 is `8e5085a5721d676424ec059bc94791626c478b39c6016bb02192ce964b019074`.
A separate Windows guest ran its batch launcher from a path containing spaces.
Both 45-second rehearsals passed with 20 route legs each, 40 and 41 residency
changes, and 2,677 fixed-tick asset observations per resolution. The package
uses Python 3.11 or later. See `reference-kit-check/verified.json` for the
file hashes and reconstructed case results.

## Vertex-painted asset build on the development PC

Release `f0ece53` completed both 900-second runs with 5,000 props and 50 moving
workers. The comparison matched the previous clip-event build’s input assets,
route, adapter, presentation mode and antialiasing. Values below are
milliseconds. The last column measures frames with a district residency change.

| Resolution | Frame p95, previous → current | Frame p99, previous → current | Slowest crossing, previous → current |
| --- | ---: | ---: | ---: |
| 1280 × 720 | 3.92 → 4.02 | 4.69 → 4.82 | 14.86 → 16.05 |
| 1920 × 1080 | 4.16 → 4.37 | 4.99 → 5.27 | 17.91 → 15.28 |

The new runs recorded 818 residency changes each. Both passed the pacing and
memory checks. With the same three assets live and the scene cache empty,
tracked CPU asset storage rose from 1,677,071 to 1,850,991 bytes and GPU asset
storage from 1,860,760 to 2,034,680 bytes. Each pool grew by 173,920 bytes.
Both transient one-entry cache states showed the same difference. Late process
private-memory ranges were 2.53 MiB at 720p and 2.86 MiB at 1080p.

These are paired observations of two releases on the Ryzen 9 7900X and RTX 4080
SUPER Windows guest. Other engine changes also landed between the releases.
The binary SHA-256 is `8c8362e3814802c97f227bfabf5afdede53f45bfcae54f2590d38bf8fdfecb0f`.
Raw traces, independent reconstruction and both sets of pool sizes are under
`artifacts/phase-7/painted-district-1795131775214`. The minimum-PC run remains open.

## Native renderer and audio memory samples

The native route previously captured Windows process memory and managed assets.
Its ten-second samples now include the inspector’s engine-managed CPU, GPU and
audio counters from the last successful presentation. Each row identifies the
presentation tick and the fixed tick at which Windows memory was sampled. The
pair report summarizes the observed peak, budget and above-budget samples per
pool. This preserves the distinction between an asset buffer, a render target,
process memory and the graphics card’s installed memory.

The reader accepts historical traces for retrospective comparison. Fresh native
runs require all three counters. It rejects stale presentations, missing pools
and any GPU reading too small to hold the requested native HDR color target.

The first native measurements exposed an undercount in F3. The renderer added
attachment bytes before collecting visible draws, which cleared the count.
Both resolutions consequently reported a 2,562,632-byte GPU peak. The corrected
renderer publishes the color and depth bytes after draw collection. The same
two earlier traces now fail the HDR-size check.

In the corrected 45-second debug runs the peak was 13,621,832 bytes at 720p and
27,445,832 bytes at 1080p. The 13,824,000-byte difference equals the change in
pixel count times eight HDR color bytes and four depth bytes per pixel. Each
run produced five memory samples and completed the route. Debug p95 was 127.73
and 128.45 ms, above the release pacing targets. The verifier reconstructed
each sample's district state from its exact fixed tick because several ticks
can occur between debug frames.

Both complete workspace suites passed 989 tests per profile with 140 opt-in
cases listed. Formatting, strict lint and all 11 benchmark-reader tests
passed. The negative control, full suite logs and measured debug results
are under `artifacts/phase-7/presented-memory-1795132236239/frame-targets`.
The corrected release on the development adapter completed both 15-minute
runs with 5,000 props, 50 agents and 818 streaming changes per resolution.
All 180 ten-second samples stayed within the configured engine memory budgets.

| Client size | Frame p95 | Frame p99 | Longest streaming change | Peak tracked GPU bytes |
| --- | ---: | ---: | ---: | ---: |
| 1280 × 720 | 3.84 ms | 4.56 ms | 13.29 ms | 13,621,832 |
| 1920 × 1080 | 4.08 ms | 4.83 ms | 12.61 ms | 27,445,832 |

The warm and late sampled GPU levels matched at each size. The independently
reconstructed median GPU difference was 13,824,000 bytes after accounting for
resident models, exactly the expected change in HDR color and depth storage.
Tracked CPU peaks were 34,593,535 and 34,397,887 bytes respectively. The
silent benchmark used zero audio bytes. The full process and driver have
additional allocations outside these engine counters. The release results,
raw traces and reconstruction are in `pool-results.json`,
`window-memory-study.json` and `windows-900` under the same evidence directory.
A fresh offline Windows guest extracted `UBE-District-Reference.zip` into a
folder with spaces and ran both 45-second setup checks. The packaged executable,
eight assets and four verification tools match the full-duration run byte for
byte. The guest's reconstructed memory peaks matched its report at both sizes.
The archive and `reference-kit-check/verified.json` are under the same evidence
directory. The kit requires Python 3.11 or newer and the Windows runtimes listed
in its README. The Ryzen 5 / 32 GB / 8 GB performance check requires that machine.

## Interpreting a short run and identifying its machine

A 45-second rehearsal previously wrote `memory_met: true` after checking its
sample cadence. It had no measurement of long-term memory growth. The native
benchmark and the verified pair report now write `memory_met: null` for runs
under 900 seconds. Sampling and pacing checks still run. When reading a
historical short capture, the current tool validates its samples and emits
the same null verdict in the pair report. The source capture is preserved.

The hardware section records the system manufacturer and model exposed by
Windows firmware, alongside CPU, available-to-Windows physical capacity and
installed RAM where available. The GPU and its dedicated memory come from the
renderer that presented the benchmark. In the verification guest the model
was `Virtual Machine` while the renderer reported the host's RTX 4080 SUPER.
Some physical systems also supply generic model labels. Record the actual
test setup when deciding which hardware class a run represents.

The updated reference ZIP is
`artifacts/phase-7/qualification-report-1795145402883/driver/UBE-District-Reference.zip`.
It retains the executable and assets from the measured baseline. Only its
two reporting scripts and README changed. A fresh offline Windows guest ran
the ZIP's launcher at both resolutions and then repeated both rehearsals with
the rebuilt executable. All four cases passed pacing and sampling, and every
pair report left long-term memory unmeasured. Independent reconstruction of
the two archived 900-second traces retained their passing memory verdicts,
frame distributions and tracked pool peaks. These are development-system
results. Testing the physical Ryzen 5 / 32 GB / 8 GB PC remains open.

Evidence in the same directory includes `verified.json`, `reconstruction.json`,
`kit-inputs.json` and `gates.json`. All seven Rust workspace gates passed,
including 998 tests in each profile. All 17 Python tooling tests passed.

## Building a kit from the checkout

On a Windows x64 Rust build host with the locked Cargo dependencies cached and
`cargo-about` installed, run `python tools/package_district.py` from the
repository. This builds the current release benchmark and generates dependency
notices for its enabled features. The default output is
`dist/UBE-District-Reference.zip`. Use `--output` with a fresh ZIP filename to
keep multiple revisions. See the [reference kit instructions](../../tools/district_reference/README.md)
for the launch command, prerequisites and timing targets.

Run the same ZIP on the development and minimum-spec PCs and retain each
report's executable and asset hashes. A freshly compiled benchmark can differ
from an earlier measured binary even when it supports the same workload.

A clean export of tracked files produced the 21-entry ZIP using this command.
An offline Windows guest extracted it under a path containing spaces and
used its launcher for both 45-second rehearsals. The 720p and 1080p runs
recorded 40 and 41 residency changes respectively. Independent inspection
matched all eight asset files and the running executable to the archive.
Both runs passed pacing and sampling, and left long-term memory unmeasured.
This new build has rehearsal evidence. The previous measured reference ZIP
above retains the binary from the two full development runs.

The rebuilt kit and receipts are under `artifacts/phase-7/reference-builder-1795145824683/`.
See `driver/UBE-District-Reference.zip`, `archive.json`, `verified.json` and
`failure-results.json`. The builder preserved the previously published ZIP
when given an existing destination and when a required asset notice was
missing. Depot Row also packaged successfully using the shared notice
generator. Its dependency notices and license files matched the prior build.

## Verifying district contents

The neighborhood matrix, windowless soak and Windows reference kit now read
the generated west and east scene files after each workload. The report's
`district_contents` records distinct prop and building placements per cell.
The reference route expects 2,500 props and five buildings per side. A missing
model, a different model, overlapping placements of the same model, or a
placement on the wrong side fails the check. These are authored counts.
The frame trace separately records the visible skinned primitives and draw
calls, and the movement samples track the patrolling workers.

Recounting all 32 saved cases from the earlier crossing-lane matrix confirmed
their requested densities. Its 28 timing passes and four misses are unchanged.
The two archived 15-minute frame-target runs each contained the full reference
street and passed fresh reconstruction of their frame and memory records.
The new portable executable also passed a 45-second windowed rehearsal in the
accelerated Windows guest at both resolutions with 50 moving workers. The
longest crossings were 12.11 ms at 720p and 11.72 ms at 1080p. Those short
runs leave long-term memory unmeasured. Physical minimum-PC qualification
remains open.

The rebuilt release also ran the 360-frame windowless matrix on the development
RTX 4080 SUPER. All 32 cases passed the scene-content and gameplay checks and
31 met the timing budgets. At the reference density (5,000 props, 50 workers),
p95/p99 were 5.18/8.27 ms at 720p and 5.62/7.55 ms at 1080p. At 20,000 props
and 100 workers, 1080p missed with 23.20/33.39 ms. The earlier matrix used a
different executable. A timing change between these builds cannot be attributed
to the scene-count check, which runs after the benchmark. Both windowless
15-second soak rehearsals passed. All 18 Python tests passed. Reports, raw
frames and the reference ZIP are under `artifacts/phase-7/district-contents-1795147091584`.

## Dense street with both districts loaded

Six 30-second windowless traversals used the same release executable as the
32-case matrix on the development RTX 4080 SUPER. Each district file contained
10,000 distinct prop placements and five buildings. All six runs kept the
requested workers active, released their resources at shutdown and completed
their routes. The table gives the two measured whole-run p95 frame times in
execution order for each configuration.

| Resolution | Moving workers | Whole-run p95 (ms) | Runs meeting all pacing targets |
| --- | ---: | --- | ---: |
| 1080p | 50 | 15.86, 16.69 | 2 of 2 |
| 1080p | 100 | 20.19, 20.72 | 0 of 2 |
| 720p | 100 | 18.64, 18.50 | 0 of 2 |

At 1080p with 100 workers, 89% and 90% of frames measurably over 16.7 ms
occurred while both districts were already loaded. The render-and-wait p95
in that state was 16.87 and 17.29 ms. The update-and-load p95 was 3.69 and
4.02 ms. These percentiles are calculated independently. The slowest crossing
across all six runs was 46.90 ms. The earlier 360-frame matrix recorded a
62.50 ms crossing at the same density. The sustained runs show a repeatable
ordinary-frame cost alongside the occasional loading spike.

The offscreen soak summary now includes frame, update and render distributions
for steady west-only, east-only and both-district frames. Each group's slowest
frame retains its tick and both time components. The render interval includes
scene extraction, CPU draw preparation, submission and waiting for the GPU.
The next profiling comparison should separate those costs with both districts
loaded before selecting an optimization.

All 13,476 frame records were independently regrouped from their timing traces.
The verifier also reconstructed the existing 92,089-frame reference run and
all 1,384 crossings. All 19 Python checks passed. Raw runs and reconstruction
are under `artifacts/phase-7/dense-budget-1795148949760`. The short workload
measures pacing on the development PC. The 15-minute memory and minimum-PC
qualifications retain their separate scope.

## Where the crowded street spends its frame time

A diagnostic build of `7831a22` timed the 20,000-prop, 100-worker route.
The view, assets, draw order and traversal matched the ordinary windowless
benchmark. At 1080p two 20-second runs produced whole-frame p95s of 20.21
and 19.82 ms. Two interleaved ordinary runs measured 20.96 and 19.73 ms.
The table shows mean wall times for steady frames in the two diagnostic
runs. Render time includes preparing the scene and waiting for completion.

| Work | One district (ms) | Both districts (ms) |
| --- | --- | --- |
| Character presentation | 1.79–1.85 | 1.80–1.87 |
| Scene model extraction | 0.26–0.28 | 0.58–0.61 |
| Color draw preparation, including culling and sorting | 1.30–1.33 | 2.37–2.43 |
| Submitting commands | 0.96–0.99 | 1.00–1.04 |
| Waiting after submission | 5.55–5.73 | 7.76–7.90 |
| Entire render interval | 10.69–10.79 | 14.66–14.70 |

A separate build sampled GPU pass timestamps every thirteenth rendered frame.
On both 1080p runs the median color pass was 3.88 ms with one district loaded
and 5.77 ms with both. The median tone-map pass stayed near 0.11 ms. At 720p,
the same color-pass comparison was 2.73 and 3.66 ms. GPU pass times overlap
the CPU timeline. This fixture ran the color and tone-map passes. A scene
with enabled shadow maps needs its own measurements. The main measured
increase came from the color pass and preparing its larger draw list.

The local evidence is under `artifacts/phase-7/crowded-render-1795149249320`.
`verified.json` ties each timed host and renderer stage to a simulation tick
and its resident districts. `gpu-verified.json` records GPU pass medians and
sample counts for each residency state. The instrumented executables were
built from a private copy of the source.

All materials in the district fixtures have zero emissive strength. A shader
experiment skipped their emissive texture sample. Four alternating stock and
candidate pairs retained the full street and all 100 workers. Both builds
also produced byte-identical 1920×1080 pixels in a separate static-district
comparison. The median whole-run p95 across four runs moved from 20.69 to
20.21 ms. In the two-district render interval, paired p95 changes were
−1.56, +0.07, +0.51 and −0.63 ms. All eight runs missed the pacing target.
The mixed rendering result did not justify a production shader change.
`compare.json` and `comparison-verdict.json` record the paired results.
A follow-up optimization can target CPU draw preparation, which added
about 1.1 ms as the second district entered view.

## Moving camera in the district matrix

The matrix camera now follows the crossing player's east-west position from
an elevated view that keeps the crowd in frame. Each measured render uses
that eye position. Reports include the fixed target, eye height and depth,
first measured tick, and every measured eye x coordinate. The matrix runner
checks both turns and compares the eye to the player's independent position
at each of the five residency changes. Historical matrix reports used a fixed
overview. The sustained offscreen soak retains that overview for comparison.

At the minimum 320-frame duration, both profiles recorded the same path from
−3.20 to +3.25 metres, with matching final draw and triangle counts. At
1280×720, moving the view changed 109,614 pixels compared with the previous
fixed view in a release run without workers. The debug and release moving
images differed in 88 pixels. The same-profile culling comparison reproduced
the release image byte for byte.

An experimental culling change deferred the rounding-margin calculation for
a box already inside a frustum plane. Across four paired fixed-view runs,
median draw preparation with both districts loaded fell from 2.33 to 2.21 ms
(median of the four run medians). In four uninstrumented moving-view pairs,
whole-frame p95 grew in three pairs. Each build submitted 1,417 draws and
686,324 triangles at the end of every dense run. The production renderer
keeps its previous culling algorithm. A regression now checks points just
inside the rounding margin and beyond it on all six clip planes.

The raw reports, two camera checks and paired trials are in
`artifacts/phase-7/culling-study-1795149874949`. See `camera-min.json`,
`timings.json` and `release-comparison.json`.

The final release ran all 32 density/resolution combinations for 360 frames
each. Every run recorded the complete camera route and kept all requested
workers moving and visible. At 5,000 props and 50 workers, whole-frame p95
was 4.44 ms at 720p and 4.60 ms at 1080p. The sole pacing miss was the
1080p run with 20,000 props and 100 workers (18.13 ms p95, 27.56 ms p99,
36.66 ms longest crossing). See `shipping.json` in the same evidence folder.

All seven local workspace gates passed with normal Windows filesystem access,
including 1,002 tests per profile. The restricted run could not exercise the
native file-notification and filesystem cases. Its logs are retained. Five
culling regressions and all eight opt-in inspector and picking graphics checks
ran explicitly in both profiles. All 20 Python checks passed. These timings
describe the development PC. Physical minimum-PC qualification remains open.

## Streamed street lighting in the district workload

The earlier district timings above used fallback lighting. The moving-camera,
sustained offscreen and native window tests now run the same dusk scene.
Each district owns four warm point lights along its curb. A common sun,
environment and camera flashlight survive each boundary crossing. Reports
record peak draw counts for each of three sun cascades and the flashlight
shadow. Measured frames share 32 MiB of draw staging across color and shadow
views. Incomplete submission fails the workload.

The fixture checks the lamp count when residency changes. The portable runner
also inspects the eight authored positions, light ranges and intensities in
the two scene files. A separate rendered comparison switches each curb's lamps
off while holding the camera, geometry, sun and flashlight fixed. With the
west district alone its lamps brightened 35,116 pixels, and the east lamps
brightened 34,786 with the east district alone (480 × 270, both profiles).
Current receipts and the portable reference kit are under
`artifacts/phase-7/lit-district-1795151348292`.

The packaged release completed all 32 moving-camera cases (11,520 measured
frames) on the Ryzen 9 7900X and RTX 4080 SUPER. All requested workers moved
and rendered across all five residency changes per case. Twenty cases met
the timing targets. At 5,000 props and 50 workers, p95/p99 were 11.63/13.77 ms
at 720p and 11.39/14.63 ms at 1080p. Maximum crossing frames were 15.76 and
15.26 ms respectively. At the same prop count, doubling the workers raised
p95 to 26.99 and 27.02 ms. At 20,000 props and 100 workers, both resolutions
missed the 50 ms crossing target (55.30 and 66.55 ms). See `final-matrix.json`
and the per-case reports for raw camera, residency and shadow observations.

The separate 30-second fixed-overview GPU-completion runs retained all 50
moving workers and released their assets on shutdown. Whole-frame p95 was
16.33 ms at 720p and 17.53 ms at 1080p. Only 720p met the 16.7 ms target.
Neither resolution had a crossing above 50 ms. In the native 45-second
Windows guest rehearsal, each resolution completed 41 residency changes.
Windowed p95/p99 were 7.87/9.15 ms at 720p and 8.45/9.67 ms at 1080p.
The short runs leave long-term memory stability unmeasured.

All seven local Rust gates passed, with 1,002 passing tests per build profile
and 141 opt-in cases skipped by the general run. The pixel comparison also
passed explicitly in both profiles, and all 21 Python checks passed. An
initial lint failure in the pixel test was corrected by using typed RGBA
pixels and verifying the complete image size. The pre-correction matrix and
rehearsal used the first package in `driver`; the package rebuilt after that
test-only edit is in `checked`. Their executable code sections match byte
for byte. `sealed.json` records both executable hashes. The 15-minute native
pair was started from the rebuilt package in `full`; qualification requires
the completed frame, crossing and memory records at both resolutions.

## Locating slow frames on the district route

In the 30-second 1080p offscreen run, 151 of the 173 frames above 16.7 ms
occurred in steady frames with both districts loaded. Eighteen occurred at
a district boundary and four with a single district resident. For 63 of the
151, rendering and waiting for the GPU alone exceeded 16.7 ms. Loading and
update alone never exceeded the threshold. See `pacing-detail.json` alongside
the original per-frame measurements. These intervals do not distinguish CPU
render preparation from device execution.

The native report now groups its presented intervals into steady west, steady
east, steady both and boundary. A single presentation can include more than
one fixed-tick district change and is counted once. Each observed group has
percentiles, a maximum, and counts above 16.7 and 33.3 ms. In the existing
lit 45-second native trace, 720p had one interval above 16.7 ms with both
districts resident. At 1080p none of the 7,276 intervals crossed that
threshold. Boundary p95 was 14.50 and 14.77 ms respectively. A second reader
verified each group's counts and timings against the raw nanosecond samples.
See `native-groups/grouped-45.json` under the lighting evidence folder.

## Sustained native dusk district

The offline Windows guest ran the packaged release with 5,000 props, 50 moving
workers, both streaming districts and all four shadow maps. Each run spent
15 minutes on the measured route and recorded 90 process and engine memory
samples. Both met the frame, crossing and memory requirements.

| Client size | Presented intervals | District changes | p95 | p99 | Slowest crossing | Late private-memory range |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1280 × 720 | 154,653 | 811 | 7.77 ms | 8.94 ms | 16.41 ms | 3.30 MiB |
| 1920 × 1080 | 140,240 | 817 | 8.65 ms | 10.04 ms | 22.24 ms | 3.18 MiB |

At 720p every measured interval finished within 16.7 ms. At 1080p nine
intervals exceeded 16.7 ms, including seven boundary presentations. The two
intervals above 33.3 ms were steady frames. All 817 boundary intervals were
below 23 ms. The offscreen and native routes therefore have different
patterns of slow frames on this machine.

Late asset counts stayed within their warmed bounds at both resolutions.
Sampled tracked GPU peaks were 70,638,408 and 84,462,408 bytes. Audio pool
use was zero in this benchmark. Neither run exceeded a configured pool budget.
The minimum-PC result requires a physical target machine.

The raw evidence is in
`artifacts/phase-7/lit-district-1795151348292/full/guest/bench/20261120T052404839239Z.json`
and its companion run folders. The independent per-residency totals are in
`native-groups/grouped-900.json` under that lighting milestone. The portable
kit in `native-groups/UBE-District-Reference.zip` contains the identical
measured executable (SHA-256
`f514362275bccbab2a30175eb999972f3ca5edf6b79349cfb53600ba1bd77f6f`).
The extracted reporting tools reproduced both full raw runs, and the
22 Python checks passed. The kit digest is recorded in
`native-groups/package-verified.json`.

## Portable Windows qualification kit

The district packager can include the official Windows x64 embeddable Python
distribution and now builds the window driver before creating the ZIP.
The engine test machine can run this kit offline using the ordinary launcher.
The source checkout still builds the driver on demand, and the smaller kit
can use an installed Python. See the [kit instructions](../../tools/district_reference/README.md).

The 22,976,348-byte kit under `artifacts/phase-7/portable-driver-1795156512115`
contains release executable `2a8d28fa6fea6d2ee0f2c7b9d911f311f46ee7ac1eaf974e06ef956f60b46a4e`.
A fresh Windows guest had networking disabled, no Python on its search path,
and no separately mounted runtime or compiler tools. The launcher extracted
under a path with spaces and used the packaged driver. Both 45-second
rehearsals made 41 residency changes with 5,000 props and 50 workers.
At 720p and 1080p, p99 was 9.31 and 9.48 ms; the slowest crossings were
15.02 and 20.68 ms. A second read of the raw files checked the timings,
district placements and memory samples. See `rehearsal-verified.json`.
The short runs leave the memory plateau unmeasured. A separate guest completed
the full pair on the same archive. Physical minimum-PC qualification remains open.

### Matching hitches to district changes

The native report reader now compares every presented frame’s cumulative
district changes with the separately recorded fixed-tick asset trace. This
preserves repeat presentations of a tick and allows several updates between
presentations. Historical reports without a fixed-tick trace remain readable.
In a copy of the real 720p rehearsal, changing a crossing from tick 87 to
86 preserved the totals, timings, and resident districts but associated the
frame with the wrong tick. The old reader accepted it. The updated reader
rejected it. A regression exercises both an early and a late report.

The updated offline kit is at `dist/UBE-District-Reference.zip`. Its game
binary and assets are byte-identical to the preceding portable kit. Its
packaged Python reader checked all 309,978 presented frames in the two
45-second rehearsals and the earlier 15-minute dusk runs. All four retained
their original crossing times. The 23 Python tool tests passed. The exact
archive hash, altered negative control and four-case receipt are under
`artifacts/phase-7/crossing-ticks-1795157084518`.

The preceding portable archive completed both 15-minute Windows guest runs
with the same game executable now shipped in the updated kit. Its hardware
report identifies a Ryzen 9 7900X and an RTX 4080 SUPER. At 720p, 156,250
presented intervals measured 7.68 ms p95 and 9.25 ms p99. The slowest
district change took 21.06 ms. At 1080p, 144,517 intervals measured 8.27 ms
p95 and 9.61 ms p99, with a worst crossing of 17.48 ms. Each resolution
recorded 817 residency changes and passed the memory plateau checks over
90 samples. The updated kit reader independently matched every presented
crossing to the fixed-tick records. See `full-verified.json` in the
portable-driver evidence and `verified-6-cases.json` in the crossing-ticks
evidence. A physical minimum-PC run remains open.
