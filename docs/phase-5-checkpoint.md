# Phase 5 checkpoint

## Current integrated street and desktop verification

The later native suite on `58aed8e` exercised all 68 cases. The same two
movement cases passed their gameplay captures and missed the high-refresh
sampling requirement on the guest display. The other 66 passed. The new
frozen follow-up and both resized-menu checks are documented in the
[movement checkpoint](phase-2-checkpoint.md). See
`artifacts/phase-2/settings-viewport-1795154246097/native-reconciliation.json`.

On engine commit `abe4d81`, all 68 desktop cases ran in a disconnected Windows guest. The 66 passes included the street and modular walkthroughs in both profiles. Both movement cases verified input and five gameplay images, then failed the display sampling requirement at 32.1 samples/s (100 required). The physical-display follow-up verified its 85 frozen inputs without opening a window. The complete workspace passed 996 tests per profile with 140 opt-in cases skipped. The stock of saved evidence includes 14 executable hashes and 663 source inputs. See `artifacts/phase-5/pending-mesh-1795141146828/native-reconciliation.json` for the desktop results, `streets.json` for the floor and replay checks, and `gates.json` for the local build and test results.

## Integrated verification and current desktop run

The two all-feature workspace suites passed 978 tests per profile. The separate native build passed its six local checks. The fresh 68-case guest run is in `artifacts/phase-5/authored-native-1795116770054/suite`. Both movement cases passed their ordinary input and five screenshot checks. The interpolation fixture used FIFO presentation and presented about 32 frames per second. Its capture measured 32.11 samples/s in release and 32.10 in debug, below the 100-sample/s threshold for the scheduled 120 Hz check. The queue completed all 68 distinct cases. The other 66 passed, including the street and modular walkthroughs in both profiles. The two movement cases remain open for high-refresh acceptance. The build hashes, individual logs, sample times and final reconciliation remain in that run folder. The desktop kit rehearsal and long crossing study use separate guest sessions.

A read-only Windows query on the development host reported 5120 × 1440 at 119 Hz for the NVIDIA adapter and the active virtual-display adapter. This identifies a candidate desktop for the 120 Hz motion check. It measures the configured mode only. Current application frame captures on that desktop are still outstanding. The four adapter records are in `artifacts/phase-5/authored-native-1795116770054/host-display-modes.json`. The adjacent `physical-motion/UBE High Refresh Check.cmd` runs only the two outstanding captures using the same staged binaries. Its windowless preflight verified 85 input hashes. The results reader independently recovered 119.97 and 119.94 samples/s from two earlier passing captures, and rejected artificially slowed timestamps. Those earlier captures serve as controls. The current physical test is pending.

The new district authoring, replay and packaged-game demonstrations are recorded in the [Phase 8 checkpoint](phase-8-checkpoint.md). The package display test on this branch matches its verified candidate. A private microbenchmark of the two 2,506-entity district files found that two hash preparation changes together saved about 0.1 ms per typical crossing. The original signature remains in production. The longer study in `artifacts/phase-7/crossing-attribution-1795119063111` measures whole crossing frames and their publication stages, to investigate the three earlier intervals over 50 ms.

## Full native district memory result

The release run in `artifacts/phase-7/native-tick-memory-1795115876419/windows-900` traversed the boundary 409 times per resolution with 818 streaming changes and all 50 NPCs moving. At both resolutions every warm and late asset phase stayed within its measured ceiling. The largest warmed sample held three live assets, one transient cached asset, 33,178,511 logical CPU asset bytes and 1,860,760 logical GPU asset bytes. Late private memory ranged over 2,539,520 bytes at 720p and 3,248,128 bytes at 1080p, with a nonpositive trend in both. The independently reconstructed 1080p measurement passed all gates: p95 3.9972 ms, p99 4.7297 ms, longest crossing 12.3984 ms. At 720p p95 was 3.7777 ms and p99 4.4707 ms. Three of 818 crossings exceeded 50 ms at elapsed seconds 523.4, 524.6 and 527.8; the maximum was 65.8141 ms. The first and last spikes unloaded a district and the middle one loaded it. The memory and ordinary frame targets therefore pass on this development guest, while the 720p crossing gate remains open. Raw data and independent timing attribution are in `artifacts/phase-7/native-tick-memory-1795115876419/timing-review.json`. No minimum-PC result is claimed.

## Author the integrated street as a prefab

The public street example now loads its sidewalk, street shell, upper floor and twelve stairs from one editable prefab with 23 members. The cooked archive retains the same asset identity. Debug and release both passed creation, cold restore, interaction and deterministic replay with original files and a source-free pack. Each build also restored an actual save from its pre-prefab executable. The normal packaged release and a native loose debug build exported the workspace, saved and loaded from a new process, and preserved the prefab ID, root, camera and player position. The release package used the shipping packager. For an ordinary debug binary the guest needed all imported Visual C++ runtime DLLs. The first incomplete test staging and its failed logs are preserved. See `artifacts/phase-5/street-prefab-1795114649881/verified.json` and `native/verified.json` in that folder. Integrated commit `2e4c272`. The third layout also passed. In debug and release, both cooked meshes supplied their colliders with all original GLBs absent. Creation, cold restore, interaction and 600-tick replay all passed. The integrated run also passed formatting, all-target checks, strict Clippy and the full all-feature Rust suites in both profiles (978 passed and 135 ignored in each). The source manifest and 20 check results are in `integrated-final/` under the street-prefab evidence directory.

## Expired district cache scopes

The fixed-tick diagnostic traced the extra scene to an immutable request scope that no future load could reuse. The original engine retained eight expired entries between crossings. Local commit `1df8f8e` drops unleased entries when their scope expires and preserves the ordinary reusable cache, live scopes, monitors and leased handles. The focused regression failed on the original implementation. The patched release asset suite passed all 139 default and 193 live-reload tests. In paired 45-second runs at 720p and 1080p, typical cached entries dropped from eight to zero. Peak cached bytes dropped from 282,734,535 to 31,501,903 at both sizes. The one remaining entry during handoff lasted exactly one fixed tick. GPU asset bytes stayed at 1,860,760. The source captures are in `artifacts/phase-7/cache-observation-1795114383256` and its `fixed` subdirectory. The 900-second phase qualification requires a new timed pair. The new release benchmark records every fixed tick and validates separate change-tick and steady-state ceilings for each district phase. Both 45-second cases passed with 20 legs and five process samples each. The independent verifier matched the raw frame, asset and periodic memory traces at `artifacts/phase-7/native-tick-memory-1795115876419/windows-45/independent.json`. Eight Python checks include a single steady-tick leak that would fit the overall crossing peak. Fresh qualifications require memory evidence from the executable. Archived timing-only reports remain readable. The Rust tests independently exercise that comparison and process-memory drift.

## Street authoring gap and native cache observation

The public street example at `5f42538` constructs the room and staircase directly in Rust. The Phase 5 brief asks for a blockout built from prefabs. The candidate in the `UBE-street-shell` worktree puts 23 named structural pieces in one editable prefab, keeps interactions in the game, and retains the earlier construction path for old packs. The public release asset tool packed the candidate and verified all five entries in `artifacts/phase-5/street-prefab-1795114649881/street.pak`. Scene behavior, cold restore and source-free play are still being checked.

The 900-second native memory runs each completed 409 legs and 818 streaming changes with all 50 workers moving. Frame p99 was 4.715 ms at 720p and 4.952 ms at 1080p. Both memory checks failed. The warmed samples contained eight cached assets. At 890 seconds in the 720p run and 870 seconds in the 1080p run, one sample contained nine and an additional 31,305,984 logical CPU bytes. Each outlier coincided with the exact fixed tick of a streaming change. Logical GPU bytes stayed at 1,860,760, live assets stayed at three, and private memory varied by 1,884,160 and 2,633,728 bytes in the respective final three-minute periods. Both paired results were independently reconstructed, including their failed verdicts. See `artifacts/phase-7/native-memory-1795112305044/windows-900/independent.json` and `cache-outliers.json`. A per-tick diagnostic in `artifacts/phase-7/cache-observation-1795114383256` is checking how long the extra entry persists and which resource owns it.

## Native memory rehearsal and optional profiler

At 720p and 1080p a 45-second native route recorded five process and asset memory samples, 20 completed legs and 41 streaming changes per window. Independent reconstruction from the raw timing CSV and memory rows confirmed district residency, timing, and identical game and asset hashes. Frame p99 was 4.673 and 5.185 ms, respectively. These short accelerated-guest runs establish sampling and route behavior. A memory plateau requires a full 900-second observation per resolution. See `artifacts/phase-7/native-memory-1795112305044/windows-45/independent.json`.

Optional CPU profiling was integrated at `5f42538`. The trace from the isolated profiling build contains all 16 named CPU phases and the normal-mode control had no listener. The phase plan contains capture instructions and source evidence.

The navigating street NPC advanced 5.396 m at a median 2.00 m/s in both debug and release with loose and packed assets. Across all four runs the planted foot moved at most 3.19 cm horizontally and 2.28 cm vertically. See `artifacts/phase-6b/street-native-actions-1795113309687/navigation-ready` and local commit `192611b`. A clean Windows run of the independently regenerated Supply Room package matched the earlier before/after collection HUD pixels (`artifacts/phase-8/consumer-integration-1795113570024/verified.json`). In a standalone native character fixture, extracted motion travelled 4.500 m freely and stopped at 2.082 m against a wall. Without extraction, the collider remained stationary. Actual character pixels, root and body positions, and stable repeat captures passed in both debug/loose and release/packed. See `artifacts/phase-6b/native-root-motion-1795113800340/verified.json`.

## Fresh general desktop results on the corrected movement build

The source and executable manifest in `artifacts/phase-5/grounded-native-1795109426746/inputs.json` binds all 68 cases to the rebuilt binaries. Format, all-target checking, strict Clippy, normal workspace tests (941 passed, 64 opt-in tests skipped), and both builds passed. The private Windows guest ran every planned desktop command in one pass. 66 passed, including both street and modular walkthroughs. The two movement cases verified their five gameplay captures, then sampled the virtual desktop at 32.118 Hz (release) and 32.109 Hz (debug). The separate 120 Hz interpolation requirement needs at least 100 samples/s. It remains unverified on this guest. The exact cadence, case outcomes and input hashes are in `reconciled.json` in the same directory.

## Corrected district movement at both resolutions

The corrected flat-floor motor in `83a912c` completed both native 15-minute routes. These are development-PC results on an RTX 4080 SUPER through a GPU-accelerated Windows guest. The 50 characters all moved in each of the 89 complete observation windows at each resolution. Startup used one input retry per case and neither run skipped a presentation.

| Client | Frames | Legs / streaming changes | p95 / p99 frame interval | Longest streaming-change interval | Other frames over 50 ms |
| --- | ---: | ---: | ---: | ---: | --- |
| 1280 × 720 | 332,751 | 409 / 818 | 3.898 / 4.635 ms | 13.174 ms | One, 73.457 ms at tick 52,670 |
| 1920 × 1080 | 326,563 | 406 / 812 | 4.014 / 4.779 ms | 14.172 ms | None |

The verifier checked identical assets and executable hashes, recalculated frame distributions from each full CSV, and checked crossing intervals separately. The paired result, both independent summaries and raw frame CSVs are in `artifacts/phase-7/patrol-floor-1795108838211`. The GPU-memory-capacity and active-AA fields were unavailable on this executable. Physical minimum-hardware performance and a final combined release remain open. The public CLI then passed the separate 45-second pair on the updated renderer. `artifacts/phase-7/native-cli-1795109325743/independent.json` records its executable hash, both DXGI readings, AA mode and independently checked timing statistics.

## Flat-floor navigation regression during the district soak

Worker 1 lost its navigation path after its feet fell from 0.01786 m above the level floor to 0.17143 m below it in one grounded tick. The build reproduced the ten-second stall at tick 3,661. Failure-only diagnostics now identify every worker’s position, movement, goal and navigation status. The motor suppresses the redundant downward snap when the endpoint query has already confirmed a level static support within the contact skin. The standalone patrol regression failed with the previous behavior in both build profiles. The diagnostic 130-second native run with the correction completed 58 legs and 116 residency changes, with all 50 actors moving in each of the 12 complete observation windows. Its extra per-tick probe has been removed from the benchmark. For the diagnostic use `artifacts/phase-7/grounded-walk-1795107705043/{floor-entry,supported-floor}`.

Full regression outputs and the follow-up 900-second pair belong to `artifacts/phase-7/patrol-floor-1795108838211`. The pair is gated on the completed test matrix and rebuilt benchmark. Inspect `final-gates.json`, `paired-900s.json` and both cases’ route and pacing before accepting the milestone. Physical minimum hardware and the high-refresh check remain open.

All 17 regression and build commands completed successfully. Both debug and release passed 969 tests with 135 opt-in cases skipped in each. Each profile also passed six focused DX12 checks covering foot placement, restored contacts, root motion, camera visibility and the dusk doorway. The corrected release passed both packaged survival routes. The long run restored at tick 27,360 and matched all four replay images in `artifacts/phase-4/persistence-demo-9b2acd65cc88db62aa63f07e90d331d5`. The 1,350-tick companion is `artifacts/phase-4/persistence-demo-e2122cfd74816e06fcec2643b864dd73`. Formatting, all-target checking, strict Clippy and the native benchmark build passed. The 720p native guest completed 900.000 seconds with 409 legs, 818 residency changes and 332,751 frame intervals. All 50 actors moved in each of the 89 full worker observation windows. Raw CSV verification found 3.898 ms p95, 4.635 ms p99 and 13.174 ms for the slowest crossing. One 73.457 ms interval at tick 52,670 occurred between crossings. The independent reader saved `independent-720.json` alongside the original results. These are accelerated RTX 4080 SUPER development-PC measurements. Session 65267 is now running 1080p on the same rebuilt game. The motion correction is local commit `83a912c`. The previous survival evidence is local commit `88cb4e7`.

A single user-facing native benchmark command now collects and checks both resolutions. Its five Python regression cases (native and offscreen combined) passed locally, and the native reader independently reconstructed the actual 45-second pair and 900-second 720p trace. The updated renderer records dedicated adapter bytes and active AA. Release capture through the public command is still pending. After the timed pair, session 18690 runs that command in a clean Windows guest and then builds and runs a fresh 68-case general suite. The receipts belong to `artifacts/phase-7/native-cli-1795109325743` and `artifacts/phase-5/grounded-native-1795109426746`. The isolated optional Tracy candidate is in sibling worktree `UBE-profile` on `phase-7-profiling`. Session 90946 waits for the general suite before compiling and collecting an actual local trace. Candidate feature and license notes are in that worktree’s Phase 7 plan. Preserve all three jobs and check their actual final reports before advancing any gate.

## Depot Row survival replay after the flat-floor motor fix

Release build from engine commit `a44f80a` passed both packaged survival routes. On the 54,000-tick route, the game saved and restored at tick 27,360 and passed seven scene assertions. All four replay PNGs matched the recording byte for byte. Both processes reported zero error events. The intentionally wrong eastern wall failed at tick 3, and changing the checkpoint configuration rejected playback before tick 1. The 1,350-tick route passed the same checks with six scene assertions and its checkpoint at tick 360. Reports, fresh-process recordings and images are in `artifacts/phase-4/persistence-demo-cc4aeed706b42f24aa7392352ae8cc4c` and `artifacts/phase-4/persistence-demo-586ce5073d5a8a099a179249442f7f9f`, respectively. The long recording trace has SHA-256 `c852c44256b6347920569f2b60bc4beba11adad0e4e17e50bc5f538829c1b972`.

The separate 50-worker district scenario passed 45 seconds at 720p and 1080p but failed its longer 720p run at tick 3,661. At least one worker failed the ten-second motion check after 27 completed crossing legs. Pacing met its thresholds up to the stop. Raw observations are in `artifacts/phase-7/grounded-walk-1795107705043`.

## Native character visibility and flat-floor movement

The [character checkpoint](plans/PHASE-6B-animation.md) records the native wall, held-prop and first-person checks plus the flat-floor motor correction. Release and debug passed the native comparison. The displacement change also brought the 90-tick replay to the distance implied by its declared speed. Its expected endpoint now uses that speed and tick duration, with the same acceptance radius. The preceding graphics settings milestone is local commit `5a633a3`. Final workspace gates passed in both profiles with 968 tests passing and 135 opt-in cases skipped per profile. Six focused DX12 cases per profile then passed independently: two foot-plant asset paths, restored footsteps, root-motion collision, camera occlusion, and the dusk doorway. Format, strict Clippy and all-target checking passed. Historical district timings precede the additional grounded movement query; repeat the representative district traversal to measure its cost.


## Windows graphics preferences

The [lighting checkpoint](plans/PHASE-6A-looks.md) records native verification of all three AA modes, cancellation, resize, and cold restoration on loose debug and source-free packaged release. The earlier doorway milestone is local commit `6e24c4d`. Evidence and capture hashes for this run are under `artifacts/phase-6a/native-aa-1795105926396`. Both all-feature workspace suites passed 966 tests with 135 opt-in cases skipped in each. Both separately invoked DX12 dusk tests passed. Workspace formatting, all-target checks and strict Clippy passed. The next character check is the street player's visibility in both camera modes, including a close wall, while a second actor remains visible.


## Configured game starts and native dusk lighting

The [lighting checkpoint](plans/PHASE-6A-looks.md) records four passing Windows presentations of the corrected dusk doorway, including a source-free packaged game, flashlight changes during the walkthrough, and window resizing. The previous Audio Lab milestone is local commit `07fc45f`. The game-builder guide now explains how to share a startup viewpoint between a shipped game and its windowless acceptance check. Remaining presentation work includes live AA transitions and the separate high-refresh movement check.

Format, strict Clippy, the all-target workspace check and both example builds passed. The all-feature debug suite passed 966 tests with 135 opt-in cases skipped. The focused debug DX12 lighting test then passed on loose assets and a source-free pack, crossing the open door at z=1.784 m. The release workspace suite also passed 966 tests with 135 opt-in cases skipped. The separate release DX12 lighting case passed on both asset paths, reaching the same doorway coordinate at tick 133. Both profile logs are under `artifacts/phase-6a/native-dusk-1795105143807`.


## General Windows suite after the street milestone

Final combined result on the rebuilt fixtures: **66 of 68 native cases passed**. The complete pass through all cases produced 37 passes. The fresh guest repeated all 31 failures on identical executable hashes and 29 passed. Windows in the first guest frequently did not give the test windows foreground focus. The retry started from a hidden PowerShell launcher after verifying the clean guest has no VBScript engine. Both movement cases completed their gameplay diagnostics and five screenshots; the remaining high-refresh interpolation subcheck measured 32.11 and 32.10 samples/s at a requested 120. The guest advertises only 32 Hz. No physical desktop input was used. `artifacts/phase-5/general-native-1795101923900/updated/reconciled.json` binds case outcomes, logs, and executable hashes. This is a combined result across two runs. Full Phase 5 acceptance remains open.

Historical diagnostic sequence:

The isolated runner stages the project Python environment, known asset files, test scripts and 14 locally built executables. It copies them to a writable guest workspace and runs the maintained 68-case native plan. The user's working scenes and saved games are outside that guest. Evidence root: `artifacts/phase-5/general-native-1795101923900`.

The first attempt used system Pillow 11.3; the project requires Pillow 12.1 or later. The diagnostic rerun uses the project's installed Pillow 13. Its native captures exposed earlier tests expecting direct sRGB encoding and a 48-byte material uniform. The updated color checks apply the zero-EV shader curve before sRGB encoding. The resource probes account for all five 16-byte shader records and still compare exact allocations, ledger totals and released bytes. The source-free executable-copy check also requires the Visual C++ runtime on the guest process search path. A movement probe records raw frames and timing before evaluating interpolation so a failed measurement retains evidence.

All six local build gates passed for the updated fixtures. The independent reference calculation matched both rebuilt resource-layout executables. All 21 captured material views in each profile passed the updated pixel and lifecycle assertions in an offline replay. The diagnostic guest completed all 68 cases: 56 passed and six distinct cases failed in each profile. Both street courses passed in each profile. The full fresh desktop run on the rebuilt fixtures started in `updated/suite-3`, with movement and the previously failing scenarios prioritized. See `updated/inputs.json`, `updated/inputs/inputs.json`, and `prior-frame-review.json` under the evidence root. Phase 5 exit remains open until current native results and the requirement audit are reconciled.

The rebuilt release passed the settings, resource and 21-material checks. The resource test reached zero retained CPU and GPU bytes after 175,624 bytes of real partial uploads. Release and debug source captures independently passed all 21 material assertions. Windows reported that the private guest exposes only one virtual display mode (32 Hz); release captured 32.09 frames/s. The user's physical screen reports 5120×1440 at 120 Hz, but its controls have not been used. The legacy movement assertion requires at least 100 samples/s and 80% visibly changed pairs. The guest cannot establish this high-refresh result. The new diagnostic keeps its frames, target, timestamps and measured rate before scoring geometry. See `updated/suite-3/advertised-monitor.json` and `updated/host-monitor.json`.

The rebuilt 68-case queue is in `updated/suite-3`. Some native probes missed input after Windows retained foreground ownership elsewhere. The staged retry uses a hidden guest launcher and clicks only a verified non-client title bar on that private desktop. It will repeat the failed cases with the same executable hashes and retain the individual results under `updated/focused-desktop`. The high-refresh gate stays open. The latest source inputs, six local build gates, current console logs and outstanding cases are under the same evidence root; use the live controller handle and `results.json` before considering any retry. The native street milestone is local commit `eedd8ad`.

## November 19 — native street inspector and cold restore

The shipping inspector now receives native pointer movement, primary clicks and wheel events. Covered controls consume their click or scroll, and losing focus, resizing or closing the inspector cancels an interrupted press. The original native package displayed checkboxes that could never receive a click. A regression uses combined display and user scaling and exercises cancellation.

Both the release executable with its adjacent asset pack and the debug executable with loose assets ran through the ordinary game entry point inside separate Windows guests. Each opened from outside the build directory, scrolled F3, clicked both controls, rendered 2,048 navigation cells and 25 route segments for a newly assigned waypoint, then cleared the overlay. The grid added over 13,600 distinct turquoise pixels on the right side of each frame. Startup also opened the guest audio device. F5 published a 36-entity workspace. After movement and camera switching, F6 saved the player on the street, a fresh process loaded slot 1, and the next save produced generation 2 with the original backup bytes intact. Game state matched apart from advancing time. Camera, view and grounded position passed the checks in both profiles.

Evidence is in `artifacts/phase-5/native-street-1795099279207`, including the source screenshots, visually transcribed and hash-bound navigation readouts, save pairs and guest logs for `release-5` and `debug-2`. Earlier recordings include an unreadable OCR status, a first debug sample taken before navigation baking finished, and an automated walk that ran off the street while waiting for OCR. The passing driver releases movement before reading its screenshot. Both all-feature Rust suites passed (965 tests each, 135 ignored), as did strict workspace lint and formatting. The phase-end general native suite is a separate gate.

Status: ACTIVE. Full Phase 5 and the engine upgrade remain incomplete.
The original checkout is on `phase-5-gameplay`. Current implementation and local verification are in the `UBE-gait` worktree on `phase-6b-gait`.

## Sustained native district traversal

The 1280×720 native run completed 899.999 measured seconds on the accelerated Windows guest with the development RTX 4080 SUPER. The independent CSV review counted 321,986 presentation intervals and 793 district residency changes over 396 completed legs. The longest period between residency changes, including startup and the final tail of the measured route, was 1.321 seconds. Every complete ten-second movement sample included all 50 workers. One lost input was recovered. Player-view culling left 630–650 visible skinned primitives. The game reported zero skipped presentations.

The raw intervals gave p95 4.108 ms and p99 4.823 ms. District changes had p95 10.930 ms and a maximum of 12.633 ms. The independent trace review, executable and asset hashes are under `artifacts/phase-7/native-1795097697065/sustained720`. This is a windowed application presentation result for 5,000 props on this development machine. The matching 1920×1080 run completed 396 legs and 793 residency changes across 316,085 intervals. Its p95 was 4.214 ms, p99 was 4.948 ms, and the longest district-change interval was 14.556 ms. All 50 workers moved in every complete ten-second observation. Both runs passed the pacing and route checks, with identical executable and asset hashes. The independent two-resolution result is `artifacts/phase-7/native-1795097697065/paired-900s.json`. Minimum-spec hardware and physical display behavior retain separate gates.

## Independent Windows game and packaging defaults

The game-builder guide now points to the integrated engine worktree. The Supply Room starter in `docs/creating-a-game.md` provides complete library and executable source for an independent game, its asset inputs and a portable packaging command. An independent Cargo workspace outside the engine checkout compiled the two Rust blocks from that guide with the public engine dependency and ordinary game features. The starter owns its input, HUD and assets.

Previously the packager defaulted to the engine's assets and distribution directory even when given a different game's manifest. Independent games now default to the selected package's assets and dist. Built-in examples retain their workspace defaults. Four regression checks cover external workspace members, missing game assets, explicit overrides and engine examples. The offscreen frame buffer now compiles only for builds requesting the headless renderer, removing two dead-code warnings from independent native games.

The standalone game packaged its renamed crate model, original asset notices, font and dependencies under its own distribution directory. In a fresh offline Windows guest its normal executable ran from an unrelated working directory, loaded the font from the packaged archive, displayed the textured crate and changed its Supplies HUD from 0 to 1 on E. It closed normally. A second clean guest reproduced both HUD captures after the default-feature build was rebuilt without warnings. Formatting, strict workspace lint and six Python tests passed. Debug and release each passed 964 Rust tests with 135 ignored. Local package hashes, logs and before/after screenshots are in `artifacts/phase-8/game-consumer-1795098359179`.

## Windowed route continuity correction

The first two 45-second frame reports below captured real presentations. On both resolutions the last district event occurred about 24 seconds into the run, leaving 20.7 seconds without further residency changes. The first long 720p attempt was closed after observed route inactivity. Earlier timing figures describe mixed traversal and stationary frames. They do not establish sustained traversal.

The diagnostic game recorded normal fixed updates and an unchanged player position after the requested A key ceased to be held. The revised benchmark observes the actual movement action and requests the intended key again if needed. A ten-second gap without a completed leg fails the route. Each complete ten-second worker observation also requires displacement for every worker. The diagnostic run rejected the stall and kept its frame trace. In the 60-second 720p rehearsal one input retry restored uninterrupted traversal: 26 legs, 52 residency changes and 50 moving workers in each complete sample. Raw runs and the independent trace verifier are under `artifacts/phase-7/native-1795097697065`.

## Native district traversal and frame presentation

The neighborhood runner now opens the regular Windows game window, switches direction through ordinary player input and observes two streamed district roots. It times successful presentations and records every interval, fixed tick, residency change, draw count, triangle count and visible skinned primitive count. The benchmark waits for navigation and moving workers before measuring. It uses the native player view, which culls workers at the edges. The Windows driver checks the launched process and client size before delivering input, then closes the game after the timed route. Run instructions are in the Phase 7 scale plan.

Two isolated Windows desktops ran the same standalone release executable and assets with 5,000 props and 50 moving workers for 45 seconds each. Both selected the development RTX 4080 SUPER through DX12 with immediate presentation. Each completed 11 legs, recorded 22 residency changes and submitted 637–650 visible skinned primitives per frame. Neither skipped a presentation. At 1280×720, 17,235 measured intervals gave p95 3.758 ms, p99 4.359 ms and a worst crossing of 11.352 ms. At 1920×1080, 16,884 intervals gave p95 3.921 ms, p99 4.662 ms and a worst crossing of 13.392 ms. The raw traces independently reproduced the report timings and transition counts.

Formatting and strict workspace lint passed. The debug and release suites each passed 964 tests, with 135 ignored. Local evidence is in `artifacts/phase-7/native-1795097697065/paired-45s.json`. The initial ordinary build exited before game startup in the clean guest. The self-contained build started successfully. These short runs measure in-app presentation intervals in an accelerated guest. Sustained native measurements, physical display behavior and minimum-spec acceptance are separate gates.

## Dense district asset binding

A temporary release probe measured the owner-thread work on 10,006-entity arrivals. Resolving asset IDs took 2.0–3.1 ms on the observed loads and synchronizing the resulting leases took 5.6–8.6 ms. The probe was removed before the comparison. Registry enrichment now binds the three typed component stores once and preserves slot order when resolving path hints. Giving an existing model its missing ID keeps the same shared pose allocation and material. Dense component sets can use their slot index directly for ordered asset admission. Sparse sets keep sorting their live members. Model synchronization also binds the animator store once.

The uninstrumented comparison used the same 12 staged inputs, 20,000 props, 50 moving workers and 1080p on the development RTX 4080 SUPER. Four short runs per build each completed three legs, five residency changes and 360 frames. The median of per-run arrival update/loading medians changed from 23.092 to 20.816 ms. The median worst crossing went from 32.533 to 37.328 ms on this short route. Two additional 45-second runs per build collected 58 baseline and 59 updated arrivals. Across these arrivals median update/loading changed from 22.644 to 19.175 ms. Total arrival-frame median changed from 35.091 to 31.558 ms and p95 from 41.077 to 37.144 ms. Every sustained run met its pacing thresholds. The identical static scene produced byte-identical 1080p images. Active-worker runs preserved all 650 visible skinned primitives and the final draw/triangle counts.

The original and updated executables also ran the six district walking/save checks in both debug and release, including the packed 54,000-tick survival route and cold-process replay. Three optional held-prop image regressions initially failed in both versions. They still used offsets from the worker's old 100× armature. Their model-specific test grips now use the equivalent metre-scale dimensions and offsets, retaining the original pixel and transform assertions.

All five character rendering checks passed with the corrected grips. The mesh reload check and the shared-pose identity regression also passed. Loose and packed district save documents, placed-object saves and eviction/placement records matched the original build in both profiles. Formatting, strict workspace lint and the full debug and release suites passed. Each suite passed 964 tests with 135 ignored.

Local measurements are in `artifacts/phase-7/arrival-1795095340841/verified.json`. These runs measure this development PC through offscreen GPU completion. The owner-thread capture and signature remain visible costs. The next performance gate is to measure the populated route in a native game window, with actual presentation timing. The minimum-spec hardware gate remains open.

## Reference district timing and hardware evidence

The current reference run tests 5,000 props, 50 walking characters, two streamed districts and 900 seconds at 1080p on the development PC. Its raw evidence and executable hash are in `artifacts/phase-7/reference-1080p-1795093882473`. The older 15-minute 1080p baseline in `artifacts/phase-7/district-soak-1795066934495/full-1080` passed its traversal, memory and pacing gates. Its 89,505-frame trace gives p95 11.988 ms, p99 22.786 ms and a 36.011 ms worst arrival. The older route’s worker model and sidecar differ from the current inputs.

On the Ryzen 9 7900X / RTX 4080 SUPER, the current 1080p run completed 92,089 measured frames, 692 legs and 1,384 residency changes. Nearest-rank p95 was 11.571 ms and p99 was 15.869 ms. The worst frame was an east-district arrival at 25.188 ms, split into 13.042 ms for update and loading and 12.146 ms for rendering through GPU completion. All 50 workers moved in all 90 full intervals, all remained visible, every asset was released at shutdown and the late private-memory range was 1,826,816 bytes. All native pacing checks passed. The changed worker asset prevents attributing timing differences from the historical run to engine speed alone.

The paired benchmark command adds per-event distributions, hardware identity, dedicated adapter memory and staged asset hashes. Both 30-second rehearsals passed with the updated executable. At 720p and 1080p respectively, p95 was 10.46 and 11.41 ms. Both reported the same 12 staged file hashes and 33,937,162,240 bytes of dedicated adapter memory through DXGI. The full 900-second run used the pre-reporting executable at local commit `371ca05`; its hash is recorded separately. The workloads used identical staged assets. Two new Python regression tests passed and seven contradictory-input cases were rejected. Full-run details and per-event times are in `verified-reference.json` and the two-resolution result is `pair.json` in the evidence directory above.

Two current 360-frame 1080p runs with 20,000 props isolated the next performance target. Both completed the route and rendered every animated worker. With 50 workers the p95 was 18.475 ms, p99 34.366 ms and worst crossing 57.129 ms (44.677 ms update/loading). With 100 workers the corresponding values were 25.144, 42.595 and 65.579 ms (50.146 ms update/loading). Both missed the pacing targets. Focus next on synchronous scene publication during arrival. Verify any change against this same workload, asset hashes, save behavior and rendered output. The full reference hardware soak and these dense probes use offscreen rendering. Native presentation and the Ryzen 5 / 32 GB / 8 GB hardware remain separate gates.

Formatting, strict workspace lint, the focused memory regression and the full debug and release suites passed. Each suite passed 964 tests with 135 ignored. The two Python regressions also passed.

## Packaged game reports abrupt Windows exits

The current Depot Row package is `dist/portable-native-exit/Depot Row/Depot Row.exe`. The game starts a separate copy of itself with a read/wait handle to its own Windows process before entering the native loop. When the monitored process exits with a fatal Windows status in the 0xC range, the observer can still display the actual status and record the game build and PID in the per-slot report. Normal exits, handled graphics errors and console interrupts stay quiet in the observer. One bounded incident file is retained per diagnostics slot.

Two disposable Windows guests verified this with the RTX 4080 SUPER and Microsoft Basic Render Driver. Each first verified the ordinary missing-adapter dialog and its exit code. A second launch was terminated with controlled status 0xC0000005 during startup. The checker identified a separate process from the same executable displaying the incident, read the status and correct report path, matched the game PID and dismissed the observer. Eight player files kept their original hashes. Both guests relaunched and restored generation one from the existing save, rendered it, and retained the incident report after portable removal. Evidence is under `artifacts/phase-8/exit-1795093574059` in `accelerated` and `software`. The first run in `hardware` exposed an exit-code lookup error in the checker after it had already read the correct incident.

Formatting and strict workspace lint passed. Debug and release each passed 964 tests with 135 ignored. The two guest proof directories contain the retained reports, dialog text, save/load observations, profile hashes and portable removal receipts.

The test supplies the Windows exit code. It verifies reporting and recovery after process termination. The originating driver fault and behavior on a physical machine without DirectX 12 remain unverified. Next, reconcile the remaining two-district workload and performance evidence on the development PC. A matching minimum-spec PC is a separate acceptance gate.

## Depot Row graphics startup diagnosis and recovery

The current package is `dist/portable-graphics-recovery/Depot Row/Depot Row.exe` in `UBE-gait`. The render loop distinguishes a missing adapter from an unusable display surface by querying the adapter if surface creation fails. The packaged game displays a native Windows error for returned adapter, device and presentation initialization failures. The dialog points to the current process's actual rolling log when its fatal diagnostic was written, even with tracing disabled. Content and gameplay errors retain their own handling.

The packaged checker starts from an existing game save and preferences, presents the real Windows dialog, reads the message and dismisses its OK button. A playtest-only backend exclusion in the failing process makes wgpu itself return its no-suitable-adapter result. The guest verified a normal failure exit (1), no gameplay tick or Rust panic, a log containing the backend cause, and identical SHA-256 hashes for eight profile files including saves, settings and backups. The next launch restored its settings, and a separate game process loaded the existing save and rendered it. The software-rendered guest is recorded in `artifacts/phase-8/graphics-1795092818897/verified`. The accelerated guest passed the same flow with the RTX 4080 SUPER (sibling `hardware` directory). Format and strict workspace lint passed. The final debug and release suites each passed 963 tests, with 135 ignored. A physical PC lacking DirectX 12 has not been tested.

A separate disposable guest with a non-default Windows graphics diagnostics configuration terminated the native process (0xC0000005) before Rust could return an error. The saved profile remained byte-for-byte intact. This is separate from the verified missing-adapter path. The next graphics reliability item is surfacing such abrupt startup exits using an independent observer; the observer can be verified with a controlled child exit. The first desktop fixture misidentified the standard OK control; the final checker reads the actual child control and dismisses it. All earlier attempts are retained under `artifacts/phase-8/graphics-1795092818897`. Minimum-hardware and other engine exit criteria remain open.

## Depot Row keyboard and controller bindings

The current package is `dist/portable-controls/Depot Row/Depot Row.exe` in `UBE-gait`. F2 → Controls (Tab) edits individual inputs on registered actions. The controller picker accepts a fresh button press or a named button/axis choice. Duplicate slots and reserved engine shortcuts are guarded. The game adopts the complete validated map after a successful settings write, retains its active input contexts, and clears held inputs and pending edges at the menu boundary. The HUD queries that live map for interaction prompts.

The packaged game cancelled an edit and saved with F6, replaced F6 with P, added U, a West controller button and a positive right trigger, then used P and U to save in two separate processes. F6 stopped saving after Apply. The profile comparison checked the entire settings document and every unrelated action. The relaunch left the profile bytes unchanged. The Windows gamepad event-routing regression exercised neutral arming, fresh press capture, replacement and the resulting gameplay action using simulated controller events. No physical controller was used. Two early combined guest runs lost focus on the seventh game launch. The verifier now gives the independent binding scenario its own guest when combined with other settings checks. The final combined command passed all requested native scenarios, portable installation and removal. Formatting and strict workspace lint passed. Debug and release each passed 962 tests with 135 ignored. Evidence is under `artifacts/phase-8/bindings-1795091880870/verified`; final local Rust verification logs live under `artifacts/phase-8/bindings-1795091880870/hud`.

The next packaging gap is a recoverable launch failure on a machine without a usable graphics adapter. The minimum-spec performance gate and other engine exit criteria remain open.

## Depot Row display settings

The current playable package is `dist/portable-display/Depot Row/Depot Row.exe` in `UBE-gait`. F2 opens the mouse, audio and display menu. A windowed size is expressed in logical pixels and remembered while maximized or fullscreen. Apply prepares a supported presentation mode, commits validated preferences to the player's profile and then updates the window and GPU surface. A failed save leaves the draft available for retry. Custom window sizes survive a trip through the presets.

Two disposable Windows guests verified the packaged game with the RTX 4080 SUPER and the Microsoft Basic Render Driver respectively. Windows reported a captioned 800×600 client before and after Cancel, then 640×480 after Apply, maximized bounds, and a captionless fullscreen window exactly covering the monitor. Relaunch restored fullscreen; returning to windowed restored 640×480 and a further launch retained it. The GPUs reported FIFO, immediate and mailbox as the menu cycled. A deliberately locked guest settings file rejected publication. The game kept its window and presentation mode, preserved its profile bytes, and applied the same draft after the lock was released. Existing mouse, cancel, backup-recovery, pack and removal checks also passed on the hardware guest. Receipts are in `artifacts/phase-8/display-1795091366911` (`write-retry` and `software`). Formatting, strict workspace lint, and both debug and release suites passed, each with 958 passing and 135 ignored.

The next game-facing settings item is editing keyboard and controller bindings while preserving alternate and analog bindings. Minimum-spec performance and the remaining engine exit criteria are open.

## Depot Row mouse and audio settings

The `phase-6b-gait` worktree contains the updated portable game at `dist/portable-settings/Depot Row/Depot Row.exe`. F2 opens the native pause menu. The engine preserves the game’s custom action registry, suppresses gameplay input and fixed updates while the menu is open, and stores settings only on Apply. The game exposes mouse sensitivity, inverted Y and six volume controls. Display and binding editors remain open. The milestone does not close the full engine goal.

The focused regression, formatting, strict workspace lint, and both debug and release suites passed locally (957 passed and 135 ignored in each suite). A private Windows guest applied inverted Y, discarded an edit without altering the file, read the saved preference on relaunch, and recovered generation one from Backup1 after deliberate damage to the primary. The first driver used keypad scan codes for arrow keys. The corrected driver waits for its own guest window to receive focus and sends extended arrow scan codes. The first successful guest acceptance exposed a host cleanup error caused by a reused log variable. That guest was stopped by its exact session ID, and its evidence was preserved. The final fresh run passed all native checks, portable removal and guest cleanup. Local verification records are in `artifacts/phase-8/depot-settings-1795090902585`.

## Native play with unavailable or returning audio

The updated Depot Row distribution in `dist/portable-audio/Depot Row` includes its footstep sound and uses optional native audio. The windowless install probe continues to check save, settings and rendering independently. The normal Windows guest opened a stereo 44.1 kHz output. With the guest audio service stopped, the game reported no output device, opened its doors, changed camera, walked and saved. A fresh native process loaded the primary save and wrote generation two. The same state verifier used for the owner-run desktop check confirmed the complete scene, prefab door rotations, game state, camera, player position, saved tick, inventory links and backup. The software-rendered guest also passed that silent run.

The native window driver directs keys only to the process it launched. An earlier attempt to send a global simulated key missed the restore window. The isolated test now observes the save and load events and inspects the actual saved files. Restoring the guest audio service after loading reopened stereo output in that same running process. A further walk admitted footstep voices on the restored output. The optional/required/disabled policy regression, formatting, strict workspace lint and both 956-test suites passed (135 ignored per default suite). Receipts for the native windows, offscreen restore and portable removal are under `artifacts/phase-8/depot-audio-1795089948360`. Minimum-PC performance, no-usable-GPU startup, and the game-facing settings UI remain open.

## Portable Windows distribution and clean-machine save/restore

The packager builds a locked x64 game, checks all selected assets and publishes a new portable directory after generating notices, license and version metadata. `dist/Depot Row/Depot Row.exe` is the verified local example. The game links the C runtime statically. A dynamic build failed to start on clean Windows with DLL status 0xc0000135. The rebuilt import table contains no VCRUNTIME or MSVCP dependency.

On the build PC, the unmodified installed executable opened its native window outside the source tree. Two further processes used one private profile and reproduced the open doors, one carried supply, first-person preference, entire saved snapshot and GPU image. Removing the installed game preserved the saved slot and log. On a fresh offline Windows 11 guest (10.0.26100.9974), the executable discovered the adjacent asset pack, rendered 204 triangles on the RTX 4080 SUPER, wrote generation 1, and restored it in a separate process. The clean guest used the packaged offscreen check. Native window launch and portable uninstall were independently verified on the host.

Game diagnostics rotate at 2 MiB and give concurrent processes separate files. A deliberately panicking child recorded the version, a backtrace and exactly the last 200 numbered lines. Formatting, strict lint and both 954-test workspace suites passed. All seven distribution file hashes and the imported DLLs are recorded in `artifacts/phase-8/package-1795087217082/verified.json`. Re-running the packager with the same destination preserved every file.

A second clean guest rendered 204 triangles and restored the same saved state on the Microsoft Basic Render Driver (WARP). The first attempt still reported the RTX because the Sandbox configuration used incorrect XML capitalization. The corrected check requests `vGPU` and rejects any adapter except the software renderer during both runs. Evidence is in `artifacts/phase-8/package-1795087217082/warp-guest/guest/proof/`. This checks fallback functionality only. Frame rate on the minimum PC is unmeasured.

The normal game window opened on two further fresh Windows guests (RTX and WARP). Each first launch reached a positive gameplay tick from a new profile and accepted a normal close. After a separate save and restore, removing the portable game preserved the exact bytes of the saved slot, settings and runtime log. Files copied back from each guest matched the recorded SHA-256 values. See `native-guest-2/guest` and `native-warp-guest/guest` under the package evidence directory above. A first test run closed the game correctly but lost its process exit code; keeping its handle through shutdown corrected the verifier.

The remaining clean-machine startup failure check is a system with no usable graphics adapter. The complete shared library passed the source checker and pack verifier after the fence and character updates below. Minimum-PC performance and the broader engine plan remain open.

## glTF DDS textures and complete shared-asset validation

The source importer, dependency snapshot and cooker select the image specified by `MSFT_texture_dds`. The fence keeps its original geometry, PNG and asset ID and carries all nine stored RGBA8 sRGB mip levels (384×256 to 1×1). Selected external DDS sources are captured for offline cooking. A regression gives the 1×1 mip a distinctive value, changes the source after capture, and verifies the cooked output still contains that value. The checker rejects missing mip chains, damaged DDS data and invalid extension image indexes. The model cook recipe version changed so old cached models are rebuilt.

The source check covers all 19 registered assets, including parsing the UI font. The production pack check reopened and validated all 19 entries. The DirectX 12 fence test measured 751 partially covered pixels with 4× MSAA. The shadow test measured 2,278 holes and 2,449 shaded wire samples. Cold and warm caches produced byte-identical packs. Formatting, the standalone asset-check build and strict workspace lint passed. Debug and release each passed 956 tests (135 ignored in the default suites). Receipts and reports are in `artifacts/phase-8/fence-dds-1795089405183`.

## Asset checks for rigged characters

The source budget checker and model cooker now select the same importer for static meshes and animated rigs. Cooked models also retain rig validation. Static-only runtime clients still reject animated assets. The first rig-aware check exposed genuine 100× export scale on the example armature and its four mesh parts. The generator now applies that conversion to mesh coordinates, joint offsets and inverse bind translations using the original pinned CC0 file. StreetWorker retains its asset ID and uses the character budget.

The production CLI checked 5,240 triangles, cooked the rig, wrote a single-entry pack and reopened it with content validation. A comparison of all 10,534 source vertices at 33 keys in each of the five clips found at most 0.000000178 metres of movement relative to the previous asset. All ten animator integration tests and the new raw/cooked validation regression passed. Source, pack, check-pack and vertex comparison receipts are in `artifacts/phase-8/package-1795087217082/rig-acceptance`. Formatting, the standalone asset-check feature build and strict workspace lint passed. Debug and release each passed 955 tests (135 ignored). Regeneration from the pinned source reproduced the checked-in GLB byte for byte. The fence correction and subsequent library-wide verification are recorded above.

## Fifteen-minute Depot Row survival replay

The release game recorded and replayed 54,000 fixed ticks from a packed asset root. Separate Windows processes ran both sides after the loose source directory was moved aside. The route covers 60 eastbound and 60 westbound arrivals and transfers three supplies into carried inventory. At tick 27,360 each process committed and loaded generation 1 through its own native save slot. The complete persistent snapshot matched byte-for-byte after each restore, and its SHA-256 matched between processes. All seven scene assertions and four exact GPU screenshot comparisons passed. Per-tick comparison found no divergence, and the error collector recorded zero errors. A deliberately broken assertion stopped at tick 3. A different checkpoint schedule failed trace identity validation before consuming input.

Debug and release passed the shorter 1,350-tick route. Each workspace suite passed 952 tests. Default-feature-independent compilation, formatting, strict lint, the existing public interaction replay and four district walking checks passed. Full evidence is in `artifacts/phase-8/survival-replay-1795086452350/final/verified.json`. Physical presentation, target-PC frame timing and clean Windows installation are separate gates. The next shipping milestone is building a runnable distribution with a regenerated notices file and verifying it outside the source tree.

## Create a district on an empty grid square

F3 now creates an authored district through Ctrl+Shift+N. The arrow keys select a square, Enter commits an empty district and selects its anchor, and Esc cancels. The creator reserves the root ID against the current catalog and live scene. A stale editor that chooses an occupied square or encounters a failed catalog rename keeps its original scene, allocator and selection.

The unattended inspector walkthrough creates a west district, places a collidable crate, undoes and redoes placement, moves it one metre and publishes. Separate Windows processes then open the loose and repacked assets, checking the restored anchor, rendered crate identity, collision distance and an original neighboring crate. The packed run uses a directory with the loose root moved aside.

Debug and release each passed 952 workspace tests, eight offscreen inspector tests, two GPU picking tests and four district walking tests. The new district's collision hit at 1.5 metres in each cold reader. Both neighboring file digests and the new district digest matched their manifest pins. Strict lint, formatting, the watched mesh check and five actor checks passed. Local evidence is in `artifacts/phase-8/district-create-1795085754867/verified.json`.

The long survival-loop replay, clean Windows installation and minimum-spec performance remain open. The next replay work can reuse the persistence example’s tested interaction recorder and disk-backed walking/save/load fixture.

## Publish one edited district from F3

Ctrl+Shift+S now publishes the selected resident district in a loose .world.json catalog. New scene bytes and metadata are installed as an immutable revision before a single catalog rename. Existing revisions remain available for older saves. The live streamer adopts the new file pin after a successful commit. Separate dormant origin metadata preserves the existing resident origins list and lets an edited district be published after a trip away, a game save and a later return.

Debug and release each passed 951 workspace tests, seven offscreen inspector checks, four district walking checks and two GPU picking checks. Cold Windows child processes opened the edited district and its unchanged neighbor from both loose assets and the repacked game with loose assets moved aside. They confirmed the restored prefab's persistent member, GPU selection and approximately one-metre collision distance. A held catalog handle, stale editor, competing lock, bad resource reference and incompatible anchor exercised the rejection paths. Formatting, strict lint, base-feature compilation, actor and watched mesh checks passed. Local evidence is in `artifacts/phase-8/district-publish-1795084155081/verified/verified.json`.

The next authoring milestone is creating a new district directly in F3 and building it out through the prefab tools. Full project completion, the long survival replay, minimum-PC measurements and clean Windows installation remain open.

## Searchable prefab palette and reversible placement

F3 now places registered prefab definitions with P. Type part of the asset path, choose a matching definition and press Enter. The engine prepares the definition on the asset worker and validates the candidate scene, render resources and collision before making the placement visible. Placement in a streamed world uses the resident district at the selected pivot. Delete removes the instance selected through its anchor or a member. Ctrl+Z and Ctrl+Y share history with edits to transforms and component fields.

Both local workspace suites passed 950 tests, with six additional offscreen inspector checks passing in each profile. The new game-host check placed a two-node crate under a resident district, verified its visible image and raycast distance, removed and restored it by stable member ID, moved it, undid an explicit deletion, and loaded its earlier F5 workspace scene with F9. It also covered a malformed definition, an invalid model, search with no matches, cancellation and retry. Scene-level checks preserved an overridden game component and the latest runtime-only value, handled unrelated slot reuse, and rejected externally attached children, stale edits and duplicate restoration. Formatting, strict lint, GPU picking, watched mesh reload, animated actors and district walking passed. Evidence is in `artifacts/phase-8/prefab-editor-1795082959205/final/verified.json`.

Next is streamed-district publication. Publish the selected loose cell and its catalog checksum consistently, preserve the neighboring district, cold-load both, then exercise repacking. F5 currently writes the resident workspace scene. Physical use of the palette in a visible window, minimum-spec timing and clean-machine acceptance remain open.

## Game component field editing

F3 now lets game authors select one entity, press K, and edit a declared persistent component property. The keyboard editor covers booleans, integers, numbers, text and three-number vectors. Edits check for stale values, run the game codec and validator, preserve adjacent fields and other components, and share the existing undo history with transforms. Custom codecs may round a value. A codec that changes a sibling during the edit is rejected.

The local debug and release workspace suites each passed 949 tests. All five offscreen inspector checks passed in each build, including a supply crate that rejected 101 supplies, accepted 18, saved its Unicode label, and restored both fields with F9. The same route exercised three mixed undo/redo steps, while scene tests checked sibling and transient data, protected fields, stale edits and canonical numeric values. Formatting, strict lint, GPU picking, watched mesh reload, animated actors and district walking checks passed. Evidence is in `artifacts/phase-8/fields-1795082094356/verified.json`.

The property editor currently uses the keyboard. Physical typing in a visible window, OS input-method composition and minimum-PC timing remain unverified. Next is resource-aware prefab placement and reversible history. Reference pickers, streamed-district publication, the long survival replay and clean-machine acceptance remain open.

## Inspector multi-selection and atomic group edits

Shift+click toggles membership. Shift+Tab adds an entity, including invisible markers. White pivot markers identify the selection and the most recently added entity sets the rotation/scale pivot. Keyboard nudges and mouse handles edit the entire group. A selected parent carries selected descendants through the world delta once. The scene validates disjoint root edits and their physics subtrees before publishing. One undo/redo restores the group's transforms and selection. Stale members, changed selected ancestry, or an invalid physics subtree reject the entire operation.

Both local workspace suites passed 947 tests. Debug and release offscreen checks picked three rendered objects with the native application's button handler, confirmed all three visible selection markers, and dragged two independent roots plus one selected child 0.506261 m. Preview and committed images matched exactly. One undo restored the initial image and collision distance. Tests also verified world rotation about the active pivot, bounded proportional scaling, recovery after rejected history operations, and rejection of a descendant sphere's invalid transform without touching the first root. The selection count shares the entity header to preserve the existing timing panel at smaller window sizes. Formatting, strict lint, GPU picking, animated actors, watched meshes and district walking/save checks passed. Evidence is in `artifacts/phase-8/group-edits-1795080954063/final/verified.json`.

Physical mouse use in a visible window and minimum-PC editor timing remain unverified. The next inspector milestone is editing registered game component fields with validation, undo/redo and workspace persistence. The existing codec applies a complete persistent record set; preserve sibling components during individual field edits. Prefab placement, district publication, long survival replay and clean-machine packaging remain open.

## Inspector translation and rotation handles

F3 now offers world-axis move handles (G) and rotation rings (R) on the selected transform. The editor uses physical cursor positions, the rendered camera and display scale to draw and hit-test each handle. During a drag, only presentation changes. Releasing writes one validated world transform, synchronizes collision and records a single undo step. Escape, focus loss, leaving the client area, resizing or releasing over the inspector cancels the preview. If the target moves externally or changes parent, the drag is discarded. Joint-bound models still use their joint offset for visual placement.

Both local workspace suites passed 941 tests. Debug and release offscreen inspector checks moved an object 0.3164 m under a rotated, scaled parent, previewed its child, checked collision before and after release, and reproduced the original view and physics on undo. Rotation preview and committed images differed by zero pixels in both profiles. The fixtures also checked redo, protected history across cancellation, all three world axes from an oblique camera, projected coordinates at three viewport sizes, and rejection of a rotation requiring shear. Formatting, strict lint, GPU picking, mesh reload, animated actors and district walking passed. Evidence is in `artifacts/phase-8/gizmo-1795080067768/verified.json`.

A physical mouse drag in a visible native window and minimum-PC drag performance remain unverified. The next inspector milestone is multi-selection with an atomic group edit and a single grouped undo entry, including a parent and child selected together. Component and prefab editing, district publication, the survival replay and clean-machine packaging remain open.

## Inspector viewport selection

Open F3 and left-click a visible model to select and edit it. Clicking the sky clears the selection. Tab still reaches invisible entities. Picking runs a depth-tested GPU pass for the click, using the frame's camera, geometry, material alpha, instance transforms and skin poses. Physical cursor coordinates are checked against the scaled inspector panel. The application resolves a native click before handling the next edit keystroke. The headless host provides the same GPU selection through `GameHost::pick_view`.

Both local workspace profiles passed 937 tests. Debug and release offscreen tests selected overlapping models without colliders, edited just the front object, cleared selection on sky, and checked reverse-camera visibility. Separate GPU tests verified original submission indices after skipped draws, transparent and masked surfaces, and off-center pixels moving into and out of a posed character silhouette. Using a local GPU draw number initially misidentified objects across batches. Encoding the source item in instance data fixed the failure. The scaled-panel check, strict lint, formatting, watched mesh reload, animated characters and disk/memory district walking passed. Evidence is in `artifacts/phase-8/picking-1795078941299/verified/verified.json`.

The input tests exercise the application's button handler offscreen. Physical mouse interaction in a visible Windows window and minimum-PC picking latency remain unverified. Next are viewport drag handles with a single undoable edit per drag. Streamed district editing, multi-selection, the survival replay and clean-machine packaging remain open.

## Crash-safe F5 workspace saves

F5 publishes a complete resident scene through a same-directory rename. Both game builds recovered after a Windows reader prevented replacement. The previous scene stayed byte-for-byte intact, undo and redo still worked, and a retry followed by F9 restored the edited state. Files kept their inherited or protected Windows access lists. The existing in-place scene writer remains available to its original callers.

Local debug and release suites each passed 936 tests. The fault checks stopped a separate process after it flushed partial contents, injected a write failure on first save and overwrite, and controlled two overlapping writers. Both native offscreen inspector checks, watched-mesh reload, animated characters and disk/memory district walking passed, along with strict lint and formatting. Evidence is in `artifacts/phase-8/atomic-scene-1795078002646/final/verified.json`.

This covers process interruption on local scene files. A killed writer may leave an ignored temporary sibling. Physical power loss and coordinated publication of district files with their catalog remain unverified. Other open Phase 8 tasks include mouse picking, transform handles, multi-selection, component and prefab editing, the long survival replay and clean-machine packaging.

## Inspector transform history

The F3 inspector records the last 128 successful transform changes across entity selections. Ctrl+Z undoes the last edit, Ctrl+Y or Ctrl+Shift+Z redoes it, and the inspector shows the available counts. The scene setter validates both directions and the native command path updates collision immediately. History uses persistent entity and parent IDs plus the expected local transform. Changing selection, closing F3 and saving preserve history. A different edit after undo drops the superseded redo entries. A missing target, changed parent or externally modified transform leaves the scene and history cursor intact. Undo can be retried after a streamed entity returns. F9 workspace replacement and successful save-slot restoration clear history.

Both complete workspace suites passed 932 tests. Debug and release offscreen checks exercised the application's normal keyboard command handler. A 0.1 m nudge changed 5,475 pixels and reduced the physics ray distance from 2.50 to 2.40 m. Undo and both redo shortcuts reproduced the expected images exactly. The test read the actual F5 file, used F9 to load it and verified that old history could not alter the replacement scene. Strict lint, formatting, watched mesh, animated character and district walking/save cases also passed. The offscreen check does not establish physical Windows focus behavior. Evidence: `artifacts/phase-8/inspector-history-1795077052205/verified.json`.

The baseline and remaining authoring, replay and shipping gates are in `docs/plans/PHASE-8-tools.md`. Atomic workspace file publication, district-file editing, picking, gizmos, registry editing and multi-selection remain open. Phase 7 minimum hardware and high-density arrival timing remain separate open measurements.

## Player-built structures across district eviction and process restart

`Scene::world_cell_placement` converts a desired world transform into the loaded district anchor reference and checked local transform for `GameplayContext::instantiate`. A missing catalog, uncharted coordinate or unloaded district returns no placement. Invalid coordinates and transforms that require shear return errors. The conversion uses the same hierarchy math as world-preserving reparenting. Tests cover a translated, rotated and scaled anchor, a negative cell boundary, absent/dormant cells and nonrepresentable transforms. Games own placement rules, material costs and persisted entity references.

In the loose and packaged Depot Row examples, a game action placed a collidable prefab across a lane after the west district loaded. The player looted supplies, walked to the east district, evicted the west, then wrote an ordinary save slot and shut down. A fresh reader process loaded the slot with the west district still absent. The saved entity ID was new to the authored files. Its row, prefab record and reference to its parent were all present in the dormant district. On return, the structure blocked the player at X = −5.28 m, the looted container held nine supplies and the 320 × 240 camera capture matched the original pixel for pixel. A game command removed the structure, changed 43,279 pixels and let the player walk through to X = −11.03 m. The structure stayed removed after leaving and returning again.

All four loose/pack and debug/release combinations passed in separate reader processes. Packaged runs used the pack with the loose directory moved offline. Both complete workspace suites passed 928 tests, strict lint and formatting passed, and the existing authored-district restart, character and watched-mesh checks passed. Screenshots are rendered test geometry. Evidence and per-run image paths: `artifacts/phase-7/placed-structure-1795076253158/verified.json` in the gait worktree. The denser arrival hitch, target-hardware measurements and outstanding authoring and shipping work remain open.

## Tracked memory budgets in a live game and offscreen district view

Games can set `AppConfig::with_memory_budgets` for CPU, GPU and controlled audio. F3 shows usage and limits, marks overages, and offers exact bytes on hover. The native frame loop logs each pool crossing while F3 is open or closed. A skipped presentation keeps the last complete measurement. Games and the offscreen benchmark can query the same counters. The game-builder guide describes the exact pools, their separate allocation limits and their advisory defaults (512/512/64 MiB). OS-private and driver memory remain separate measurements.

Both workspace suites passed 927 tests. Strict lint, formatting, offscreen character and watched-mesh checks, and four district walking/save checks per build passed. The inspector test sampled while closed, verified two warning events across two exceedances with recovery, then checked the actual egui text and overage indicators for empty and populated scenes. It exercised the inspector without taking desktop focus. Pool math covers shared shadow staging, queued assets, stream reservations and saturation.

Two 30-second offscreen district traversals with 5,000 props and 50 walking characters completed 61 residency changes at 720p and 56 at 1080p. Both met the pacing gate during those runs and released their assets at shutdown. Each produced three memory samples. The final tracked CPU charge was 255,095,839 bytes in both cases. GPU increased from 17,239,784 to 35,671,784 bytes, exactly the expected additional 18,432,000 bytes for the larger HDR, depth and output textures with AA off. Controlled audio remained idle. These short runs verify the counters; the recorded 15-minute tests below remain the sustained evidence. Verification: `artifacts/phase-7/memory-budgets-1795075287784/verified.json` in the gait worktree.

Open scale items include minimum-hardware measurement and the dense 20,000-prop arrival hitch. The full engine also has outstanding authoring, replay and shipping acceptance.

## District save capture on populated crossings

A temporary timing probe on the previous build measured 3.54–8.95 ms assembling a 10,006-entity district document, plus 3.75–4.97 ms writing its canonical content into the save fingerprint. Cell capture now filters by live scene slots and resolves ordinary parent numbers from the existing slot-ordered entity list. Siblings reuse the previous parent lookup. Neighbor component codecs still run in the original order. The file format and fingerprint algorithm stay compatible with existing saves.

Four alternating release comparisons on the development PC used 20,000 props, 50 visible animated workers, 720p and 360 frames per run. The median of per-run arrival medians went from 43.85 to 41.38 ms, eviction from 33.91 to 31.45 ms, and full-frame p99 from 35.50 to 34.01 ms. The slowest crossing per run had a median of 54.19 ms before and 47.18 ms after. One arrival pair regressed, and p95 was effectively flat (14.67 to 14.78 ms). The short runs support a modest crossing improvement. The denser map still needs a sustained pacing pass. Minimum-hardware performance is open.

Both workspace suites passed 925 tests each, including explicit parent-number checks with empty slots and interleaved families. Strict lint, formatting, offscreen animated-character and mesh-reload tests, and four disk/in-memory walking checks per build passed. Tested district save sections matched prior evidence. Both authored district files matched on all eight moving runs, and the static comparison produced identical pixels. Local evidence in the gait worktree is at `artifacts/phase-7/district-fingerprint-1795074546246/verified.json`. Further arrival profiling can isolate asset-reference enrichment and fingerprint encoding.

## Populated neighborhood benchmark matrix

`python tools/benchmark.py --neighborhood` now runs 32 release scenarios: 100, 1,000, 5,000 and 20,000 props crossed with 0, 10, 50 and 100 navigating animated workers, at 720p and 1080p. Each case records the selected GPU and active AA, retains a screenshot and raw report, and separates update/loading time from render/GPU time on every residency change. The aggregate retains failed cases and finishes the remaining combinations. Functional failures produce a nonzero exit code. Hardware-dependent pacing misses remain explicit on individual cases. Existing renderer matrix commands and defaults still work.

Initial trials showed that 100 workers extended into the camera's near edge and the player crossing lane. Additional crowd rows now extend down the street behind the 50-worker formation. Short crossings use the same separate player lane as the sustained traversal and streamed barricade check. This changes the short scenario's grid row from 0 to 4. Movement, visibility, collision, timing thresholds and the required five observed transitions are still enforced.

All 32 scenarios completed three crossing legs and five expected residency changes on the development RTX 4080 SUPER. Every worker moved with visible animated geometry. All four time-budget misses occurred with 20,000 props and either 50 or 100 agents. At 1080p with 5,000 props and 50 workers, p95 was 7.59 ms, p99 12.37 ms and the slowest transition 16.50 ms. With 100 workers these were 15.08, 19.01 and 22.51 ms. At 1080p with 20,000 props and 50 workers, p95 was 16.62 ms but p99 reached 35.78 ms. Use these as measurements for a synthetic scene with edge smoothing off. Minimum hardware remains unverified.

Both workspace suites passed 924 tests, strict lint and formatting passed, the original eight renderer cases passed, and the separate streamed barricade and dusk lighting graphics checks passed. A 30-second 100-worker patrol completed 2,289 frames, 17 legs and 34 district changes. The game-builder guide includes the command and hardware-specific examples. Matrix output and verification are in `artifacts/phase-7/neighborhood-matrix-1795073101497/crossing-lane/matrix.json`, `verified-matrix.json` and `verified-qa.json` in the gait worktree. The sustained result below identifies arrival work as the outstanding dense-map hitch.

## Sustained dense district traversal at 720p

On commit `591032e` the Ryzen 9 7900X / RTX 4080 SUPER development PC completed 900 seconds, 68,215 measured offscreen frames, 513 legs and 1,026 residency changes with 20,000 authored props. All 50 patrolling workers moved in each of the 90 ten-second intervals. The global p95 was 16.406 ms and p99 was 40.088 ms. The slowest transition was 65.340 ms. Of 513 arrivals, 303 exceeded 50 ms. None of the 513 evictions exceeded that limit. The slowest arrival used 51.902 ms updating and loading, plus 13.437 ms rendering and waiting for the GPU. The dense workload meets the global p95 target and misses the p99 and maximum crossing targets.

Private commit ranged from 365.52 to 374.00 MiB and varied by 2.13 MiB over the final 180 seconds. The fitted late slope was −0.65 KiB/s. The engine retained three to four live assets, two cached assets and 1,860,760 bytes of engine-managed GPU asset data, then released ownership at shutdown. Windows per-process GPU counters were collected from process age 137 to 896 seconds: across 77 observations they stayed at 177.51 MiB dedicated and 90.63 MiB shared. This covers the synthetic scene on the development GPU. The reference minimum hardware still needs its own run.

The independent check replayed every CSV tick and residency change, inspected authored prop counts in both files, verified the interval and memory assertions and counted late arrivals separately from evictions. Evidence from the gait worktree: `artifacts/phase-7/district-bindings-1795071843157/verified-soak.json` and `artifacts/phase-7/district-bindings-1795071843157/verified-driver.json`. Use the durable frame trace to compare future arrival changes.

## District model bindings and sparse resource checks

On the same 20,000-prop, 50-worker release route, an instrumented run measured 11.90–13.71 ms updating asset bindings on the three measured arrivals. A follow-up instrumented run measured 5.39–7.67 ms. Static placements now share the first ordinary model request for the same asset ID, hint and loader type within a synchronization pass. Each entity retains its own lease and pose. Explicit retries and scoped requests preserve their existing failure and invalidation checks. Model, material and cooked-mesh binding visits retain slot-order admission while skipping entities without the relevant component.

Four alternating pairs with timing probes removed compared the new build to `32eaa5d`. Typical arrival fell from 54.97 to 43.68 ms and typical eviction from 41.92 to 35.61 ms. The median of the four worst transitions fell from 63.99 to 51.18 ms. The slowest new crossing was 61.55 ms. Median full-frame p95 was 15.92 ms and p99 was 36.55 ms. The short run still exceeds the 33.3 ms p99 and 50 ms maximum-transition targets.

Each workspace suite passed 924 tests. Formatting, strict lint, five offscreen character tests, native mesh reload, and eight loose or packed district walking checks passed. Original save sections, authored district files and static pixels matched. A new regression exercises reverse component insertion order, explicit asset IDs, duplicate static placements and an animated binding with the same path. Evidence is in `artifacts/phase-7/district-bindings-1795071843157/verified.json`. A separate 15-minute 720p traversal will check sustained dense-map memory and frame pacing.

## District arrival identity and save compatibility

At 720p with 20,000 props and 50 moving workers, four alternating pairs of 360-frame runs compared the final release executable with `4ec9868` on the development Ryzen 9 and RTX 4080 SUPER. The median of each run's typical arrival fell from 64.91 to 52.86 ms. The median of the four worst transitions fell from 72.31 to 57.00 ms. The slowest new crossing was 66.23 ms, above the 50 ms ceiling. Full-frame p95 was 15.40–16.35 ms and the median p99 was 41.20 ms, above the 33.3 ms target. Typical eviction was 39.21 ms versus 38.06 ms in the previous build. Minimum-hardware and sustained dense-map performance remain open.

The file worker now retains the validated identity sequence in source row order. Publication consumes it from the same immutable decoded file and checks the selected manifest, parent graph, target scene and resource preparation before swapping in the district. In-memory cells and legacy scene documents still validate their identities during import. Repeated component insertion reuses the store's type check, including validation on registry replacement. Asset IDs write their canonical 32 lowercase hexadecimal digits in one formatter call.

Debug and release each passed 923 workspace tests, formatting and strict lint passed, and eight offscreen district-crossing checks passed. The new test exercises a child preceding its parent, sparse local IDs up to u32::MAX, duplicate IDs, and transactional rejection of a missing parent. Source and packed save sections match the earlier accepted runs. Both builds authored byte-identical district files on every traversal and rendered identical static pixels. Evidence is in `artifacts/phase-7/district-arrival-1795070860791/final/verified.json`. Profile the remaining publish-frame work, especially asset binding synchronization and fixed-step work after the staged scene is committed.

## Dense district rendering and remaining crossing hitches

Four alternating pairs of 360-frame release runs compared the working build with commit `0aa5aa6` at 1280 × 720 on the development Ryzen 9 and RTX 4080 SUPER. Each run drew the same 20,000-prop map and moved 50 animated workers. All four new runs met the 16.7 ms p95 target (15.23–15.58 ms). The median p95 fell from 22.80 to 15.38 ms. Median p99 fell from 47.88 to 43.63 ms, above the 33.3 ms target. The slowest district transition across the four new runs took 73.49 ms against a 50 ms ceiling. Synchronous district arrival remains the next profiling target. These short runs do not establish sustained dense-map performance or minimum hardware support.

Repeated static props now share a resident-model lookup for each frame. Animated actors and sparse entity slots retain independent lookups. Streamed presentation reuses its ordering while both runtime and persistent identities match. It still reads current transforms, camera coverage and visibility. Opaque objects avoid unused depth calculations, and each draw validates and inverts its transform once.

Both debug and release passed 922 workspace tests. Strict lint, formatting, five offscreen character checks and one native mesh-reload check passed. The debug and release lighting checks each reproduced all 89 earlier captures in both source and packed layouts. Static district pixels and the authored district files matched the previous binary exactly. One release Windows file-sharing test initially failed during post-lock recovery. It passed in isolation and in the repeated full release suite. Evidence and first-failure logs are under `artifacts/phase-7/dense-render-1795069593161` in the gait worktree.

## Dense district capture and publication

Compared the previous release executable with a candidate on the same 720p route, 20,000 props and 50 navigating workers. Four runs per build alternated which executable ran first. The median of each run's typical arrival frame improved from 88.15 to 64.59 ms. The corresponding eviction frame fell from 61.51 to 42.83 ms. The median worst transition fell from 96.62 to 82.57 ms and complete-frame p99 fell from 68.28 to 48.83 ms. Complete-frame p95 moved only from 22.67 to 22.56 ms. This workload still exceeds the 50 ms maximum transition and 16.7 ms p95 targets.

Cell capture keeps the full scene's local numbering and validates neighboring custom component codecs, but only allocates save rows for the district being captured. The exporter binds typed stores once. Document import shares validated model and material path strings across repeated placements while applying optional asset IDs separately on each row. Parent edits carry a leaf's depth directly, avoiding traversal allocations on decorative props. Identity preparation reserves storage for the known input length.

Every dense run authored byte-identical district files and retained the expected triangle, draw, skinned primitive and moving worker counts. A separate static 20,000-prop crossing produced a pixel-identical frame with both binaries. Eight native persistence checks passed across debug and release. The complete saved loose-file and packed-file district sections and the evicted district catalog matched the earlier version-5 outputs. Both workspace suites passed 921 tests each, including rejection of an invalid neighboring codec without unloading anything and preservation of distinct IDs on a shared path. Formatting and strict lint passed. Evidence is in `artifacts/phase-7/district-capture-1795068494239/verified.json` in the gait worktree. The remaining dense work includes synchronous arrival and the cost of drawing two resident districts.

## 1080p sustained district traversal

On the same development PC and commit `5fdd5dd`, the 900-second 1920 × 1080 release traversal completed 89,505 offscreen frames, 672 crossing legs and 1,345 residency changes. Each of the 90 ten-second windows saw all 50 workers move. The tick-by-tick CSV measured p95 11.988 ms, p99 22.786 ms and a worst residency change of 36.012 ms. The workload stayed within all three pacing targets. It used the same 5,000 props and two authored district files as the 720p run.

Process private commit ranged from 347.12 to 354.22 MiB. The final 180 seconds varied by 2.64 MiB with a fitted slope of −1.56 KiB/s. Three to four assets were live and eight were cached. Engine-managed GPU asset storage held at 1,860,760 bytes. The separate Windows driver counters were collected on the 720p run. Independent verification checked every 1080p frame's tick, district sequence and timing, all 90 memory samples, and zero ownership at shutdown. Evidence is in `artifacts/phase-7/district-soak-1795066934495/verified.json` in the gait worktree. Minimum-hardware and 20,000-prop performance remain open.

## Sustained repeated district traversal

The instrumented 720p release street completed 900 seconds of continuous traversal with 5,000 props and 50 patrolling workers. The player crossed between the two file-backed districts 725 times, producing 1,451 changes to which districts were resident across 96,578 rendered frames. All 50 workers moved in each of the 90 ten-second intervals. The highest interval p95 was 11.41 ms, the highest interval p99 was 23.49 ms, and the worst residency change took 33.47 ms. These measurements include simulation, file readiness waits and offscreen rendering through GPU completion. This run used the Ryzen 9 development PC.

Private process commit ranged from 346.67 to 355.76 MiB; in the final three minutes it varied by 2.32 MiB, with a fitted slope of +0.12 KiB/s. Engine samples showed three to four live assets, eight cached, and 1,860,760 logical GPU asset bytes. Dedicated GPU usage was 177.51 MiB and shared GPU usage was 90.63 MiB at each of 86 separate Windows process samples, from process age 43 to 895 seconds. Asset ownership and outstanding work returned to zero at shutdown. The district files share their buildings and prop models. More varied game asset sets need their own measurements.

A final 30-second 720p rerun also saved an individual timing record per frame. Independent checks reconstructed the residency sequence and measured 11.13 ms p95 and 22.25 ms p99 over its 3,241 frames. Both workspace suites passed 919 tests each, including the plateau check's regressions for increasing private commit and GPU assets. Strict lint and formatting passed. Evidence is in `artifacts/phase-7/district-soak-1795066934495/verified.json` in the gait worktree. The next scale check is the 15-minute 1080p repeat. The 20,000-prop district and proposed minimum PC remain separate open gates.

## Faster first-time navigation around a streamed obstacle

On the 720p development-PC street with 5,000 props and 50 moving workers, the first new barricade took 1.194, 1.168 and 1.157 seconds to publish a usable navigation graph. Across three runs per version, the median fell from 4.241 to 1.168 seconds (72.5%). All workers advanced, the observed worker physically cleared the wall, and no stale path was visible while the new graph was pending. Eviction and re-entry each needed zero rebuild ticks. Debug passed the same behavioral checks.

The builder validates adjacent walking steps with the character controller first. On a complete, single-level patch it can connect distant points through those steps. Around missing links, borders, height changes or stacked floors it still checks longer connections and diagonal corner clearance. A mixed wall, curb and overlapping-floor test compared the new graph against exhaustive native walks. Of 13,714 accepted directed connections, 11,332 remain (including 6,320 long links). Each of the 2,382 omitted connections had a directed, equal-length route in the retained graph. Raw paths on open floors can have more waypoints.

Both local Windows workspace suites passed 918 tests each. Workspace formatting and strict lint passed. Frame-by-frame verification and timings are in `artifacts/phase-7/walking-links-1795066258429/verified.json` in the gait worktree. This still leaves roughly a second of NPC route downtime for an unseen layout on the test street. Dense district frame pacing, long-run memory measurements and minimum-hardware verification remain open.

## Navigation when a streamed barricade closes and reopens a street

A new unattended street check starts 50 physical, animated workers in a 5,000-prop neighborhood, then walks the player across the boundary that loads a solid barricade. The observed worker initially has a route through the opening. When the wall arrives the old route is hidden, the ground behind the wall footprint leaves the walkable grid, and the new route takes the worker around the side. Its measured position clears the physical wall. All 50 workers advance. The player returns west until the wall is evicted and then crosses east to reload it. The final fixture uses a separate observer lane to avoid collisions with workers near their destinations.

Navigation now retains the current graph and at most one earlier graph per profile owner. Reuse requires equal navigation settings, collision filters, collider identities, poses, groups and geometry. Boxes, spheres and capsules compare their exact native dimensions so recreating them from a district file can recover the same layout. Convex and triangle meshes require matching native shape identity. A restored graph receives a fresh publication identity, so jobs and routes from an earlier visit cannot become current again. Unavailable collision, owner replacement and shutdown clear retained graphs. Cancelled work can also retry if its requested geometry returns before the worker finishes.

The previous release needed 4.28 seconds to rebuild when the wall appeared and another 4.28 seconds after eviction. In three final 720p release runs, the first encounter still took 4.22–4.35 seconds before the graph was ready. Eviction and re-entry both published a usable graph on the first observed simulation tick, with zero ticks spent rebuilding. This timing measures graph availability. File loading, drawing, and the bounded search for an individual agent's new route can take additional time. Debug also passed the crossing and both reuse checks. The unchanged first-encounter delay remains an NPC responsiveness issue for unseen geometry. Dense district frame pacing, the soak, memory measurements and independent minimum-hardware verification also remain open.

The complete local Windows suites passed 917 tests in each profile. Strict workspace lint and formatting passed. Independent checks of the frame logs verified the residency sequence, ground accessibility, absence of a stale path during rebuilding, physical clearance, recovery ticks and worker counts. The guide describes the reuse limits. Evidence is under `artifacts/phase-7/streamed-nav-1795065127057/verified.json` in the gait worktree.

## Dense district snapshot and loading costs

Timed the existing 20,000-prop, 50-worker crossing on the development PC. Temporary timing probes on the previous engine measured about 50–54 ms to capture the published or departing district during the moving traversal. Capturing one district serialized the entire active scene, and each entity repeated registry compatibility and component store lookup. The probes were removed after measuring.

Scene and prefab-validation document export now binds the persistent component encoders once per immutable scene. Rows still use each registered codec and apply the existing per-entity size budget, type order and value validation. File-origin signatures buffer writes to SHA-256. During scene loading the runtime resolves each distinct asset hint once per enrichment pass. Parenting a decorative leaf skips body-space calculations when both shape and body are absent. Transforms on branches with descendants and on actual physics leaves still receive their original validation.

Compared the two previous uninstrumented 720p release runs with three new ones using the same two files' authored geometry, five residency changes and 360 measurement frames per run. At 20,000 props the median of the worst transition in each run fell from 134.47 ms to 91.89 ms. The three new worst transitions were 109.15, 86.99 and 91.89 ms. Median p99 improved from 91.16 to 72.76 ms. Median p95 was 23.56 ms versus 23.23 ms previously. All runs retained the draw and triangle counts, 50 moving animated workers, and 650 visible skinned primitives. Two 5,000-prop 1080p control runs met all pacing targets again. Dense performance still misses the 50 ms transition and 16.7 ms p95 targets. Remaining work includes reducing synchronous district materialization and rendering the dense resident street within budget, plus the soak and minimum-hardware checks.

Both local Windows workspace suites passed 914 tests. Formatting and strict workspace lint passed. Loose-file, packed-file, repaired-file and in-memory save/load crossings passed in both profiles. The complete saved district sections from the loose and packed runs matched their pre-change version-5 counterparts, including the file-origin signature and the dormant edits. A new regression compares bulk and individual component captures on reused slots and invalid values. One preliminary packed check reported denied hard-link access. The native Windows runs above passed. Local timing and compatibility results are in `artifacts/phase-7/dense-trace-1795064306369/verified-timings.json` and `verified-tests.json` in the gait worktree.

## Crowded file-backed district crossing

The street example now measures two loose districts with the existing physical, navigating and animated workers. A walking controller loads the neighboring district, passes the old district's retention boundary, reverses through both boundaries, and re-enters the second district. The five expected changes are verified against live anchor identities. Each district owns five buildings and its share of the props. The road, navigation geometry and 50 agents remain resident. A fixed overview keeps all 650 skinned mesh primitives visible. Frame time includes readiness waits, the fixed update, drawing and GPU completion. Navigation startup, screenshot capture and evidence collection are outside the measured interval.

At 5,000 total props, all three release runs at each resolution met the frame pacing thresholds on the development PC. Each ran for 360 measured frames. At 1280×720 the median per-run p95/p99 was 11.46/31.98 ms, with a worst transition of 41.75 ms. At 1920×1080 the corresponding times were 12.26/26.71 ms and 45.84 ms. All 50 workers advanced and animated across each traversal. Between 46 and 50 exceeded the motion threshold on individual transition ticks across the seven measured runs.

At 20,000 total props and 1280×720 the same route, motion and draw assertions passed. Frame pacing missed all three targets at p95 23.51 ms, p99 90.89 ms and worst transition 131.60 ms. This identifies a repeatable dense-cell hitch for profiling. The benchmark command and report fields are in the game-builder guide. Open work includes dense-cell timing, changes to navigation geometry during crossings, the extended memory/asset/GPU soak and independent minimum-hardware validation.

Local checks passed for formatting, strict all-target/all-feature street lint and the street package tests (3 passed, 5 opt-in checks skipped by Cargo). The original resident-mode release benchmark also passed. The seven streamed release reports, their screenshots and the independent checks of scene contents, district sequence, timing and frame budget are under `artifacts/phase-7/crowd-crossing-1795063978657/verified.json` in the gait worktree.

## Background district files, clean eviction and saved overrides

Game authors can encode an ordinary district scene with `WorldCell::encode_file` and ship its manifest entry with the game. `Scene::configure_world_cell_files` reserves authored IDs without loading district bodies. On approach the existing asset workers read, bound and decode the selected file. The registry scope, document digest, grid and identity reservation guard publication. Replacing the world or leaving a failed selection retires its attempt. A later approach can read a repaired file. Prefab and renderer work still follows the existing resource path.

An arriving file records a signature of the actual published content. On eviction, persistent identity and parent relationships distinguish real edits from local slot numbering and unrelated world allocations. Unchanged cells become small file references again. Edits and removed entities remain in the dormant scene. The ordinary save slot uses version 5 when file references or resident file origins are present, and reads the existing in-memory version 4 and ordinary versions. A file-backed save must travel with the matching authored scene files and other normal game assets.

The loose test started the western district while the eastern scene file was absent, supplied the eastern bytes later, and completed the walking, collision and cold save/load trip. The packaged test used a real pack with its entire loose root moved offline. The manifest was supplied by the game in both cases. Each trip ran 1,288 measured moving-camera frames and six measured arrivals or evictions, checked the edited door and nine remaining supplies, and exercised an unchanged eastern cell being evicted and loaded again. A separate test presented different bytes containing valid JSON, verified that the previous neighborhood and loot survived rejection, then repaired the file and successfully reapproached. Unit tests also exercised duplicate IDs, admission rollback, allocator reservations and removal of a placed prop.

Across three release repetitions per storage mode on the development PC at 1280×720, the median per-run p95 was 0.68 ms for both. The slowest of the 18 measured transition frames for each mode was 2.97 ms for loose files and 2.91 ms for the pack. The largest frame overall was 6.58 ms. These timings include the readiness waits, tick, drawing and GPU completion for a small street with 12 buildings, 12 prefab props and no NPC crowd. Startup and save-slot IO are outside the frame timings.

Both local Windows workspace suites passed 913 tests. Formatting and strict lint passed. Loose, packaged and repaired-file walking checks passed in debug and all three release repetitions. The prior version-4 walking and save-slot acceptance passed again in both profiles. Independent checks verified the file hashes, saved dirty cell, clean eviction record, transition counts and frame timings. See `artifacts/phase-7/file-cells-1795063400223/verified.json` in the gait worktree.

Next exercise file-backed crossings with 50 moving agents and representative prop density, measure navigation and collision during entry, then run the 15-minute traversal and minimum-PC checks.

## Player-driven cell crossings and ordinary save slots

Both runtime hosts now select a configured scene's cells from the actual player controller before fixed-step movement, collision and navigation synchronization. Prefab definitions come through the asset workers. A pending neighboring arrival allows ordinary native movement to continue. The fixed step waits when the current cell needs its definitions. A failed arrival preserves the resident scene. New cell contents receive the same stable asset IDs as startup scenes before publication. Streamed geometry uses persistent IDs to order overlapping draws consistently after a cold restore.

Normal save slots use session version 4 for streamed worlds and continue writing version 3 for ordinary worlds. The live scene records resident entities once. A separate section stores grid policy, resident anchors and dormant documents. Restore validates coordinates, anchor ownership, identity collisions and allocator consistency on the candidate. Ordinary scene-file exports still describe the resident scene. The game-builder guide documents the two APIs.

The walking acceptance uses held movement and one continuous offscreen host per side of a cold save-slot restart. The player left X=-4 m, stopped at X=11.432 m against a wall in the eastern cell, saved with the west unloaded, and returned west after loading. The reopened door and nine supplies were preserved. The complete slot payload and eastern view matched after restore. An earlier run found a model acquiring a stable asset ID only on reload. A second discrepancy at an overlapping surface led to stable submission order. Both are covered by the exact comparisons.

On the development PC, three release runs each measured 620 moving-camera frames at 1280×720, including readiness waits, a fixed tick, drawing and GPU completion. The median of the per-run p95 values was 0.64 ms and the median p99 was 1.20 ms. Across nine measured arrival/eviction frames the largest was 2.05 ms. The slowest frame overall was 6.37 ms. This small Depot Row fixture has 12 buildings and 12 prefab props across the two cells and no NPC crowd. These are moving-frame timings and exclude startup, slot IO during the cold restart and the initial warmup.

Formatting and strict lint passed. The complete local Windows debug and release suites each passed 911 tests. The original explicit cell-crossing check and the save migration check passed in both profiles. The new walking acceptance passed in debug and all three release repetitions. Local evidence including reports, capture paths and slot comparisons is in `artifacts/phase-7/player-crossing-1795062412536`.

Cell scene documents still enter memory at configuration. Next implement bounded background reads of individual authored cell documents, retaining changed dormant cells through the save system, then measure the crowded neighborhood and long traversal against the phase targets.

## Additive world cells and the Depot Row crossing

The public scene API can load and unload an anchored district subtree while retaining neighboring runtime handles. Cells share persistent identities with the resident world. The catalog reserves ordinary IDs for distant cells before gameplay allocates new ones. The caller supplies X/Z position, grid spacing, a load radius and a larger retention radius. Each advance applies at most one arrival or departure. Prefab resolution and hierarchy errors leave the resident scene intact. The world snapshot contains the resident base and the current documents for both active and dormant cells.

The debug and release acceptance runs split Depot Row's 12 prefab buildings and 12 prefab props between two cells. The test changed a door, took supplies and placed a modeled object under the door. It checked boundary hysteresis, unloaded the western cell, saved the world to disk, rejected a missing-prefab arrival without losing the neighbor and loaded the cells in reverse order in a fresh scene. The stable links, prefab edits, three remaining supplies, placed object's parent and complete identity-normalized scene matched on restore. Unloading changed 11,315 of 393,216 pixels. Direct reverse-order restoration differed at two pixels. Both colors had already been observed on the source scene under a different submission order. Identically ordered GPU captures matched byte for byte.

Formatting and strict lint passed. The local Windows workspace test suites passed 910 tests per profile. Both dedicated offscreen crossing checks also passed. The restricted filesystem denied hard-link creation in the first workspace test attempt. The complete debug and release suites were then run with native Windows filesystem access. Reports, file comparisons and logs are in `artifacts/phase-7/world-cells-1795061521035/final` in the gait worktree.

The streamer currently accepts cell documents and prepared assets in memory and stages publication synchronously. The example passes positions directly and uses independent offscreen captures. Native fixed-tick integration, background reads with a commit budget, normal save-slot support and validation of collision/navigation during continuous travel are open. The crowded two-district traversal, transition timing, 15-minute soak and minimum-PC measurement remain open.

## Resident street frame time with 50 moving workers

The runtime reuses verified asset bindings while the scene's asset-related components stay unchanged. It still checks each distinct live asset handle for readiness. An incomplete reconciliation, scene change or reload forces fresh checks. The simulation now copies presentation transforms into reusable buffers and interpolates only moving objects. Stationary objects retain their exact world matrices, including inherited shear.

Six alternating release runs compared the previous build with this change. Each timed 120 fixed-camera, offscreen frames at 720p on the development PC with 20,000 resident props and 50 moving, animated workers. All runs finished with 650 skinned components and 424,348 triangles. The median of each build's three p95 frame times fell from **59.98 ms to 18.46 ms**. Fixed-update p95 fell from 30.37 to 2.42 ms. Rendering including GPU wait fell from 33.62 to 16.61 ms. Separate runs with 5,000 props measured 8.53 ms at 720p and 8.64 ms at 1080p. With 20,000 props at 1080p, p95 was 20.41 ms and p99 was 22.10 ms. The dense case still exceeds the 16.7 ms target at both resolutions.

Formatting and lint passed. Debug and release each passed 907 workspace tests and 14 explicitly selected integration checks covering watched worlds, mesh reload and lifetime, characters and migration. All 356 reference images matched byte for byte. Remaining work includes measuring render extraction at high density, streamed district crossings and persistence, a 15-minute soak and verification on minimum-spec hardware.

Local evidence in the gait worktree is under `artifacts/phase-7/resident-update-1795059762211`. See `transform-final/paired.json`, `scale.json`, `verified/results.json` and `capture-regression.json`.

## Navigation startup and the resident street at higher density

Building the walking graph now validates up to 1,024 independent directed links in a batch. Up to three helper threads are shared across builds. The owner handles work itself when the CPU or work budget has little spare capacity. Every accepted link still passes the native character controller. Cardinal links finish before diagonal checks use them. Completed answers enter the graph in their original order. Cancellation, work exhaustion and the edge limit still prevent publication of partial graphs.

On the development PC, three alternating release runs per executable measured median cold navigation warmup of **13.82 seconds before and 3.78 seconds after** (73% shorter). All six runs rendered 650 skinned primitives and verified movement and animation for all 50 workers across 120 frames at 720p. The baseline was the previous resident street milestone. An earlier experiment reusing exact controller input prefixes produced a smaller improvement and was discarded.

On three layouts with a floor, blocking wall, step and stacked floor, the old and new graph exports matched across all 154,904 bytes. The exports contain node positions and normals, ordered directed edges, exact floating-point costs and a queried route per layout. New regression tests compare batched native queries with individual walks and cover mixed reachability, cancellation, work budgets, result ordering and batch bounds. Both debug and release passed 904 workspace tests, and the integrated street passed its door, navigation, save and fresh-process restore checks in both builds. Formatting and lint passed.

With 50 workers at 720p, further resident street runs measured complete-frame p95 of 8.23 ms for 1,000 props, 15.59 ms for 5,000 and 48.77 ms for 20,000. In the largest case, the fixed-update p95 was 23.89 ms and the render-and-GPU-wait p95 was 25.26 ms. Each run covered 120 frames. The next performance investigation is the cost of updating and extracting a mostly static scene at high prop counts. Streamed district crossings, longer runs and minimum-spec hardware still require verification.

Evidence in the gait worktree is under `artifacts/phase-7/nav-startup-1795058752769`. See `final-pairs/paired.json`, `graph-comparison/verified.json`, `density.json`, `suite/results.json` and the release and debug reports under `street/`.

## Resident neighborhood crowd benchmark

The new `engine-neighborhood-check` command runs the street game's animated workers through real navigation, collision and animation on a preloaded road with ten modular buildings. A fixed camera renders through the production scene pipeline without a desktop window. The measured interval includes one fixed gameplay tick, draw submission and a wait for GPU completion. Image readback, state observations and cold startup are outside the frame timing.

From the worktree root, run `cargo run --release --offline --locked -p engine-street --features playtest-headless --bin engine-neighborhood-check -- assets <new-output-directory> 50 100 120 1280 720`. The last five arguments select workers, decorative props, measured frames, width and height. The output includes frame percentiles, each worker's forward distance and a screenshot.

| Workers | Resolution | Complete frame p95 |
| ---: | --- | ---: |
| 0 | 1280 × 720 | 3.42 ms |
| 10 | 1280 × 720 | 4.96 ms |
| 50 | 1280 × 720 | 7.71 ms |
| 100 | 1280 × 720 | 13.22 ms |
| 50 | 1920 × 1080 | 8.35 ms |

Each release run measured 120 frames with 100 props on this PC. All workers advanced physically and changed animation phase. All 13 skinned primitives per worker reached the color draw list throughout each run. Comparing the 50-worker image at 720p against the empty road found 17,086 pixels differing by at least 12 channel levels. On that run every worker moved between 3.67 and 3.97 metres. Reports and source images are under `artifacts/neighborhood-1795057934845` in the gait worktree.

Local checks passed in debug and release. The workspace suites passed 902 and 902 tests, and the dedicated renderer suites passed 32 and 32. All 356 reference images matched the previous milestone byte for byte. Formatting and lint passed.

Cold navigation warmup took 12.92–14.24 seconds across the runs. Upcoming performance work includes investigating that startup cost, measuring a moving player across streamed cells, and testing long sessions and the minimum-spec PC. These short, fixed-camera measurements cover a resident neighborhood on the development PC.

## Frame-phase profiling and shadow submission cost

The 20,000-prop case at 720p exposed CPU shadow work. In the isolated before/after profile the combined shadow preparation, upload and command encoding averaged 11.07 ms before and 6.90 ms after. Color submissions retain deterministic opaque tie breaking and back-to-front transparency. Shadow-only submissions now group compatible casters in a single sort because their minimum depth is independent of order.

Six alternating pairs with profiling disabled measured 19.40 ms before and 13.26 ms after (median of per-run p95s). Four further alternating pairs compared the original uninstrumented executable with the final executable: 18.93 ms before and 14.71 ms after. Both retained all 20,000 props. Draw/triangle counts and captured pixels matched. Measurements used the same RTX 4080 SUPER at 1280 × 720, three sun cascades, shadowed flashlight, eight fixed lights, sky and four-sample AA. The fixture has no simulated agents.

All 61 moving-camera frames and the remaining dusk reference images matched the previously accepted captures in all four source/pack and debug/release combinations. The GPU test also cycled sample layouts, reused its asynchronous readback buffer and exercised a device without the timestamp feature. Native window presentation and minimum-spec results remain open.

Evidence in the phase-6b-gait worktree: `artifacts/phase-7/pass-profile-1795056820895/paired-sort/results.json`, `final-accept/profile-matrix.json` and `final-accept/verified.json` under the same milestone.

Formatting, lint, 902 debug and 902 release workspace tests, plus 32 debug and 32 release dedicated renderer tests passed. Next, exercise real navigation, motors and animated agents on the neighborhood route. Native gameplay-phase tracing, streamed cell crossings, soak and minimum-spec validation remain in scope.

## District performance baseline and frame-time distribution

The native F3 inspector now displays p50, p95, p99, maximum and five mutually exclusive budget bins from each completed interval. The offscreen stress renderer reports the same distribution after synchronizing with GPU completion. It records setup, diagnostics and warmup separately. Exact threshold, repeated-clock, rollover and offscreen inspector paint checks passed. Both an empty scene and a populated scene displayed the expected percentile and hitch counts. The release stress render reproduced the previous 5,000-prop capture byte for byte.

The new `tools/benchmark.py` ran eight renderer-only cells with a fixed camera route, 100 to 20,000 props, two resolutions, 30 warmup and 120 measured frames per cell. The 720p runs measured 5.43 ms p95 at 5,000 props and 18.67 ms p95 at 20,000 props on the development RTX 4080 SUPER. At 20,000 props the existing 16 MiB draw staging budget rejected the five-view workload. An explicit 32 MiB setting admitted every prop while preserving rejection when the default limit or maximum legal command-line budget was exceeded. All eight comparable rows used 32 MiB. The ordered percentile definition preserves historical stress p95.

Formatting, lint and the complete workspace passed in debug (902 tests) and release (902). The matrix driver preserved an existing report on a second invocation. Result file: `artifacts/phase-7/frame-distribution-1795056198704/final/renderer-baseline.json` in the phase-6b-gait worktree. See `docs/plans/PHASE-7-scale.md` for all eight rows and the exit requirements. Next, attribute the high-prop cost to CPU frame phases and GPU passes and measure real agent navigation and streamed district crossings. Native interactive frame rates and minimum hardware remain unverified.

## Moving-camera sun-shadow verification

At the same world positions in the dusk street, the original discrete shadow filter measured a 99th-percentile frame-to-frame change of 10 red-channel levels. The revised continuously weighted three-texel-wide PCF footprint measured 3, with a maximum of 6. Each tap uses the depth at its own receiver-plane position. A 61-frame, 2.4 m lateral inspection-camera walk covered 36,271 shaded adjacent-frame comparisons. The fully lit control changed by at most 1 at p99. All 365,878 samples on unobstructed pavement face interiors matched their control; one of 22,082 tile-seam samples exceeded one level and differed by five. This checks the specific moving near view offscreen. Native play, listener review and minimum-spec hardware remain separate.

All 89 diagnostic PNGs, including all 61 motion frames, matched between loose and packed assets in each build. Across the debug and release motion sequences 54 pixel locations counted across frames differed by one channel level. The underlying motion statistics matched. Formatting, lint, the full workspace (900 debug and 900 release tests) and the dedicated GPU renderer suite (31 debug and 31 release tests) passed. Six alternating pairs on the RTX 4080 SUPER at 1280×720 with 5,000 props, three sun cascades, eight fixed lights, a shadowed flashlight and MSAA4 measured 5.31 ms before and 5.25 ms after (median of per-run p95s). Both peaked at 162 draws. Original binary output matched the prior accepted stress capture byte for byte.

Local evidence under `artifacts/phase-6a/shadow-walk-1795055360875` in the phase-6b-gait worktree includes `final/Dusk-street-shadow-walk.mp4`, the lossless source frames, `final/walk-evidence.json`, `gpu-continuous/results.json` and `cost/timing.json`. Continue with the Phase 6 exit evidence and outstanding hardware checks. The full upgrade remains active.

## Dusk street edge smoothing

The shared renderer and game settings now expose Off, FXAA and four-sample HDR MSAA. The dusk street requests MSAA and falls back to FXAA when four-sample HDR or depth support is missing. Existing projects default to Off. The release and debug GPU tests switched modes with live assets, checked the fallback and thin-target resize, and verified debug lines and skinned draws.

Against 64 reference coverage samples per pixel, diagonal error fell 62.9% with MSAA and 58.6% with FXAA. On the interior of the chain-link panel, multisampling reduced texture-cutoff coverage error by 56.1%, with 751 partially covered pixels. Loose and packed images matched in all 25 views per build. Disabling AA reproduced the previously accepted fence frame byte for byte.

The offline workspace passed 900 debug and 900 release tests. The dedicated renderer run passed 31 debug and 31 release tests. Formatting and lint passed. On the RTX 4080 SUPER at 1280 × 720 with 5,000 props, eight fixed lights, a shadowed flashlight and three sun cascades, median p95 frame times across three rotated runs were 5.28 ms Off, 5.80 ms FXAA and 5.29 ms MSAA. All modes peaked at 162 draws. The estimated HDR color plus depth attachments occupied 10.5 MiB single-sampled and 49.2 MiB with MSAA. This measurement covers the development GPU only.

Evidence in the `phase-6b-gait` worktree: `artifacts/phase-6a/antialiasing-1795054556128/final`, `final-gpu` and `final-bench` under the same milestone. The native window, a camera-in-motion shadow review and the 8 GB minimum-spec PC remain open.

## Dusk sky, sun disc and fog horizon

The optional gradient sky draws a fullscreen triangle into the HDR color target before geometry. Games drive the sun direction, color and intensity. The camera can translate without moving the sky. In a GPU probe the distant fogged wall matched the horizon at [0, 165, 0]; nearby geometry remained visible. The directional sun occupied 13 pixels in a 513×257 test, moved out of view when rotated, and disappeared below the horizon. All 19 loose and packed dusk frames matched within each build. Sun and flashlight doorway checks still found 19,760 and 534 changed receiver pixels.

Release and debug each passed 900 ordinary workspace tests plus 29 additional graphics tests. With 5,000 props, three sun cascades, the shadowed mounted lamp and eight fixed lights, median p95 across three runs on the RTX 4080 SUPER was 5.04 ms for the flat background and 5.25 ms for the sky at 1280×720. Peak total draws moved from 161 to 162. These are offscreen measurements on this machine. Evidence in UBE-gait is under `artifacts/phase-6a/dusk-sky-1795053838515` in `workspace/results.json`, `sky-device/results.json`, `verified/source-pack-pixels.json`, the individual `verified/*authored_dusk.log` files and `timing/results.json`. The early format check overlapped a test edit; the subsequent clean workspace run passed formatting and lint. The next rendering milestone is 4× MSAA where supported, with FXAA fallback, resize checks and comparative timing. Native presentation and minimum-spec acceptance remain open.

## Camera-mounted flashlight shadow

The dusk street now enables a separate 1024-square flashlight shadow map. Opening both building doors restored the beam on 534 visible receiver pixels. A controlled red beam behind an opaque panel changed from 222 to 165 while the green sun and blue fixed spotlight stayed at 219 and 235. The masked fence produced 1,056 lit holes and 591 shaded wire samples in the measured region. The open wall agreed with shadows disabled to within one display value everywhere. The walking and fallen character cast shadows on 29,078 and 9,243 pixels, with zero CPU-reference silhouette mismatches. Source and packed assets agreed on all 18 frames per build. Fourteen lamp-off and sun-only captures still matched the preceding milestone exactly across both profiles.

The release and debug suites each passed 900 ordinary workspace tests and 28 additional graphics tests. Evidence in UBE-gait is under `artifacts/phase-6a/flashlight-shadow-1795053246105` in `final/results.json`, `final/source-pack-pixels.json`, `final-gpu/results.json` and `bench/results.json`. On the RTX 4080 SUPER with 5,000 props at 1280×720, eight fixed lights, the same mounted spotlight and three 192-metre sun cascades, median p95 was 4.03 ms without flashlight shadows and 4.90 ms with them. The flashlight accounted for 40 peak draw calls and 5,387,072 GPU bytes. At the sampled frame 7,887 pixels changed. These timings are specific to the elevated district stress camera. Minimum-spec and native presentation remain open. The next lighting milestone is a game-directed gradient sky and sun disc with a shared fog horizon.

## Cascaded sun shadows and street-door regression

The dusk street uses three overlapping shadow maps out to 96 metres. At the two interior boundaries in a moving-camera test, the shadowed wall stayed at display value 59 and the sunlit control stayed at 204. Opening the dusk building doors changed shadows on 19,760 pixels whose unshadowed color was unchanged. Fourteen screenshot pairs per build matched pixel for pixel between loose assets and a source-free pack. In a second overlap test, the walking character matched its CPU-deformed silhouette exactly. Three of 57,600 pixels in the death pose differed by more than one display value, within the six-pixel tolerance.

Both workspace builds passed 899 tests apiece and 26 additional graphics tests apiece. Formatting and full workspace lint passed. Three isolated runs per setting with 5,000 props, eight lights and a 192-metre shadow range on an RTX 4080 SUPER yielded median p95 frame times of 1.44 ms disabled, 2.76 ms with one map and 4.14 ms with three. Three maps and their caster data peaked at 51,612,608 GPU bytes. Only the middle and far maps admitted casters on this elevated stress route. These numbers cover offscreen rendering on this machine. Minimum-spec timing and native acceptance remain open. Evidence in UBE-gait is under `artifacts/phase-6a/cascaded-sun-1795052578825` in `full/results.json`, `full/source-pack-pixels.json`, `verified-gpu/results.json` and `bench-isolated/results.json`. The next lighting task is the camera-mounted flashlight shadow.

The separate frozen hinge build at 5090439 completed both builds and all 24 street scenarios. Six fresh-process restores reproduced their saved pixels. The 600-tick traces and five replay images per route matched in both builds with primitive, cooked-loose and packed assets. Each companion arrived within the 1.1-metre follow radius. Physical audio and native presentation were disabled in these checks. Evidence in UBE-animation is under `artifacts/phase-6b/street-hinge-clearance-1795048429590`, including `results.json` and `verified-six-routes.json`.

## Fitted sun shadows

The native and offscreen paths now share an optional 2048² directional shadow map. The dusk example enables the 32-metre near range. Camera-visible receivers and upstream casters have separate draw lists within one staging and instance budget. Masked fences, posed characters and moving doors cast filtered shadows. Glass transmits sunlight. Receiver-plane depth correction removed floor striping under low sunlight.

Both builds passed 898 workspace tests, 25 additional device tests, the dusk walkthrough, flashlight replay and door shadow checks. Moving the actual building doors changed 21,500 receiver pixels where the unshadowed color stayed equal. The walk and death silhouettes matched CPU-deformed geometry. Loose and packed versions of eight street views matched exactly within each build. The open-door view differed at 86 pixels between profiles; all 86 also differed with shadows disabled. The old smooth sphere chart still matches the pre-shadow reference across both profiles.

Evidence is in `artifacts/phase-6a/near-sun-1795051551886` in UBE-gait. Use `final/results.json`, `final-gpu/results.json`, `final/source-pack-compare.json`, `compat/results.json` and `isolated-bench/results.json`. Three 5,000-prop repeats on the RTX 4080 SUPER measured median p95 of 1.40 ms disabled, 1.91 ms at 32 m, and 2.73 ms at 192 m. The elevated benchmark saw zero changed pixels in its initial 32 m capture and 1,745 at 192 m. Native visual acceptance and minimum-spec timings remain open. Next implement and verify three stable sun cascades, then one flashlight shadow. The frozen hinge scenario at 5090439 passed 22/24 scenario checks plus both builds; debug cooked-loose replay was running.

## Optional diffuse bands and dusk fence

Games can choose two to eight diffuse lighting levels in RenderSettings. Original smooth captures remain pixel-identical. The four-band metal row also matched the smooth reference; 39,318 pixels changed on the painted row. Opaque, masked and blended pixel probes cover eight light angles, plus cutoff and glass compositing. The dusk street adds a two-sided original chain-link asset with box collision. Four offscreen fence captures matched across source/pack and debug/release. Save/load and recorded/replayed flashlight checks passed.

Format and strict workspace Clippy passed. Both suites passed 894 tests each, and both profiles passed 22 additional offscreen renderer checks. On the RTX 4080 SUPER, four alternating measurements per setting on 5,000 props and eight lights at 1280×720 produced median p95 frame times of 1.41 ms smooth and 1.38 ms with four bands. Both took 41 draws. The overlapping samples do not establish a speed advantage. The target Ryzen 5 / 8 GB GPU has not been measured.

Evidence: `artifacts/phase-6a/diffuse-ramp-1795050747047` in UBE-gait. `chart/results.json`, `fence/results.json`, `gpu/results.json` and `bench/results.json` retain exact results. The next renderer feature is the fitted near sun shadow, starting with off-camera casters and alpha-tested fence holes. The separate hinged-door run at 5090439 has passed 18 of 24 scenario checks plus both builds; debug packed replay was active at this checkpoint. No native windows were needed.

## Texture-driven materials and player fallback

Five texture slots cover base color, emissive, metallic-roughness, normal and ambient occlusion. Loose glTF and packed versions of the ten-sphere reference matched pixel for pixel across debug and release with the source removed for packed runs. Each profile passed 21 offscreen renderer checks. Independent player-only checks exercised animated normal mapping and mirrored/degenerate UV fallback in each profile. Cook-enabled imports preserve skin weights when generating tangent seams. Cook-free players derive a frame for missing tangents, including legacy assets and runtime overrides; cook assets for smooth seam handling.

Evidence is in the UBE-gait worktree under `artifacts/phase-6a/material-maps-1795049723222`. Read `verified/results.json` for the GPU matrix, `cooked-player/results.json` for image comparisons, `final/results.json` for the general suite and `street/results.json` for 36 street captures and 12 exact restores. Both workspace suites passed 893 tests each. The separate frozen street hinge run continues independently. Remaining lighting work includes stylized bands, shadows, sky, anti-aliasing, native presentation and minimum-spec measurements.

## Metallic and roughness factors

The renderer reads each glTF material's metallic and roughness factors for sun, point and spot lights, with Lambert diffuse, GGX highlights and a low-frequency hemisphere environment. The reference study shows ten spheres with identical base color. Eight independent GPU comparisons check highlight intensity and color at two light angles and two camera angles, including intermediate metalness. The production renderer drew 39,680 triangles in ten draws. Debug and release captures matched byte for byte across loose glTF and a source-free cooked pack. The dusk doorway and flashlight recording still pass. Texture-driven metallic/roughness, occlusion, tangent-space normals, stylized bands and shadows remain outstanding. The roughness floor of 0.045 limits extreme subpixel highlights.

Both workspace suites passed 893 tests each. The renderer passed 17 additional device tests per profile. The last camera-angle probe passed separately in both profiles. The live character action check captured all 36 frames, including 12 exact restores. A 1,200-prop transparency check compared batched and reference draws with 106 blended instances. The first resource accounting test expected the old 48-byte material uniform. Its corrected expected size now follows the public constant, checked independently against the GPU structure layout. No game window or physical audio output was opened.

Evidence is in `artifacts/phase-6a/material-study-1795048967839` in the gait worktree. The RTX 4080 SUPER measured median synchronized p95 times of 1.84, 1.90 and 1.58 ms with 0, 8 and 64 lights in the sparse 5,000-prop scene. Concurrent builds and overlapping timing ranges limit comparisons. Native presentation and minimum-spec performance need separate verification.

## Door clearance and narrow spotlight verification

All 12 release street scenarios now pass on the corrected check across source primitives, cooked loose geometry and the pack. Each restored a real save and replayed 600 ticks with five exact reference images. Reopened hinge angles were 1.451–1.457 radians and the route blocker cleared in all three cases. The matching debug queue is running separately. Its previous twelve passes predate this change.

The release primitive street save previously stalled at a hinge angle of 0.464 radians with the open motor engaged. Both actors remained next to the moving leaf and navigation kept the door blocked. The street check now verifies the open command, walks the player out through ordinary input and waits for the measured hinge and navigation state. Release primitive and packed create, restore, replay and interaction passed. Primitive reopening reached 1.452 radians. The isolated animation worktree retains the failed snapshot and the rerun in `artifacts/phase-6b/street-hinge-clearance-1795048429590`; the test correction is local commit `5090439`.

The lighting regression reproduced a valid narrow spotlight going entirely black on axis (green channel 0 instead of 185). The renderer now compares squared distances between unit directions, which preserves small angular differences. The GPU tests verify an illuminated center, a dimmer edge and darkness outside the cone in debug and release. Real packaged flashlight captures differed from the previous milestone by at most one level in a channel, on at most 12 pixels per 640×360 frame. The updated loose, packed, save and replay captures passed in both builds. Evidence is in `artifacts/phase-6a/spot-cone-1795048615204/verified` in the gait worktree.

## Authored scene lighting and flashlight walkthrough

The offline workspace suite passed 893 tests per build. Both debug and release passed 16 additional graphics-device checks with real exported material and model fixtures. These checks include visible debug lines after tone mapping and exact occlusion behind geometry. In the separate animated street acceptance run, all twelve debug scenarios and five release scenarios passed. The release primitive save scenario timed out waiting for the door to reopen. Its restore and replay checks and the release packed scenarios remain pending. The run log is `artifacts/phase-6b/street-animated-assets-fcda085622f94253ba3a275d3fbf1fdd/release-primitive-create.log` in the animation worktree.

The look-development example uses a saved scene with five lights, two open buildings and collision geometry. The camera-mounted flashlight toggles with E. The point lamps, sun, hemisphere ambient and fog are reusable scene components. Games can change them through the public gameplay context. The renderer admits up to 64 local lights per view and uses persistent IDs to keep selection stable after scene reloads.

Offscreen game input moved the player 6.22 m from the pavement through the doorway. The flashlight changed 112,480 of the interior's 230,400 pixels. Cold scene reload reproduced both flashlight states. Loose and source-free packed views matched exactly within each profile. Recorded and replayed on/off images matched. Comparing debug with release, the exterior view differed at 58 pixels (largest channel difference 17); all interior, traversal and replay images matched exactly. All 36 earlier HDR street poses reproduced their previous pixels.

The 5,000-prop 720p stress measurements used three runs per setting on the development RTX 4080 SUPER. Median p95 was 1.35 ms with 0 lights, 1.51 ms with 8 and 1.97 ms with 64. Each run submitted 40 geometry draws and one display pass. Build and street validation ran concurrently on the PC. The timings apply to this sparse prop scene. Evidence is in `artifacts/phase-6a/scene-lighting-1795047657428` in the gait worktree. The first test setup requested an optional cooking feature from a build without that feature. The verified run loads the loose source directly and cooks a separate independent pack. Native presentation and the minimum PC are pending. Next are GGX shading, the stylized ramp and the material reference spheres, followed by shadows.

## HDR scene color and exposure

The gait worktree implements the first lighting milestone. Games can set manual exposure in stops. Native presentation, game captures, replay and the stress renderer share the HDR resolve. The native HUD draws afterward. At neutral exposure the GPU measured 141, 232 and 245 on an eight-bit sRGB output for linear card channels of 0.18, 1 and 2. Independent diffuse and emissive texture swatches both measured 154 from an sRGB input of 128. Debug and release passed the swatches, direct capture and replay. Each full workspace suite passed 891 ordinary tests.

The new renderer produced 36 street frames across both builds and asset formats. All 12 restored frames matched their original frames exactly. Across the 18 debug/release pairs, one channel of one pixel in the loose walk differed by one level. The other 17 pairs matched. Evidence, the before/after street portraits and the local benchmark receipts are in `artifacts/phase-6a/hdr-1795046763694`.

On the RTX 4080 SUPER, the 5,000-prop stress scene at 640×360 took 40 geometry draws plus one fullscreen draw. Across four alternating release runs per renderer, median mean frame time went from 0.966 to 0.998 ms, and median p95 went from 1.308 to 1.303 ms. This synchronized CPU/GPU test ran while the other street suite was active. Early comparison binaries shared stale Cargo output. The final paired run verified both executable hashes, version-specific report fields and distinctive output pixels. The minimum-spec PC and native window remain untested for this change. Next are authored sun, hemisphere ambient, fog and local lights, followed by the dark-interior flashlight check.

## Third-person obstruction fade

Both final workspace suites passed 890 tests apiece. Formatting and strict workspace lint passed. An earlier debug documentation-test invocation could not link the engine runtime while its dependencies were rebuilding. Sequential final suites passed with a consistent build in each profile.

The selected player's opted-in full-body mesh and joint-attached props now share the third-person camera's obstruction fade. The direct GPU check examined all 153,600 pixels, including 37,082 subject pixels. The near-wall view retained 5,696 of 13,047 held-prop pixels, and the independent NPC remained visible. Both builds reproduced the recorded partial fade exactly in a fresh replay. All 36 loose and packed street action frames matched their earlier captures. The camera controller test also covers gradual recovery, a second obstruction, camera switching and a reconstructed save.

Evidence is under `artifacts/phase-6b/camera-subject-1795045899249` in the gait worktree. The separate frozen street run passed debug primitive replay and debug packed interaction. Its remaining scenarios, native desktop validation and minimum-spec measurements remain open.

## Character-count measurement and shared skins

The gait worktree now measures 1, 8, 32 and 64 independently animated workers and shares a joint upload across meshes with identical ordered joints and inverse binds. The release pack's 64-worker synchronized frame p95 measured 4.55 ms before and 2.76 ms after, with 75% fewer uploaded joint bytes. The comparison used 720p on the Ryzen 9 7900X and RTX 4080 SUPER while the street suite was active. It measures the character draw path. The target minimum PC and full district remain unverified.

All 12 before/after crowd captures matched byte for byte, as did the 36 source and packed street action captures. Measurements, hashes, raw captures, hardware and local check logs live under `artifacts/phase-6b/character-crowd-1795044928729` in the gait worktree. The broader frozen street run passed all four debug cooked-loose steps including fresh restore and replay, and entered debug primitive scenarios. Native visual acceptance remains outstanding. The next character integration is applying the third-person camera's obstruction fade to the selected avatar and its attached visual props.

The renderer change is local commit `3087358`. Both final workspace suites passed 890 ordinary tests, and formatting, strict lint and all three GPU skinning checks passed in both profiles where applicable. One release run exposed a scheduling race in the offline audio waveform test. A stream can become ready after buffering 1,024 frames, while the test consumes the whole 5,292-frame footstep in one call. The comparison now waits for the entire sample and retains its original waveform tolerance. It passed 25 repetitions per profile. The 36 raw crowd captures are compressed in `crowd-rgba.zip` with verified SHA-256 hashes for every restored entry, saving 124 MiB locally.

## Street action playback

The gait worktree now binds J to the player's one-shot Attack and K to the NPC's Death/recovery preview. A downed NPC clears its navigation goal, ignores follow and waypoint commands, and holds the terminal pose. Recovery restores motor-driven locomotion. Both motions survive a save taken in the middle of the clips.

The offscreen DirectX regression passed for source GLBs and a source-free pack in both debug and release. For each combination it captured walk, sprint, attack, the fall and the down pose. Each fresh host reproduced the saved attack, saved fall and later down frame pixel for pixel. The fixture uses the unobstructed southern pavement to measure running and a camera along the NPC passage to see past the stairs. Its frame and log directory is `artifacts/phase-6b/street-actions-1795044459706-south-portraits-final/verified` in the gait worktree. In the source debug capture, attack changed 20,640 pixels from idle and the down pose changed 11,349 from the falling pose. Source and packed geometry differ slightly along edges.

Formatting, strict workspace lint and both full workspace suites passed with 889 ordinary tests per profile, in addition to the four offscreen action checks. Character-count measurements and native presentation remain open. The combined street run stays on its frozen animation revision while this branch advances.

## Optional root motion

The gait worktree now accepts a motion node on an Animator. Horizontal travel from base clips, speed blends and crossfades feeds the owning capsule motor each fixed tick. Jump and stance requests survive. Loops account for the full authored stride, collision consumes blocked travel and save/load retains the selector and playhead. Existing in-place street characters keep their motor-driven gait.

A windowless DirectX check passed in debug and release with the same results. A worker using a two-metre stride traveled 0.9333 m in the first half-second, stopped at x = 2.0819 m, and reproduced the exact blocked frame after loading a mid-stride save into a fresh engine. The first tick after wall removal advanced 0.0333 m. With the actor selected as the player, a jump raised its capsule center to 1.9124 m. Ten animation tests passed, including speed blends and loop extraction. Formatting and strict workspace lint passed. Evidence lives in the gait worktree under `artifacts/phase-6b/root-motion-1795043996756`. Both full workspace suites passed with 889 tests per profile. The implementation is local commit `cb54c3e`.

The separate frozen street run now has a passing debug cooked-loose follow receipt. The NPC traveled 1.1495 m and stopped 1.0941 m from the player. The remaining street scenarios and native-window acceptance are still open. Next animation work is the street's action clips and character-count performance measurements.

## Saved visual attachments

Final local verification passed formatting, strict workspace lint, 888 ordinary tests per profile and all three opt-in DirectX character checks per profile. The new street run passed its first cooked-loose interaction check. The follow-distance rerun is in progress.

The attachment implementation is local commit `1fa7d45`. The combined street revision `b890599` is running in the animation worktree under `artifacts/phase-6b/street-animated-assets-fcda085622f94253ba3a275d3fbf1fdd`. It starts with debug cooked-loose and retains all 24 street scenarios. The gameplay worktree remains at its previous revision while this verification runs.

An `AttachToJoint` component on a prop now retains the owner's persistent entity reference, joint selector and local grip. A render pass samples the joint from the pose sent to the character renderer and uses the same camera-specific owner transform. The prop keeps its independent simulation transform. The builder guide shows setup and removal.

The windowless check measured a moving hand and owner one third of the way through a fixed tick. It covered nested attachments, cycles, a hidden owner, a missing owner, a missing joint and a cold save/load with exact recovered pixels. Recording and replay with loose source models and a source-free cooked pack produced the same 322-pixel attachment footprint in debug and release. Within each format replay matched every pixel. Two of the 64,000 held-frame pixels differed by one color level between source and cooked versions. The initial strict comparison is preserved alongside the measured reruns in `UBE-gait/artifacts/phase-6b/scene-attachments-f4e1f834096641edaf82f95807382e13`.

The independent integrated street suite on `fa1d3f5` has passed the complete release set plus the debug primitive interaction, creation, restore and 600-tick replay. Debug cooked-loose interaction passed. Creation subsequently stopped at the follower travel check. The route shows the actor began 1.44 m away and reached 1.080 m, inside its allowed 1.1 m. It moved 0.36 m, below the required 0.5 m. The acceptance driver now establishes at least 1.85 m of initial horizontal separation and records before/after positions, travel and stopping distance. The original thresholds remain in force. A fresh full street run is required on the combined animation revision. Optional root motion remains off by default. Its next proof must use the existing actor motor and a real wall so that blocked animation travel cannot carry the mesh through geometry.

## Held props on animated characters

Local implementation commit `3aef2ef` passed 888 ordinary workspace tests in each profile, the two opt-in character GPU tests in each profile, the targeted static-pose check, formatting and strict workspace lint. The next animation deliverable is the plan's persisted `AttachToJoint` scene component. Direct fixed-step placement already works; declarative placement still needs to use the interpolated joint and owner transform in the native renderer, inspection frames and replay captures, including cold loads and a temporarily unavailable owner.

The public asset view now samples the active animated joint when resolving a node in world coordinates. Static models retain their authored pose overrides. A game can combine a joint with a grip transform and apply the result to a prop through the fixed-update context. The builder guide includes the two calls.

The windowless DirectX test drives a visible textured box on the worker’s right hand. It compares the prop transform with a separately loaded rig and compares complete frames after a fresh game host restores the save and advances another ten ticks. Debug and release passed. Hiding only the box changed 385 pixels at 320 × 200 in each profile. The three exported frames match between profiles. Evidence is in `UBE-gait/artifacts/phase-6b/attachments-c9091d5e23a14486a64a1192f6066c69`. The comparison covers fixed-step attachment placement. Between-tick visual alignment has not been measured.

The previous footstep revision `6331bca` completed 888 ordinary tests each in debug and release after preparing the existing tests’ phase output directories. The first clean-checkout run is preserved. The independent animated-street suite remains on `fa1d3f5` during its long debug scenarios.

## Animation-driven footsteps

The street's grounded walking actors now use two contacts on the shared gait clock. In a windowless test, saving during a walk and loading in a new game host reproduced the same player contact names, ticks, offsets and positions. Each contact produced one spatial sound request at the actor’s feet. Mixing the shipped footstep WAV produced nonzero samples. All nine animator tests and this street test passed in debug and release. Evidence is in `UBE-gait/artifacts/phase-6b/footstep-checks-d178606c4f394350ab8e015014f6657b`. Physical audio output was outside this check.

The independent street suite on `fa1d3f5` passed all twelve release scenarios across primitive, cooked-loose and packed forms, including cold restore and 600-tick replay. The debug run is still in progress. That suite predates the sound-marker change. Remaining animation work includes attachment transforms, optional collision-respecting root motion and game-owned action playback.

## Foot planting and recovery from the street wall

Animation branch commit `cd17354` matches the worker's stride to motor travel.
The original planted ankles slid up to 0.721 m walking and 0.448 m sprinting.
On level street passes at 2.0, 3.0, 4.05 and 5.1 m/s, the corrected peak
horizontal excursions were 0.0182, 0.0030, 0.0061 and 0.0016 m respectively.
These are sampled complete contact intervals for both ankles. The original
GLBs and source-free pack both passed in debug and release. Six animator
regressions and strict street lint passed. The generator reproduced the
checked-in GLB byte for byte. Logs: `UBE-gait/artifacts/phase-6b/gait`.

The first combined street run found a grounded follower stranded beside the
east face of the partition. Four waypoint arrivals had passed. At tick
64951 navigation still reported NoPath, 3.678 m from the follow goal. The
focused regression failed at this exact starting position. Start attachment
now allows a real controller step out of the extra planning margin onto a
fully clear node. It still rejects an occupied start and keeps full planning
clearance at destinations. All 25 navigation tests passed in debug and release. A fresh
host restored the original failed snapshot byte for byte, kept the same
goal, reached 1.0834 m (required 1.1 m), and stayed within range for 15
ticks. Evidence: `UBE-animation/artifacts/phase-6b/wall-recovery/40a0b16673f344bf80c1273b50bba7b0.log`.

A separate release run could not see the door prompt from the scripted
reopening viewpoint. The checker now walks to alternative sightlines and
records each real HUD prompt. The current combined full street attempt is
`UBE-animation/artifacts/phase-6b/street-animated-assets-37b328c16a554c6da8e05eaf6d7e947c`.
The corrected release primitive run passed interaction, all six NPC arrivals,
save creation and fresh-process restore. The broader suite, native presentation,
stairs/turning gait and subsequent animation milestones require their own evidence.

## Animated street integration

Gameplay commit `e47c3b7` completed the camera-targeting milestone. Animation
commit `b65368e` attaches a worker to the player and NPC, feeds each idle/walk/run
blend from actual horizontal motor movement and places the model at capsule
feet. Only a marked body mesh under the selected actor is hidden in first
person. The headless game host ran the actual street, moved and stopped the
player, switched cameras and rendered all three views. The third-person and
inspection frames show the worker; the first-person frame clears the player's
view. The same test passed after combining both branches and correcting the
street geometry override to retain the worker model. Reviewed captures are
in `UBE-animation/artifacts/phase-6b/integrated-street-avatar-views`.

The combined debug build passed formatting, ordinary street tests, strict
street lint, package preparation and raw-asset interaction. Broader tests
are running in `UBE-animation/artifacts/phase-6b/street-animated-assets-d5cd8c6e76b645ca8dc1bbfb244935dd`.
Review packaged interactions, cold restore and replay in both profiles before
promoting the combined build. Native-window animation and foot placement
during sustained locomotion are still open.

## Current verification and interaction work

Gameplay commit `ca7156a` records verified navigation clearance, door
rerouting and street save/replay compatibility. The subsequent interaction
integration compared 471 original input hashes before copying 12 reviewed
candidate files, including the game controls README. The integrated checkout
passed its own 13-command build and test matrix in
`artifacts/phase-5/street-interaction-final-742326791579493ebe33608605c3d23e`.
The full feature combination passed 868 tests per profile (82 opt-in tests
skipped). The independent review matched 550 inputs, 257 executable hashes,
all 13 command logs and all four retained street executables. The retained
debug and release checkers each passed a new packed-asset interaction run.
The explicit workspace check also passed. These checks used no desktop window.

The isolated interaction run completed all 29 commands. Independent review
matched 472 candidate build inputs against the integrated checkout. Across
release and debug with primitive, cooked-loose and packed assets, the 24 game
checks passed. In each combination, the saved and restored snapshots and
pixels were identical, six navigation arrivals met their target radii, and
600 replay ticks matched with five identical PNG captures. Both retained
executables matched their recorded hashes. The receipt is in
`artifacts/phase-5/interaction-dev/matrix-796f4c7c1f074987a1894b3897f06bd3/independent-review.json`.

Animation checkout `7450141` now binds a rig directly from a scene's model
and Animator components, shares one GPU template and advances independent
actors on the ordinary fixed clock. Both debug and release game hosts saved
mid-transition, shut down and reloaded into a fresh host. Authoritative
state and rendered pixels matched immediately and 12 ticks later. A broken
clip on one actor preserved its last working GPU instance while a sibling's
one-shot generated one completion. The game-host capture, native renderer
and replay capture use the same character preparation. The native window
path compiled. Runtime regression tests passed 233 with 22 opt-in cases
skipped, and the focused GPU test passed explicitly in both profiles.
Next, integrate the character into the actual street's player and NPC,
drive the blend from measured movement, and verify both camera modes.

Animation checkout `d45a16f` verifies worker-thread loading and bounded GPU
uploads for rigged characters. Both loose GLB and a source-free cooked pack
transferred 1,074,676 bytes (252,816 joint-weight bytes) over 263 commits with
a 4,092-byte allowance. Two independently posed instances matched the direct
upload pixel for pixel. A corrupt loose reload preserved both the old resident
and exact pixels. Clearing the server freed the shared template and remaining
actor palettes. All three character GPU checks passed on DirectX 12 in debug
and release. All ordinary asset and renderer tests and strict lint passed.
The street still needs scene binding, per-tick advancement and actor rendering.

For the street hardening milestone, four public executables were relinked
after the original test matrix. Both original build commands were verified
again with identical sources. The new receipt records both sets of hashes
and retains the reverified executables. The remaining 253 executable hashes
still match the original matrix. The separately retained gameplay check
binaries match the hashes from the actual street and migration runs.

The street hardening build passed all 24 release/debug execution commands.
Independent checks matched saved and restored state and raw pixels in all
six combinations of build and asset format. In each case six navigation
arrivals were inside the configured radii, the crate moved, and closing the
door forced a different route. Each 600-tick replay matched all five captured
frames exactly. All 18 overview, saved and restored views were inspected.
The explicit workspace check also passed. The camera-ray interaction
candidate is being verified in its separate checkout. These checks used
offscreen presentation.

Animation branch milestone `195af47` adds a persistent per-actor Animator and a
722,120-byte street worker with five authored clips on a CC0 Quaternius rig.
The engine rendered 40 offscreen DirectX 12 samples per cooked clip. The
preview is in the sibling checkout at `artifacts/phase-6b/reference/worker-preview.gif`.
Idle, walk, run and attack each produced 39 distinct images. Death produced
40. The per-vertex floor correction reduced the deepest sampled penetration
in the cooked model from 0.288 m to 0.00057 m. The debug and release suites
each passed all six animator integration tests. The session regression caught
a one-bit clock mismatch on reload. With float-roundtrip decoding enabled,
the restored actor matched its original clocks, hand pose and completion
events for all 60 subsequent ticks. The broader run passed 208 asset unit,
eight previous asset integration, five playback, 233 runtime and 161 scene
tests. Twenty-one opt-in runtime tests were skipped. A sixth playback test
for the actual worker passed separately in both profiles. Formatting and
strict lint passed. The next game-facing step is to bind the rig through
normal scene asset loading, tick it alongside the motor and replace the
street proxies. The offscreen preview exercises the rig renderer directly.

Local animation commit `2544acd` renders separately posed characters through
the production textured DirectX 12 pass. Actors share the uploaded mesh, weights
and textures. Each has its own joint palette. A rigid attachment follows its node.
The two-actor test matched independently deformed CPU geometry pixel for pixel
in three camera views. Changing one actor preserved the other half of the image.
Another test compared lighting under rotated, non-uniformly scaled joints and
allowed a one-level rounding difference per color channel. Both GPU tests passed
in debug and release. All 12 opt-in renderer checks passed after supplying the
registered static model and material fixtures, and the ordinary renderer suite
passed 25 tests. The all-feature engine facade check and strict lint passed.

The sibling checkout holds the actual Fox capture at
`artifacts/phase-6b/reference/fox-preview.gif`. A cooked Fox UBEM loaded through
the real asset path and produced 40 distinct frames for each of Survey, Walk and
Run. The GIF combines those offscreen captures. Source author and license
credits are on the Fox link in the animation plan. The next game integration
step is a fixed-step Animator with looping, one-shot completion and crossfades
to drive these renderer poses from the street character motor.

Street runner 23119 passed debug cooked-loose replay and started debug packed
create. Candidate runner 75284 passed debug packed interaction, create and
restore. Its remaining replay work continues unattended.

Animation branch commit `015605e` adds optimized UBEM v4 and loading through
the original asset path in a source-free pack. The focused packaging check
used two skins, a mesh shared between actors, a cubic translation, a rotation
and a step scale. After removing all source files, the shipped asset reproduced
the source poses in debug and release. The seam regression verified both
optimizer settings with coincident vertices attached to different joints.
Local checks passed 208 asset unit tests, eight integration tests, one doc
test, two asset CLI tests, the release integration suite and strict lint.
The three external references in the animation checkout retained all 16,308
weighted triangle corners. At 25 times per clip, peak vertex errors in authored
units were 0.00017787 for Rigged Simple, 0.00779225 for Fox and 0.00007827 for
Cesium Man. Evidence is in the sibling checkout at
`artifacts/phase-6b/reference/cooked-comparison.log`. The scene renderer still
needs per-instance GPU skinning and offscreen comparison against CPU reference
poses. These results verify asset packaging and CPU playback.

In candidate matrix `796f4c7c1f074987a1894b3897f06bd3`, the debug cooked-loose
replay and debug packed interaction have also passed. The street matrix remains
in progress. Both matrices run without desktop input.

Local animation branch head `aabdd6f` also captures the selected skin's inverse
bind buffers and the animation channels of selected nodes in the existing cook
snapshot. A regression changes only a separate motion file, checks that the
cache key changes, removes both the external bind and motion files, then proves
the old and new snapshots reconstruct their respective poses. An animation
belonging only to an unselected node can reference an absent file. The final
all-feature asset suite passed 207 unit, seven integration and one doc test;
the seven integration tests passed in release as well. The next cook change
must carry joint weights through tangent seam splits, vertex deduplication and
fetch reordering, including geometrically identical vertices with different
weights. Existing static `model_codec::encode_model` reorders geometry and
cannot simply have the original weights appended afterward.

The sibling animation branch now contains local commits `eb2c21a` (rig import
and independent CPU poses) and `ae7844b` (game-facing API and builder guide).
In the animation checkout, `engine::rig::load_animated_gltf` imports the selected
scene, shared mesh primitives, materials, skeletons, inverse bind matrices,
joint weights and animation clips. Unindexed triangles and missing normals
work, including correct per-corner skin weights on indexed flat-shaded faces.
All-feature asset tests passed 207 unit, six integration and one documentation
test. The six animation/rig integration tests passed in release. Strict
all-target asset lint and a public engine build check passed.

The local comparison in `UBE-animation/artifacts/phase-6b/reference/inspection.log`
applied the imported poses at eight times per clip. It checked 160 vertices
from Rigged Simple, 1,728 from Fox on each of its three clips and 3,273 from
Cesium Man. All five clips produced finite vertex movement. The files are
unmodified public Khronos samples, used as local inputs. The branch's phase
plan links to their upstream credits. These measurements cover CPU deformation.
Next on that branch is versioned cooked rig/clip support with the ordinary asset
pipeline; GPU vertex skinning, visible avatars and scene animation still follow.
Keep the public game guide changes when merging with newer Phase 5 guide text.

In the gameplay checkout, 23119 passed debug primitive replay and moved on to
debug cooked-loose create. Candidate run 75284 passed debug cooked-loose create
and restore and moved on to replay. Both runs are unattended.

The current interaction candidate passed all 12 release game invocations in
`interaction-dev/matrix-796f4c7c1f074987a1894b3897f06bd3` under the phase-5
artifacts directory. Each of the primitive, cooked-loose and packed variants
passed interaction, create, fresh-process restore and replay. The restored full
snapshot and frame matched the originals in each variant, and all 15 sampled
replay frames matched byte for byte. Both cooked variants reported two resolved
cooked colliders and an actual cooked-floor hit. The earlier cooked-loose test
crossed the trigger twice because its fixed forward input continued through
the far edge. The current test turns back upon first entry and proves one enter,
one exit and an actual crate displacement. Debug checks continue on runner 75284.
Runner 23119 separately verifies the pre-interaction hardening source. Runner
43747 stopped on the old approach to the reopened door. The new approach passed
all three release variants. Copy the updated example README along with the
candidate Rust sources when integrating after hardening verification.

Animation work now has a separate local branch and sibling checkout
`UBE-animation`, branch `phase-6b-animation`, commit `cd129be`. Its plan is
`docs/plans/PHASE-6B-animation.md`. Real embedded glTF, external-buffer glTF and
GLB animation sources load and sample local transform channels. The all-feature
asset suite passed 207 unit tests, three animation integration tests and one
documentation test. The release animation integration tests also passed. A
fresh worktree needed the existing tests' `artifacts/phase-4` output directory
and ordinary Windows link support. The next animation change is importing
inverse bind matrices, joint hierarchies and vertex influences through the model
path. Visible avatar playback, cooking of rigs, and gameplay integration are open.

The isolated street candidate now passes the four release checks in
`interaction-dev/interaction-full-02` under the phase-5 artifacts directory.
The retained executable SHA-256 is
`f68f51524eb0b0bb8383802260f26555b293e1fa95a9da2028636198a0464dd6`.
The first process checked aimed use in both camera modes, distant-target rejection
and exhausting storage. The second exercised both NPC routes, following and saving.
The third restored the save in a fresh process. The fourth reproduced 600 game
ticks and five exact frames. The focused debug empty-storage check is in
`interaction-dev/interaction-empty-debug-01`. The test player now approaches
the door from the side after the NPC reaches the near side of the doorway.
The ordinary Cargo release binary copy was locked by the earlier run, so the
second run retained the freshly linked executable directly from release/deps.
Repeat the ordinary build after the old process exits. These results cover
the isolated changes, pending integration and verification in the main checkout.

All 13 workspace gates passed on the hardening source snapshot. Both all-feature
profiles passed 868 tests with 82 ignored. The complete command logs and hashes
are in street-final-f0e6c59218bf443b8ff8d3ab8a90823c/acceptance.json.

The source/loose/packed test runner 23119 passed all nine release game checks
and started the debug scenarios
in street-assets-7d9f711928f543d6a0206ccd0bb139db. Read its latest results and
poll its actual handle. The binary-copy helper 28430 exited with a Windows
path-separator mismatch. Debug copies match. Release target paths had already
been replaced by a subsequent feature build. After 23119 finishes, use
street-retain-matrix.py --restore-profile to reproduce the original builds and
check their hashes. If they differ, record current rebuild evidence separately.
Never attribute a different hash to an earlier binary. The full workspace results
and the separate actual game executables have independent receipts.

Camera targeting is under implementation in artifacts/phase-5/interaction-dev,
an isolated copy of the hardening sources. source-base.json records its starting
hashes. GameplayContext camera_raycast uses the fixed-step obstruction solver.
Street offers a contextual prompt only for a target visible to the camera and
reachable from the actor's eye within 2.5 m. E uses the selected target. R also
collects from selected storage. Both production gameplay and test input share
the same actor, collider queries and motor. A debug offscreen check walked to the
door, opened and closed it, collected from aimed storage in both camera modes,
and rejected use while looking away. Its zero-asset-shutdown confirmation is in
interaction-proof-02/interaction-result.json. The first launch only failed to
initialize its relative user-data path. The next launch used an absolute path.

Isolated verifier 43747 builds release and runs interaction, create, restore, and
replay sequentially with fresh evidence in interaction-full-01 and per-mode logs.
The isolated copy adds a far-door denial and four gameplay-state witnesses to
the replay. These stronger cases require their own results. Its changes are
still separate from the frozen main checkout. Merge only intended source files
after the hardening milestone and reverify the merged source. General native
exit, avatar/animation, lighting, remaining audio, district performance, and
shipping tools are open. The broader engine goal remains active.

## Current: both-profile migration PASS; full-matrix/street verifier23119 LIVE

Verifier5461 TERMINAL0: focused game schema3 and live-session13 regressions plus
strict engine/example lint pass. After adding actual coordinator acceptance,
verifier74222 TERMINAL0 at street-migration-5f288c4138014a369c7bf9d36559e9c6.
Three quality gates + both builds +12actual GPU process invocations pass. For each
profile (release/debug), both active-follow and stopped-follow saves are written
by a separate v1 producer, loaded/migrated/re-saved by the current coordinator,
and loaded again in a separate current process. Each transition preserves full
snapshot bytes and pixels before gameplay. No window or physical input is used.
Independent-review.json verifies all command/log and retained-binary hashes,
current sources,8complete cold snapshot pairs and8exact frame pairs. The actual
debug/following/migrated.png was directly viewed: ordinary textured blockout only.
The legacy layout is intentionally reproduced from the inspected committedv1
producer; this is not a claim that the historical binary itself produced the fixture.
All asset charges drain to zero. Source session3/scene5 stay unchanged; game v2.

Owned verifier23119 LIVE: street-current-complete.py at
artifacts/phase-5/street-current-complete-fe592b5533ba41be96e481c9f99747bb.
POLL23119 FIRST. Freeze product source/tests/helpers/assets/manifests until terminal.
First child street-final-matrix.py at street-final-f0e6c59218bf443b8ff8d3ab8a90823c
runs all13 workspace gates, now requiring the exact skin-strip, legacy-candidate
and readiness-budget test names as well as historical stairs/camera controls.
Then the full release+debug three-variant street create/restore/replay driver runs
with the corrected explicit300s continuous resource wait and1200s overall run
budget. A successful execution still requires independent raw/image final review
and a guarded local commit; it cannot alone stamp phase acceptance.

Current matrix progress: default debug833/17ignored, default release833/17,
asset838/17 and churn857/29 have raw zero-failure results; watch/headless also
exit0, all-debug is running. Full matrix acceptance is not yet published.
A separate read-only retainer28430 is LIVE, waiting for this exact matrix receipt
then copying only four public street executables (both profiles) before later
feature builds overwrite target paths. POLL28430 after matrix completion; verify
retained-street-binaries.json hashes. Do not treat the waiting helper as a build.

Prepared ignored helpers (not executed/accepted yet): street-current-review.py
reviews current both-profile raw outputs and generates viewable PNGs; independent
image inspection must still be recorded. street-hardening-commit.py requires
all source/log/binary/raw/image/migration receipts and exactly21 intended files;
it has NOT committed anything. Run street-required-check.py AFTER23119 is terminal
to provide the plan's literal cargo check --workspace --all-targets --offline
--locked command in addition to strict-Clippy coverage, before using the commit
guard. No hook override: only a pre-push hook exists; no commit hook/network run.
The game-builder guide now explains the current worktree's version2 migration,
readiness budget and remaining camera-ray/native gates. Its prior06f receipt is
explicitly a prior committed milestone rather than current hardening acceptance.

HEAD06f47e7. No remote/Qwen/desktop activity. Camera-ray targeting/HUD prompt and
native phase exit remain mandatory; fullP5 and later engine upgrade remain ACTIVE.
After this tested hardening slice, implement the targeted public camera-ray
interaction path rather than leaving remote E as the final game behavior.

## Latest: debug replay readiness defect; explicit street-save migration implemented

Previous goal turn was PROGRESS: independently checked release raw evidence and
started the debug verifier. This continuation confirms63903 TERMINAL1. Its actual
debug primitive create and separate-process full restore PASSED, but record failed
at0ticks: live resource readiness exceeded its fixed30second budget. The shared
ordinary/replay boundary explicitly waits for navigation as well as assets/audio;
the real unoptimized street bake takes longer than30s. No replay tick or screenshot
passed; cooked-loose/packed debug cases were NOT RUN after the first failure.
Evidence: street-assets-d2fd9c8263744e52ba1aef7940528cff/results.json and actual logs.

Implemented LiveSessionConfig.with_resource_timeout with unchanged30s default,
validated1ms..1hour and per-continuous-wait enforcement/reset. The overall headless
wall deadline remains independent. Street replay explicitly requests300s. Added
controls for expiry, reset, zero consumed ticks, and invalid configuration before
trace/report creation; old default-timeout negative control remains unchanged.

The committed v1 street producer was inspected directly. It used radius0.15 while
following AND could retain a player destination after F-off. Stronger new rules
therefore use game-payload version2. The factory admits known v1 navigation rules,
keeps the original scene/payload/version unchanged during private preparation,
and normalizes after the first published callback: active follow gets current
player feet/1.1m standoff; stopped old-follow destinations clear; fixed waypoints
stay. New writes then usev2. Session3/scene5 formats are unchanged. A focused test
covers both old states, immutable preparation, strictv2 rejection and corrupted/
future candidates. Actual coordinator/cold-process migration acceptance still due.
Staged draft at street-migration-draft was guarded against four original hashes
before being applied; its old files are historical draft inputs, not current proof.

Owned quality verifier5461 LIVE at street-compat-quality-dbe37ce4d8e447c68c130236cd36a552.
POLL5461 FIRST; freeze product/helper/asset inputs until terminal. It formats then
runs game tests, all live-session regressions and strict engine/example lint.
Release receipts below are now HISTORICAL for earlier source hashes; actual new
readiness/migration, both-profile replay/asset integration and full13gates remain.
HEAD06f47e7; no newer commit/remote/Qwen/desktop activity. Goal ACTIVE.

A phase-scope audit also confirmed camera-ray interaction plus HUD prompt is still
missing: E is currently remote and R proximity-only. It remains mandatory in the
phase brief/README, alongside native exit. Later P6b/P6a/audio/P7/P8 remain intact.
User selected “6.2 Astra fast”; acknowledged without editing model settings.

## Latest: release asset/replay raw evidence verified; debug verifier63903 LIVE

Supersedes old LIVE96843 instructions below. Session96843 no longer exists and
all14 command exits/log hashes plus retained executables were checked against the
completed execution.json at street-assets-a235976ae99249d98d6fd6f1356d224b.
Independent current-source review passed: independent-review.json and the ignored
street-release-review.py. Three variants each prove exact complete saved/restored
snapshot bytes and pixels in separate processes, all6 configured-radius Arrived
results (18total), real door-route versus outside reroute crossings, physical
crate displacement/one enter+exit, and600tick exact scene/game trace replay with
5exact PNG pairs (15total). Both mesh variants require2 cooked colliders and an
actual native ray hit on the cooked floor. Packed record-240.png was directly
viewed: textured blockout only; no final-art claim. Debug/native/fullP5 not claimed.

Current owned session63903 is LIVE: street-assets-driver.py --debug-only at
artifacts/phase-5/street-assets-d2fd9c8263744e52ba1aef7940528cff.
POLL63903 FIRST. Freeze product source/tests/helpers/assets/manifests until terminal.
Fmt/game-schema tests/strict example lint/debug build/asset preparation exit0;
debug-primitive-create currently running. Then separate-process restore/replay
for primitive, cooked-loose and packed follow automatically. No desktop input.
A --debug-only selector was added to the ignored driver to retain completed release
proof without repeating it. No product changes since that release source snapshot.

Known v1 follow-save semantic compatibility concern below remains OPEN; fix and
verify it before finalizing the milestone, then rerun affected source-bound checks.
Broad current-source full13 gates and final local commit also remain. HEAD06f47e7.
No publication/Qwen/desktop activity. Goal ACTIVE; all later engine phases remain.

User model/reset question answered: recommend GPT-6.2 Astra / High / Standard speed,
stronger diagnosis rather than an unsupported30percent throughput promise. No
model/settings changed. Local default config alone does not identify chat model.

## Current asset/replay verifier96843 LIVE; recorded return-route defect fixed

POLL96843 FIRST. Freeze product source/tests/helpers/assets/manifests until terminal.
It is running street-assets-driver.py --release-only at
artifacts/phase-5/street-assets-a235976ae99249d98d6fd6f1356d224b. Last confirmed stage
release-primitive-replay; fmt/game tests/strict game lint/build, offline asset
preparation, primitive create and SEPARATE-PROCESS restore already exit0. Do not
restart from an observation timeout. Source-free cooked-loose/packed stages and
replay acceptance remain unproven until their actual logs/results pass.

The exact upper-floor return failure was isolated using the real authored scene:
native walking down the stairs AND into the left passage succeeded, but the grid
goal attached to a physically clear point inside the controller's contact skin.
It could exit that point but could not enter it. Existing neighbor fallback was
not enough because that wrong own-column goal node could exit to the real goal.
Small wall-only regression failed NoPath before correction at
skin-focused-37a34bf586ce4eb6b9152021530a5165. Clearance now includes the actual
controller skin, evaluated from the actual margin-inflated capsule height and
CharacterLength policy, with the matching standing-envelope vertical placement.
No actor/waypoint/scene wall was moved. The default and3m half-height regression
now pass at skin-focused-8e78dd9041a443878bd12730b75ff6cc; stair regression still
passes both directions. The exact recorded real-scene route now passes at
street-nav-diagnostic-edd8ac45db624d6292a060950ff1592a (native and grid paths).
Earlier diagnostics b78ef1dff3d441a68c3e65599aa94f2c/fde6b598a5c94feeae64f0e811fdb054
retain the original false NoPath and one-way goal attachment.

Current shared NavQueryWorld.clearance_radius also drives cardinal connection
reach and regional dirty padding, avoiding a hardcoded radius that omits skin
for nondefault profiles. Scene prevalidation remains a lower bound; native build
checks the full envelope against max_connection_cells. This final extraction/
padding change has focused regression success, but broad current-source matrix
has NOT RUN yet; earlier skin-quality proof is historical for these final hashes.

Strong release primitive run PASSED completely at
street-hardened-e5461a7dcfce48399d7ef96742a0a32e: configured0.15m AND actual Arrived
status, descending return, an active open-door path interrupted by real hinge
closing, old path hidden while rebuilding, actual outside reroute, native physical
door closing, reopened passability, follow standoff1.0922207m within1.1m, F-off
Idle/cleared goal, final upstairs Arrived, nondefault camera policy and exact full
snapshot/pixel restore in a separate process. Assets drain to zero. This was
RELEASE ONLY and prior to later geometry/replay fixture code; no debug/current
complete-phase claim. Focused native geometry13/kernel24/runtime8 and strict
workspace lint passed before the final shared-radius extraction at
stair-quality-cf265c55e6cc47b4be89187e069af0ce.

Current uncommitted example adds GeometryMode/create_with_geometry through public
engine APIs: actual triangle-mesh floor + convex-hull pushable crate, with original
or portable.ubem model paths. New feature-gated acceptance helper cooks a real
pack and exports source-free loose UBEM, then records/replays600 actual gameplay
ticks with5 exact PNG comparisons. Game updates with an error cannot silently
opt into replay. The public observer also requires2 prepared cooked colliders
and an actual native ray hit on the cooked floor. Tests/helpers do not import
private runtime APIs. Original glTF/metadata are copied to an isolated fixture;
the original fixture path is moved offline only after strict path-containment
checks. Product assets/user saves are untouched. Full debug versions, final local
gates/raw review/commit/native exit remain mandatory after current release feedback.

HEAD remains06f47e7; no new local hardening commit. Goal ACTIVE, no desktop/Qwen/
remote work. Remaining engine phases/co-op decision unchanged. Review old v1
following saves when finalizing stricter game-intent validation: old following
radius0.15 versus new1.1 is a known semantic compatibility concern, not a wire-format
change. Do not silently reject legitimate old game intent without documenting or
migrating it. No code migration has been implemented yet.

## Latest continuation: verified06f47e7, stronger street descent remains open

Previous turn was PROGRESS. This continuation completed all13 local gates and
independent raw/image/retained-binary review, then committed the17-file street/stair
milestone locally as06f47e7d069c4938414c9d756cf2c950ee562c72. Receipt:
artifacts/phase-5/street-final-415b882b37b14eeba30afbf13ab6b094/postcommit.json.
It binds545 source inputs257 retained executable hashes, zero CPU failures and the
historical0.4m reached/fresh-process exact state+pixel proof. Clean tree at commit.
No remote writes. Later LIVE58891/precommit instructions below are superseded.

Current UNCOMMITTED hardening modifies examples/street lib/gameplay/check, adds
src/tests.rs and src/bin/check/probe.rs, and extends the existing short-stair kernel
regression to both directions. No core implementation changed after06f47e7.
- Actual configured arrival radius and public GameplayContext Arrived status are
  required, with per-route arrival.json evidence. Pure public test-plugin/factory
  wrappers observe profile/path/feet/joint/blocker without engine-private access;
  factory preparation does not mutate live observations (reset on first published
  callback). Native game stays independent of the acceptance wrapper.
- Game-owned follow uses1.1m standoff for two physical capsules; F-off clears goal
  and returns to Idle/default waypoint radius. N restores waypoint rules.
- Saved candidates reject duplicate entity roles, mismatched door motor intent,
  non-dynamic crate/door, wrong trigger filters, unconserved supplies and invalid
  nav rules. Two meaningful game-schema tests and strict game/all-target lint pass.
- Camera policy is now nondefault radius0.18/margin0.25/recovery0.45; source code
  checks pass. Full current save/replay/phase acceptance is still incomplete.

Owned hardening verifier15518 is TERMINAL1, confirmed from its actual session.
NO verifier remains live. Folder:
artifacts/phase-5/street-hardened-733ececf1d1941feb171e061c68b8ad0.
Release passed schema tests, clippy, build and actual configured Arrived to the
other room AND upstairs. Then return-left timed out after300s. Final profile Ready,
agent Pending, path empty; repeated search counter resets, no command errors,
hinge Active/angle1.4444677 and blocker disabled. NPC feet remained
[-3.9353154,2.4180999,-4.3725066], goal is[-5.25,0,-1]. Read return-left-failed.snapshot.json,
return-left-failed-observer.txt, route/arrival files and release-create.log. The
remaining close/reroute/follow/fresh-process and debug stages DID NOT RUN. Do not
extend this deadline again or mark those checks passed from unexecuted code.

Next diagnosis: reproduce the FULL12-step street's downward connectivity, using
the recorded coordinate and actual authored alignment/landing/rooms. A generalized
four-step test was strengthened to native AND grid paths both up and down and
PASSES at artifacts/phase-5/stair-focused-8867f453b6c14fea9ec6856424d3b4a0. This rules
out assuming all short-tread descent is broken. Do not alter standing support,
heuristics or sampling blindly; establish the exact failing native/grid segment
on the real scene first. An ignored public diagnostic client can depend directly
on engine_navigation/engine_physics and engine-street to examine the actual scene;
the shipping example must continue using only the public engine facade.

No model settings were changed, no desktop control or local Qwen load, no spending
or remote write. Owner's unattended-only constraint remains. Full goal ACTIVE:
finish stronger street, loose/source-free cooked and GPU replay/native exit, then
P6b beforeP6a/spatial audio/measuredP7/P8 and the co-op decision gate. Preserve all
proof scope and old failures. A model change can resume directly from this state.

## Authoritative verified street/stair milestone; final local commit next

Matrix58891 is TERMINAL0. All13 local gates passed at current source hashes:
default debug/release827/17 ignored, asset832/17, churn851/29, watch849/18,
headless830/18 and all-feature debug/release862/82. Zero failures. Proof is
artifacts/phase-5/street-final-415b882b37b14eeba30afbf13ab6b094/acceptance.json.
No source owner remains. Current public raw/image/retained-executable review is
rerun after that lock release at street-public-3de33b8b60cb4c5ba9f49891dd060771.
The scoped guarded local commit is next; native/packed/replay/Arrived flags remain
incomplete. Earlier live58891 language is historical.

Next concrete slice after the local receipt: tighten street arrival to the actual
configured radius, probe navigation status through a public GamePlugin wrapper,
check a path changes when the real hinged doorway closes, and implement/test a
follow stopping distance appropriate for two physical capsules. Default0.15m goal
radius at the player's exact feet is too small for following a collidable player;
use a game-owned standoff radius and restore waypoint radius when following ends.
Harden saved game distinct references/body/trigger/container intent, then exercise
loose cooked/source-free pack and recorded GPU replay. This does not change the
engine/game boundary or authorize desktop/remote work.

##50-action continuation checkpoint: matrix58891 still LIVE

This turn made PROGRESS: native walkable40cm-tread/20cm-rise staircase reproduced
a false NoPath in the sampled grid, then passed after actual native standing-support
sampling. The combined corrected public street now passes both-profile room and
upper-floor movement plus exact separate-process full snapshot/pixel restoration.
Raw/image evidence and its limits are described immediately below. Full goal ACTIVE.

POLL58891 FIRST. Last owned poll confirms LIVE; do NOT restart or infer terminal
from a pointer/lock. Freeze product source/tests/helpers/assets/manifests until
terminal. Folder street-final-415b882b37b14eeba30afbf13ab6b094 under artifacts/phase-5.
Completed7/13 gates, all exit0: fmt, default/all strict lints, default-debug827/17
ignored, default-release827/17, asset832/17, churn851/29. Watch-debug currently
running. No CPU failures. No street/core local commit yet; HEAD3db1b84.

After terminal0, run artifacts/phase-5/street-public-review.py ONCE. It was updated
to immutable retained run executables and the four actually viewed images; the
attempt during the active matrix correctly refused its lock. Final acceptance
must therefore be regenerated then, not assumed current from an older receipt.
Current public output: street-public-3de33b8b60cb4c5ba9f49891dd060771. The saved/closed
release raw images exactly match debug; the differing release overview was also
directly viewed. visual-review.json records four viewed PNGs/raw hashes. Original
execution.json is immutable; retained-binaries.json binds both original run hashes
to per-profile verified-engine-street-check.exe copied BEFORE subsequent builds.

Prepared artifacts/phase-5/street-core-commit.py is NOT RUN. It guards the exact17
working files, clean staging, baseline/source/log/matrix/retained-public-binary/
raw-evidence hashes, all13 gates and actual images before local commit. Inspect
final source/diff and reconcile top checkpoint to verified scope before running;
record its postcommit receipt. No remote write. The source-free/replay/native and
configured-arrival flags in that receipt intentionally remain FALSE.

Do not redefine0.4m reached as configured0.15m Arrived: saved NPC is0.340543m from
the goal. Next strengthen actual configured arrival, follow and closing-door
rerouting; complete source-free cooked/packed street and record/replay, nondefault
camera save and native exit. Review game-factory distinct-reference/type guards
when hardening the combined example. Preserve all existing P5 requirements and
laterP6b beforeP6a/spatial audio/measuredP7/P8 plus co-op decision. Owner away:
no prompts, desktop control or Qwen loads. All experiments/failures retained;
speculative unchanged-pose walking cutoff was removed after measured native jitter.

Mandatory50-action log saved. No reflection helper available in the prior startup
audit; no speculative playbook updates. This boundary is not goal completion.

## Current final-matrix ownership58891; corrected full street scope passed

POLL58891 FIRST. It is LIVE in the13-gate workspace matrix at
artifacts/phase-5/street-final-415b882b37b14eeba30afbf13ab6b094. Product source/tests/
helpers/assets/manifests are frozen until terminal. Both strict lints and fmt pass;
CPU default-debug was active at last poll. The previous23392 sequence is terminal0.
Its current13 native geometry,23 navigation kernel and8 runtime-navigation controls
plus strict workspace lint all passed at stair-quality-dc413cf1875d4f5da5a97e33c212d820.

Corrected integrated street PASSED create and SEPARATE OS PROCESS restore in BOTH
profiles at street-public-3de33b8b60cb4c5ba9f49891dd060771 under artifacts/phase-5.
The NPC traverses the other room and all12 short-tread stairs through real motors.
Physical hinged open/close intent, stable logical blocker, prop pushing, storage
20->19/carried1, exactly one trigger enter/exit, first/third renders, complete saved
bytes and restored pixels and zero owned assets are exercised together. Both
saved/restored snapshot files are byte-identical per profile; both saved/restored
640x360 buffers are exact. Saved NPC feet are[-3.8749082,2.418226264,-4.183789],
distance0.340543m to authored upper goal; this fixture's reached threshold is0.4m,
NOT the configured0.15m Arrived status. Do not conflate those. Strengthening that
and proving follow/closed-door rerouting remain before full Phase5 exit.

Initial independent raw review passed, but its derived acceptance currently names
the original target executables. BEFORE this matrix could replace them, BOTH run
executables were copied with exact original SHA checks to each output profile's
verified-engine-street-check.exe; retained-binaries.json binds originals to copies.
street-public-review.py now validates these immutable copies and four directly
inspected current PNGs/visual-review.json plus all raw data. Its latest attempted
rerun correctly refused the active verification lock; wait for58891 terminal,
THEN run it once to regenerate final acceptance. No bypass/overlapping builds.
Debug overview/saved/restored-closed and release overview were directly inspected;
the release saved/closed images byte-match those debug images. Blockout art only.

No new milestone commit yet; HEAD3db1b84. The prepared matrix includes all feature
variants and the new short-stair regression/guard, retaining source/log/executable
hashes. After it and raw review pass, inspect final diff and commit a scoped LOCAL
milestone. No remote writes. Source-free cooked street, replay, nondefault camera
policy, configured arrival/follow/reroute, native exit and laterP6b/P6a/audio/P7/P8
remain. No owner input/desktop/Qwen loading. Earlier LIVE entries below superseded.

## Current verifier23392: native stair support plus full street

POLL23392 FIRST. It is LIVE, serializing stair-quality and public debug/release
street create/SEPARATE-PROCESS restore. Product source/tests/helpers/assets/manifests
are frozen until its owned terminal result. Quality folder:
artifacts/phase-5/stair-quality-dc413cf1875d4f5da5a97e33c212d820;
street-public-latest.json changes only when its next stage starts. Older86331 is
terminal1 after its debug bake exceeded120s without publishing; no route was
accepted from that run. Current check uses a bounded300s INCLUDING asynchronous
unoptimized bake, based on the corrected small kernel's measured4.45s versus1.40s
old failing build. Still require actual grounded other-room AND upstairs arrival,
not just Ready status. No successful full street proof yet at corrected sources.

13 native geometry controls,23 kernel and8 runtime-navigation checks and strict
workspace lint passed at the prior support/bounds source. Current rerun additionally
clarifies the surface-input precondition and corrects the CLI bake allowance.
All edge walking, resource/cancellation bounds and invalid/blocked/headroom guards
remain. The full13-gate final matrix driver is prepared, NOT RUN, at
artifacts/phase-5/street-final-matrix.py. Run after the integrated flow passes.

One proposed exact-pose early stop was tested and REJECTED: even a blocked native
capsule jitters by roughly1e-4m against a wall. Its failing80-operation experiment
and trajectory are retained at blocked-walk-4017db57b72d47d8ae53b3510d446f7a,
blocked-walk-a9aa7575146c4440b582287e44886e5b and
blocked-walk-2cc8aa52d77c41c8882cc6029102c2da under artifacts/phase-5.
The speculative cutoff, temporary test and raw prints were REMOVED. Do not restore
them or substitute an approximate movement cutoff without new evidence. Measured
bake optimization belongs in the already-requiredP7 work; source remains safe.

The earlier initial loose/primitives both-profile street proof still describes
only its historical hashes; source-free cooked integration, follow/door rerouting,
replay, nondefault policy, full local gates and native exit remain mandatory.
No owner action/desktop control/model load/remote writes. Goal remains ACTIVE.

## Active continuation: short-tread kernel defect reproduced and corrected

Previous turn was PROGRESS: camera milestone3db1b84 was locally committed and
initial street interactions/fresh-process restoration passed. Full goal active.
Current owned sequential verifier86331 is LIVE; POLL86331 FIRST and freeze all
product source/tests/helpers/assets/manifests until terminal. It runs stair-quality
then the public street driver. Quality pointer: stair-quality-e588e813befa4acb97eb562c6c61b19b
under artifacts/phase-5. Earlier99608 and56361 are terminal1; their failures remain.

Actual pending-search instrumentation ruled out starvation: per-job used/expanded
counts advanced, then reset after exhausting the same disconnected graph. Mesh
had2468nodes/59717edges. Periodic snapshots aliased its short NoPath state to
Pending; increasing the wait did not fix the staircase. A deterministic23rd kernel
regression first proves the native controller can walk four20cm risers on40cm
treads, then requests a0.25m-grid route. Native walk PASSED and grid route FAILED
NoPath before correction at stair-focused-0e880b9b2d714b049c368837b312cf1b.

The capsule's rounded bottom can rest on the next riser's corner above the ray's
tread height. Strict clearance at the raw sampled surface discarded all such
intermediate nodes. The working fix asks the actual native controller for vertical
standing support within one configured step, with fixed X/Z, free raised start,
real grounded result and final clearance. No actor teleports or unverified links;
normal walking checks still prove every edge. Keep bake-height bounds. A matching
native guard rejects disabled stepping, occupied walls, low ceilings, invalid
coordinates and exhausted work budgets. The original failing regression now PASSES
at stair-focused-0d07a0d2c45f48aaabb658cf4923d821.

Initial related physics, all23 navigation kernel cases and runtime-navigation cases
passed; strict lint then caught an example counter style issue, now corrected.
Current rerun includes that fix and bounded-height admission. The full current
street upstairs route, fresh-process restore and broader workspace matrix are NOT
yet accepted. Do not claim fixed street behavior from the isolated kernel test.
Remaining combined street/follow/closed-door routing, cooked/source-free/replay,
native exit and later engine phases are unchanged. No owner clicks/remote work.

## Latest continuation at50-action boundary: upstairs route remains open

Verifier1609 is now terminal1, confirmed by its owned session result. NO verifier
currently owns the source. The latest street output remains
artifacts/phase-5/street-public-72067af0db17405ab87d80fffc93c28b.
Debug create PASSED the other-room route and then FAILED the upstairs route after
its120s wall deadline. At the end profile was Ready, agent Pending, one search,
64 search operations/frame and no path. Read the actual upstairs-route.json,
upstairs-failed.snapshot.json and full debug-create.log before changing anything.
This is not a NoPath verdict or proof of quantum starvation. Establish the exact
phase/work cursor and source/profile lifetime; do not blindly extend deadlines.
Earlier statements that this current run is LIVE/other-room-pending are historical.

Baseline camera/doorway milestone3db1b84 remains verified. New examples/street,
Cargo.toml and Cargo.lock are uncommitted; no core source was changed after that
milestone. Initial both-profile basic interactions and separate-process exact
save/pixel restore passed at21b3c68e67c04e55af14f595511c5d65 before stronger NPC
checks were added. Latest street source has fmt/targeted check success only.
Strict lints, full matrix, packed/cooked street and replay are NOT RUN. No new
street acceptance, commit, native presentation or full engine completion claimed.

Next diagnose the actual upstairs pending search with a focused reproducible
regression if it is an engine defect, then rerun the integrated public flow in
both profiles before widening acceptance. Keep the entire remaining P5/P6b/P6a/
audio/P7/P8 contract, prior desktop Escape stop and no-remote goal authority.
Owner is away: proceed only with CPU/offscreen work, no prompts or clicks.
Action budget reached50; concrete checkpoint and mandatory stop log saved. No
reflection helper was available in the prior startup audit; no speculative
playbook changes. Full goal remains ACTIVE; this boundary is not completion.

## Current working slice: integrated street, unattended verification

Verified baseline is local commit3db1b84e3ff24b8bcf3245e8f3dc822f4f99c430. The
postcommit receipt is camera-obstruction-final-6f3fe3f031a146619cc2b4425d423c99/postcommit.json
under artifacts/phase-5: clean worktree at commit,539 inputs232 executables and all
four supplement hashes verified. No remote write. Historical precommit language
in older entries below is superseded by this receipt.

New uncommitted working source adds examples/street (public engine facade only),
workspace member and its root lock entry, without changing old street_blockout.
It authors two rooms, a12-step2.4m upper floor, curb, actual vertical dynamic hinge,
conservative stable door blocker, selected native player with prop pushing,
NPC route/follow controls, player-filtered trigger, registered Storage and
complete save factory. Native engine run stays separate from a feature-gated
windowless engine-street-check executable. Controls/limitations are in its README.
All source fmt and targeted all-target/playtest-headless checks pass so far;
strict lints/full matrix and this slice's local commit have NOT RUN.

The initial both-profile offscreen street check passed at
artifacts/phase-5/street-public-21b3c68e67c04e55af14f595511c5d65:
real door angle1.444rad, logical blocker disabled only after clearance, storage
20->19 with carried1, native crate displacement over2m, exactly one trigger enter
and deliberate back-out exit, first/third captures, save and a SEPARATE OS PROCESS
restore with EXACT full snapshot bytes and640x360 pixels, then motorized door close
and logical reblock. Both processes drain assets to zero. Debug overview/first/
third images were directly inspected. This is historical scoped execution after
later added navigation assertions/diagnostics; NOT full P5 or current acceptance.

The stronger actual NPC other-room/upstairs check initially ended after4000 fast
ticks (~17s) while profile remained Building/agent Pending. It never moved; no
NoPath or successful route was reported. Current fixture uses a120s wall deadline
and5ms cooperative sleeps, real grounded feet checks and saved failure traces.
Do NOT claim this is fixed merely by extending the deadline; measure the result.

Current owned verifier1609 is LIVE at
artifacts/phase-5/street-public-72067af0db17405ab87d80fffc93c28b.
POLL1609 FIRST and keep product source/tests/helpers/assets/manifests frozen until
terminal. The sequential driver builds debug/release and launches separate create/
restore processes. Its debug create was last observed Building/Pending. Source-
bound inputs/results and detailed runtime debug logs are retained. Older55341,
77251,30934 and45825 handles are terminal. No desktop windows or user input.

Lessons from actual street checks: initialize the isolated user-data base before
engine startup; a finite-thickness door needs real jamb/header/floor clearance
(4cm fixed an authored collision jam, not a motor/API defect); shared instancing
means one draw can render many entities, so do not require one draw per object;
prove sensor exit with an explicit crossing rather than elapsed forward input
against a pushable crate. Preserve all earlier failed evidence folders.

Next finish actual room/upstairs/follow/closed-door rerouting, strengthen saved
game schema guards as needed, run strict/default/all-feature local gates and
review current raw frames/snapshots. Source-free cooked/packed collision, street
record/replay, nondefault camera policy and current native full-suite/street exit
remain mandatory; the first street currently uses loose BoxTextured primitives.
Then P6b beforeP6a, spatial audio, measuredP7 and P8; co-op remains its decision
gate. Owner is away for12h: no prompts/clicks. Prior Escape stop still forbids
desktop control without new explicit authorization. No model switch or remote work.

## Current authoritative status: camera and doorway milestone verified

Verifier80935 is terminal0. No verifier currently owns the source. All13 local
gates passed at539 input hashes and232 retained executable hashes:
default debug/release825 passed/17 ignored; asset830/17; churn849/29;
watch847/18; headless828/18; all-feature debug/release860/82. Zero failures.
The raw review checks70 named navigation/camera/endpoint regressions, including
the exact recorded doorway position, bounded neighbor exhaustion and real actor
recovery. Proof: artifacts/phase-5/camera-obstruction-final-6f3fe3f031a146619cc2b4425d423c99/acceptance.json.

All FOUR current-source public supplements passed both profiles and independent
raw-byte/image review: camera-fallback-559817fa14c7483abb4136d03c934f34,
camera-obstruction-gpu-eacda24351434b7b909e632ecf14cbb0,
camera-session-095c22b1549e48e9a92a7ea625ca7f22 and
camera-mesh-watch-79c7f67e7ba34ea89838feb704fb06cb, under artifacts/phase-5.
They cover actual player capture at narrow/wide aspects, safe reduced-near head
fallback, full custom-policy hot/cold-owner save restore and rejected-factory
rollback, exact rendered references, real cooked-mesh source reload and zero asset
drain. The original archived900-byte failure also reaches its goal in all three
cold/hot reproduction modes at camera-archived-repro-aff1abadda004c0686c35af1fb8743d1.
P5-NAV-INTERMITTENT-01 is closed for that reproducible attachment defect.

The guarded local milestone commit is3db1b84; its postcommit receipt is retained.
No remote write is authorized by the current goal. Native camera windows, a
positive source-pending capture rejection and actual avatar fading are NOT RUN.
Atomic watched source publication was observed; no pending rejection was needed.
Historical LIVE handles and pending counts below are superseded by this section.

Next implement the planned examples/street integration through the public engine
facade. Preserve examples/street_blockout as the existing movement regression;
the new example combines physical hinged door and logical passability, pushable
crate, trigger enter/exit, registered game-owned storage, NPC route/follow,
curbs/stairs/multiple floors/two-room interior and both cameras. Close it with
nondefault complete save reopened in a fresh OS process, loose and source-free
cooked assets, replay and actual offscreen graphics. Native general/street exit,
P6b beforeP6a, spatial audio, measuredP7 and P8 remain mandatory. Owner is away;
continue unattended only. The prior Escape stop forbids desktop control until
fresh explicit authorization. No model switch or user clicks are required now.



## Doorway attachment regression: root cause fixed, combined verification active

Current owned verifier80935 is LIVE. It serializes endpoint-focused, camera-focused,
head fallback GPU, ordinary camera GPU, obstructed complete-session, mesh watcher,
archived-save reproduction,13-gate final matrix and raw review. POLL80935 FIRST;
freeze product source/tests/helpers/assets/manifests until terminal. The previous
82360 sequence is terminal1 after reproducing the NPC failure with diagnostics.
The old final-matrix pointer may remain until the new final stage starts.

P5-NAV-INTERMITTENT-01 now has a concrete cause. The instrumented public session
reached feet[0.46127874,0.018058002,-1.6354281], then stayed NoPath with a Ready
profile. Its column center is blocked by the doorway corner even though the
actual capsule is clear and an adjacent node is physically reachable. The old
endpoint method inspected only its own column. A deterministic kernel regression
failed before correction (owned67048), reproducing the real coordinate; it now
passes. An actual live native agent at that point also reaches its goal without
any teleport. The full22-case kernel and8-case runtime-navigation focused checks
pass, including occupied endpoint rejection and explicit1-operation budget failure.
Focused evidence: artifacts/phase-5/endpoint-focused-387f8a66747f473097f82ba74b330d11.

Endpoint attachment now preserves own-column preference, then tries bounded
neighbors within max(endpoint_snap,cell_size) horizontally and endpoint_snap
vertically. Every candidate/column is charged, ordering is deterministic, allocation
is bounded by validated dimensions/surface limits, and actual directional capsule
walking must succeed. It never snaps an actor pose or turns resource exhaustion
into NoPath. The current full public save/load and replay scopes must still pass
before calling the reported intermittent failure closed. Archived failed-state
restores also rerun, not just a newer lucky save.

The tight-room correction separately passed13 focused cases, old camera/save
checks and strict lints, plus both-profile actual fallback GPU/save/restore at
artifacts/phase-5/camera-fallback-89258f8403d54c5aa255838178114e80. Actual fallback
pixels equal a fresh first-person reference with near0.05; saved intent remains
third-person/near0.1. Actual viewport fade/near/fallback output and recoverable
camera failures are now wired. Those earlier proofs are historical after this
endpoint change; the current sequence reruns them at the combined source hashes.

No new current milestone commit has been made; HEAD remains344b496. Old camera
input counts may still equal539 but their hashes differ. Current raw review must
verify all70 named nav/camera/endpoint cases in every CPU variant, all supplement
source maps and retained executables before any guarded local commit. Full Phase5
still requires integrated hinged street, fresh-process/cooked and native exit;
P6b/P6a/spatial audio/P7/P8 and the co-op decision remain. No owner input, desktop
control, Qwen model load or remote write is needed for current work.

## Camera tight-room correction: current authoritative continuation

A real legal-config defect was reproduced after the first scoped camera checks:
a90-degree3:1 camera under a1.9m ceiling rejected its head safety volume although
the1.8m player fits. Before the correction, that error propagated out of the native
render path and could stop gameplay. The failing regression is retained. Current
code retracts to the actor head with a bounded reduced near plane when that yields
a proven free safety volume, keeping FOV and saved camera intent unchanged. It
reports actual near_plane/projection_fallback/player_fade; impossible minimum-radius
views remain explicit errors, but fixed gameplay/controls continue and native3D is
suppressed while UI remains. Switching camera modes clears the failure. Native
presentation has its own actual-viewport history and now reports the actual state
through GamePlugin.on_camera_obstruction (presentation only; not replay state).
GameplayContext also exposes the previous completed camera_obstruction_error.

13 current focused cases, old camera/save checks and both strict lints pass.
Current owned sequential verifier82360 is LIVE: focused -> tight-room GPU/factory
save restore -> ordinary GPU -> obstructed complete-session -> cooked-mesh watch
->13-gate full matrix -> raw CPU review. POLL82360 FIRST on resume and keep all
product source/tests/helpers/assets/manifests frozen until terminal. Latest stage
pointers are camera-obstruction-focused, camera-fallback, camera-obstruction-gpu,
camera-session, camera-mesh-watch and camera-obstruction-final under artifacts/phase-5.
The final pointer can still name the OLD pre-correction matrix until that stage
starts; do not conflate equal539 input COUNTS with equal source hashes.

Both-profile tight-room GPU execution already passed at
artifacts/phase-5/camera-fallback-89258f8403d54c5aa255838178114e80.
Actual captures match a fresh first-person reference owner with near0.05 exactly;
saved intent remains third-person/near0.1. A real SaveHandle/game factory restore
returns exact complete bytes and fallback pixels after switching to top-down.
Both owners drain all live model assets/CPU bytes/GPU bytes/jobs to zero. Three
frames have been visually inspected; raw/hash review remains before acceptance.
No current full camera commit or native-window certificate is claimed yet.

Earlier pre-correction539-input/232-executable CPU matrix passed all13 gates:
default820/17 ignored, asset825/17, churn844/29, watch842/18, headless823/18,
all855/82, zero failures. Its ordinary GPU, custom-policy complete-session and mesh
watch supplements were raw/image reviewed before this later source correction;
they are historical until the current sequence rebinds them at the new hashes.
The box analytical image discrepancy was traced to previous-callback/default-config
sampling and micrometre native solver precision. The corrected fixture samples
current SessionState, checks an independent native world against the analytic plane,
requires a free camera sphere and exact production pixels. Primitive analytic error
is under2 micrometres. Triangle-mesh checking keeps exact native/reference pixels,
free sphere and independent>=19cm front-plane clearance (default20cm swept margin);
it records the roughly0.2mm triangle contact discrepancy rather than pretending it
is a box cast. Source updates change actual collision and camera position with no
poll-time clock advance or intent-document mutation. They publish atomically:
pending_capture_rejections=0, so the guard's positive pending branch is NOT proven.

OPEN P5-NAV-INTERMITTENT-01: the first custom-camera session attempt timed out on
resumed NPC arrival after bytes/pixels restored. It lacked final runtime diagnostics.
The next both-profile attempt passed. The original saved900-tick bytes were then
reloaded exactly in three fresh/hot/rejected-then-restored modes; all reached goal
in1000/1014/1002 frames with native positions/traces and zero asset drain. No product
fix for the original timeout has been established. Preserve the failed evidence
and instrumented fixture; don't erase or claim that the one timeout is explained.
Require targeted continuation/street stress before full Phase5 navigation exit.

Watch-fixture failures were diagnostic-only: offline lock generation selected newer
cached registry versions, then normal restricted Windows access refused hard links.
The standalone lock was rebuilt from the engine lock with workspace-only update,
verified as a registry subset, and the cook-cache check ran with normal access.
No product dependency/lock changed. After watcher publication clears presentation
history, one real fixed boundary now seeds blocking state before testing recovery.
All failed runs remain retained. No model load, desktop control or remote writes.

Next: finish/review current82360, bind all current proofs and final diff, address
remaining scope/timeout findings and save a guarded local milestone. Then integrated
hinged street/fresh-process/cooked/native exit; P6b/P6a/spatial audio/P7/P8 remain.
Full engine goal ACTIVE; no owner input is needed for current unattended work.

## Third-person obstruction: implementation and owned verification

Navigation debug milestone is locally committed as344b496876f4db98f720a85052274e62bbb22fbf.
Its postcommit receipt confirms536 sources/232 binaries/13 gates plus separate
both-profile reviewed GPU/depth evidence. No remote write occurred.

Camera WIP adds validated CameraCollisionConfig nested under CameraConfig, with
an explicit default for older payloads and strict nested field/value validation.
No new external dependency or session format number is introduced. Public
camera_obstruction resolves actual bounded native sphere sweeps from actor head;
radius encloses near-plane corners at the requested FOV/near/aspect, mask defaults
to World/Prop, sensors are excluded, actor refs are excluded explicitly. Initial
head overlap is reported unresolved; rendering rejects an unproven safe origin.
Disabled collision skips the sweep. Fade output is bounded; no avatar is faded yet.

The shared gameplay boundary refreshes stable aspect1 authoritative state after
native completion and exposes the prior completed state to GameplayContext.
Native presentation uses a SEPARATE actual-viewport recovery history and elapsed
frame time, with immediate inward clipping, then uses the same final view for
audio. This avoids wide-view recovery jumping from narrow authoritative history.
Final presentation recasts interpolated head/current native geometry. Mode/config/
teleport/load resets clear both histories. Authoritative captures reclip without
presentation smoothing. Frozen playtest captures use the exact requested aspect.
Pending unsynchronized third-person source suppresses native scene geometry while
retaining UI and reports waiting; GameHost.capture rejects until a fixed boundary.
No render-time physics synchronization or game-clock mutation was introduced.

Earlier8 camera/runtime cases, legacy camera/save cases and both strict lints
passed. Added wide-view/frame-rate, moved kinematic prop and90-tick ordinary
third-person record/replay controls bring the intended focused set to11. The
kinematic fixture first queried a queued target before the native step; it now
proves that old pose remains until the step, then measures the real new pose.
The replay fixture first lacked mandatory playtest_state; it now provides its
owned update counter. Initial compile fixture errors were corrected; all failed
attempts remain in ignored artifacts.

Owned sequential verifier92280 is the current authority. It runs focused checks,
then both-profile public GPU camera captures, then the13-gate full matrix and
raw CPU review. Consult camera-obstruction-{focused,gpu,final}-latest.json pointers.
POLL92280 FIRST on resume. Freeze all product source/tests/helpers/assets/manifests
while live. No full camera acceptance or new commit is claimed yet. Inspect exact
results on terminal; review GPU images before accepting them. The public GPU probe
compares actual GameHost.capture to the native-sweep expected inspection view at
16:9 and3:1, compares unsafe-reference pixels and complete snapshot immutability,
and removes a real wall through a public deferred command.

Still required: current GPU inspection/proof, complete-session/factory and broader
saved camera rejection/restore controls, source-pending acceptance, native window
interaction and final camera scope audit. Then actual integrated hinged street/
fresh-process/cooked assets and full Phase5 native exit, P6b/P6a/spatial audio/P7/P8.
The full goal remains ACTIVE. Unattended only: no owner clicks, desktop control,
model load or remote writes. Camera source WIP must not be described as accepted.

## Navigation debug presentation: full scoped acceptance, pending local commit

Verifier76265 is terminal0. All13 source-bound gates and raw review passed against
536 inputs/232 test/application executables: default debug/release809/17 ignored,
asset814/17, churn833/29, watch831/18, headless812/18, all debug/release844/82;
zero failures. All54 named navigation/debug cases are checked in every CPU variant.
Proof: artifacts/phase-5/nav-debug-final-f2711169f70149699e5a6561232f60eb/acceptance.json.
Both actual public GPU profiles/depth cases have their separately reviewed proof:
artifacts/phase-5/nav-debug-gpu-07ee8d17035d4a0babc72922d466fb9e/acceptance.json.
Final source/API/shader/ownership diff was reviewed; no source changed during the
owned matrix. Native inspector interaction is still NOT RUN. No verifier is live.

Guarded local commit uses nav-debug-commit.py, binding both proofs and checking
all source/binary/log/client/pixel hashes plus the exact19 changed files. Read its
postcommit.json for the actual committed identity/clean-worktree verification.
The CPU proof intentionally leaves GPU acceptance to the separate supplement.
Historical save/session and native proofs retain their original source boundary.

Next: implement the third-person obstruction slice specified at the end of the
Phase5 plan. It must cover actual viewport near-plane safety, exclusion/layers,
fast inward clamp/slow recovery, bounded fade output and teleport/load reset with
shared ordinary/record-replay/offscreen integration. Actual hinged street/native
exit, P6b/P6a/spatial audio/P7/P8 remain required. Full goal ACTIVE. Continue without
owner input/desktop control, model load or remote writes.

## Navigation debug drawing: GPU reviewed, CPU matrix running

Owned sequential verifier76265 is live. GPU phase terminal0 in debug/release;
source-bound13-gate matrix is running. Current matrix:
artifacts/phase-5/nav-debug-final-f2711169f70149699e5a6561232f60eb.
POLL76265 FIRST on resume; do not edit source/tests/helpers/assets/manifests until
terminal. No CPU acceptance or commit is claimed yet. The wrapper subsequently
runs nav-debug-review.py only if all13 commands pass. Product inputs remain frozen.

GPU raw review accepted:
artifacts/phase-5/nav-debug-gpu-07ee8d17035d4a0babc72922d466fb9e/acceptance.json.
Actual public facade-only NPC detour shows176 current sampled cells,10 route
segments/714 lines,3309 changed pixels and one extra draw call. Source capture uses
two counted operations. Ordinary disabled and enabled zero-line captures preserve
pixels exactly within profile; actual SceneDocument/session bytes and clock stay
exact. One-cell/four-line cap reports omitted cells; invalid limits reject.
Separate production renderer check proves solid-cube depth occlusion,10 visible
front-line pixels, empty-line pixel equality and rejected-input recovery. Current
frames exactly match the visually inspected prior per-profile frames. Crossprofile
bare/overlay/limited differ by at most two pixels with one channel level; depth
frames are exact. Evidence records measurements rather than claiming bit equality.
Native F3 cells/routes controls share the pipeline but have NOT been clicked.

Focused previous verifier45285 passed nine scopes: admission, runtime debug,
ordinary navigation, scene/kernel/physics and both strict lints. The first full
matrix stopped at all-feature lint on new test chunks_exact; fixed to as_chunks,
then both GPU profiles reran at the new source boundary and the13-gate matrix
restarted. Earlier ignored-client attempts corrected a renamed lock entry and an
unsupported full-plugin snapshot call; the current overlay probe compares actual
scene/session bytes and does not claim a new complete saved-session test.

Next after terminal0: inspect CPU proof/raw outputs, bind current GPU evidence,
review final diff, local guarded commit/receipt. Full navigation/P5, actual hinged
street/native exit/camera, P6b/P6a/spatial audio/P7/P8 remain required. Historical
complete-session d980 evidence retains its source scope. No user input, desktop
control, model load or remote writes. Full goal remains ACTIVE.

## Public complete-session navigation: reviewed scoped acceptance

Both-profile execution93213 is terminal0. Four current frames inspected; all
source/client/binary/log/image hashes and raw full snapshots were rechecked. Proof:
artifacts/phase-5/nav-session-be438aa089d547e4833540c40a6612c5/acceptance.json.
Actual version3 complete snapshots, not just SceneData, restore byte-exact through
SaveHandle/game factory in hot and fresh GameHost owners. Restored production
pixels match the saved frame exactly within each profile. Goal[3,0,0],0.5m profile,
NPC motor/clock/camera/game payload and five-entity scene return; the working
mutated state had0.25m profile/reversed goal plus a sixth entity. Deliberate factory
rejection preserves that working complete payload and pixels. Hot/cold goals
resume to arrival; obsolete command receipts are rejected by the new plugin.
Both owners drain actual live assets/CPU bytes/GPU bytes/jobs to0/0/0/0. Saved ticks
are858 debug and111 release (unrecorded asynchronous builds differ in wall timing).

The fixture initially used request_spawn instead of public spawn, then polled a
queued load without the required fixed dispatch boundary. Both were corrected in
ignored probe code; product source533 inputs/232 accepted executables stayed exact.
Load dispatch now runs one tick, then polls without advancing during byte/pixel
comparison. Cold bootstrap waits for the real factory publication before NPC use.
This is same-process hot/cold ownership with ordinary rendered model assets and
primitive native collision; fresh-process restore, cooked collision asset lifecycle,
actual hinge, avatar and GPU grid/path rendering are still separate requirements.
No verifier is live. Current milestone source remains d980dbe; this is a docs-only
acceptance update. Next implement bounded depth-tested GPU navigation debug lines
in both native and offscreen paths, then the remaining street/camera/P6b/P6a/P7/P8.
Full goal ACTIVE. Unattended only; no desktop control or remote writes.

## Public GPU navigation supplement: reviewed

Both-profile execution76606 is terminal0. All four images were inspected and the
533 inputs, prior232 binaries/logs and client artifacts were rechecked. Evidence:
artifacts/phase-5/nav-public-0298c466a73e4fe99220e3fb5f18f69c/acceptance.json.
Both profiles show cube NPC arrival after1.838694m actual lateral detour, one
physical-command receipt,15,534 changed pixels and one instanced draw for three
textured cubes. Native feet finish[2.9291623,0.0180061,-0.0704881]. Before images
match exactly; after differs at only two pixels by one color level. Both counted
work controls and GameHost shutdown pass. The initial image-review receipt assumed
bit-exact cross-profile pixels; actual measurements corrected that assumption.
This is a kinematic blocker, not a hinge; cube proxies are not avatars. GPU grid/
path drawing and complete saved-session restore remain unverified. No verifier
is live. Prior turn made progress by committing runtime d980dbe/executing the probe.
Next: complete public save/load/asset-owner and GPU navigation debug acceptance.
Full goal ACTIVE; unattended only and no desktop/remote writes.

## Runtime milestone committed; public offscreen continuation

CPU runtime milestone is committed locally asd980dbe621a82071ba343d1e7a856b50ec4d298f.
Its postcommit receipt confirms clean source533 inputs/232 executables/13 gates:
default debug/release806/17, asset811/17, churn830/28, watch828/18, headless809/17,
all debug/release841/81, zero failures. Earlier pending-commit wording below is
historical; that commit/review is complete. All51 named cases pass per CPU variant.

The next work is a separate ignored public engine-only GPU client at
artifacts/phase-5/nav-public-probe, driven by nav-public-driver.py. It builds/runs
debug/release offline under the verification lock, checks registry lock subsets,
and preserves all533 inputs and accepted binaries/logs. It uses actual GameHost,
textured cube proxies, NPC motor snapshots, an authored logical blocker plus a
kinematic physical door teleported through public commands, status/grid/path reads,
and paired fixed-view production GPU captures. It retains native detour/arrival,
one command receipt, counted work, GPU triangle work and changed-pixel assertions.
No actual hinge, avatar, GPU navigation grid/path drawing or complete saved-session
acceptance is claimed. Images require inspection before accepting the supplement.

First two public attempts stopped in the fixture: custom data base was absent,
then the fixture incorrectly required3 draw calls for3 instanced cubes. The client
now creates its isolated base and permits batching while requiring positive draws
and at least36 triangles. Product source is unchanged; failed evidence remains.

Current supplemental verifier76606 status: passed. Latest evidence: artifacts\phase-5\nav-public-0298c466a73e4fe99220e3fb5f18f69c.
If live, poll exact owned76606 first and keep all product source/tests/helpers/
assets/manifests frozen until terminal. If terminal, inspect exact results/logs;
only a passing execution.json plus verified images can accept this GPU supplement.
The source-bound CPU proof stays separate. The pending checkpoint change is docs
only; the public probe source/manifest/driver are ignored artifacts.

Next: finish/view/bind the public GPU pair, then complete-session/asset-owner and
GPU debug grid/path controls, actual hinged street/native exit and camera work.
P6b before P6a, spatial audio, measured P7/P8 and the co-op gate remain. The full
objective stays ACTIVE. Owner away; no clicks/desktop control or remote writes.

## Ordinary runtime navigation: current unattended continuation

Entry38b6693ff02adaa3ffc2d1fe02a4686dc7efdb85 was clean on resume. This turn
makes authoritative progress by wiring saved profiles/goals/obstacles into the
ordinary EngineApplication gameplay boundary. No old verifier was live.

GameplayServices owns transient NavigationRuntime. Each of at most four profiles
has a unique NavOwner and one guarded worker/no queue. Current native statics plus
the complete logical obstacle overlay form its source. Changed settings/source
hide old meshes, searches and routes before movement; regional builds cover the
complete changed-bounds union. Missing/unresolved source clears caches and cancels/
joins ready output, never substituting an empty map. Failed unchanged builds do
not restart endlessly. Reset/Drop cancels every worker before sequential joins,
clears all agent jobs/paths and releases owned native source geometry.

Native sync/poll runs before replay input, initial observation and logical time.
Session.resources waits for build readiness. Modern callbacks author edits, then
refresh runs again before steering/the shared solver. Legacy callbacks retain
their post-motor ordering. Active NPC goals reject manual drives at admission AND
commit; clear the goal for manual control. Selected player input owns its actor.
Standing admission requires exact character/speed and bilateral collision layers;
the authored mask selects source groups. Missing/mismatched owners suspend.

Rotating persistent searches share4096 operations,250000 endpoint operations,
4 endpoint admissions and64 steps/job/tick. Pair checks cap65536 and intent caps256
agents. These count outer operations, not native BVH instructions/wall time.
Steering feeds actual native ActorDrive, never pose edits. At most one waypoint
advances/tick. Goal/geometry changes invalidate; grounded stalls/unreachable goals
retry at repath_ticks. NoPath can later become Pending on a retry. Idle permits
manual driving. Physics keeps gravity/contact/non-overlap ownership.

Context exposes NavigationProfileStatus/AgentStatus/Stats, native ActorSnapshot,
borrowed grid points/path slices and next-tick Navigation events. Event cap1024
has a dropped counter. Snapshot reads native capsule position plus checked scene
motor state, rejects stale pose/shape, and permits only0.0001m parent recomposition
difference. No derived worker/mesh/search/path data enters saves.

Focused verifier37256 is terminal0 in
artifacts/phase-5/nav-runtime-2741e945f5004dc3bea0ffe6dc55e48c. All eight gates pass:
two ordinary callback/file-replay cases, five runtime/native motor cases, scene/
geometry/graph regressions, full physics and both strict lints. Actual assertions
cover wall detour/arrival, closing/opening logical blocker and stale-path hiding,
source loss/recovery, sealed-route NoPath, selected-player/missing-profile controls,
50 real moving non-overlapping native actors under counted budgets, all three
context authoring setters, next-tick events, admission/commit manual-drive guards,
350-tick file CPU record/replay with held input ignored and exact final SceneData,
serialized mid-route SceneData cold owner goal continuation and parented snapshots.

Failure lessons: native Capsule has no PartialEq; compare radius/segment values.
The unauthored physics-event fixture explicitly rejects navigation events. A1000-
rapid-tick probe initially ended while a real build was still pending; use a real
deadline/yield while building. The sealed-route probe stopped during its next
retry; observe the explicit NoPath result. General route controls use the required
8x6m region; the50-actor case retains16x14m. Failed logs remain saved. Checkpoint
mixed Windows bytes were normalized to UTF-8 without changing valid UTF-8 text.

Full13-command verifier8789 and raw51-case source/log/binary review are terminal0.
Acceptance: artifacts/phase-5/nav-runtime-final-83ab0c5410da42f59ce671d9bc772d28/acceptance.json.
533 exact product inputs; 232 retained test/application executables.
Workspace passed/ignored counts: default-debug:806/17; default-release:806/17; asset-debug:811/17; churn-debug:830/28; watch-debug:828/18; headless-debug:809/17; all-debug:841/81; all-release:841/81. Zero failures.
Format, both strict lints, eight CPU variants and both application builds pass.
No verifier is live. Guarded19-file local commit helper is prepared; its receipt
postcommit.json is written only after commit and exact source/binary/evidence
recheck. Read that receipt for accepted local identity. No full navigation/Phase5
exit is claimed. Cargo.lock adds only the local navigation dependency relationship.

Still required: GPU grid/path drawing and public facade render/complete-session/
asset-owner controls, actual hinged-door street/native exit and camera collision/
recovery/fade. CPU grid/path extraction is not drawing. SceneData cold owner is
not complete SessionState/game-factory/fresh-process acceptance. Then P6b before
P6a, spatial audio, measured P7 and P8 remain. Owner away: unattended only; desktop
control remains stopped. No clicks, remote writes or model serving. Goal ACTIVE.

## Persistent navigation profiles/goals: active continuation

This turn completed an authoritative obstacle milestone first: full13-gate matrix,
37-case raw evidence review and guarded local commit4265c91ca8b97f2a8a265fe7fb3b3337814fa77a.
Its postcommit receipt confirms clean worktree,526 inputs,232 executables and zero
failures: default debug/release792/17, asset797/17, churn816/28, watch814/18,
headless795/17, all debug/release827/81. No previous verifier remains live.

New in this continuation: NavSettings is shared by engine_scene and reexported
unchanged from engine_navigation. It adds strict serde and public validated
dimensions/settings errors, keeping kernel error conversion explicit. Positive
walk speed and sufficient connection reach now preflight before worker admission
rather than failing only after surface sampling. There are no new dependencies.

NavWorldDefinition and NavAgent are protected persistent scene5 components,
exported through engine. Profiles use explicit global slots0..3, at most four
world definitions, with duplicate ownership rejected; slots do not depend on
entity allocation or prefab ID remapping. Bounds/targets are world coordinates.
Agent records keep profile, optional feet goal, speed/arrival/separation/repath
parameters, at most256 intents. None means idle. Invalid finite ranges/capacities,
duplicate profiles and unknown fields reject without replacing existing records.
Game intent can outlive missing actors/profiles; runtime must report suspension
and withhold movement, never invent an actor/profile. Standing admission explicitly
checks enabled profile, exact character config, posture and configured walk speed.

GameplayContext adds checked set_nav_world/set_nav_agent/set_nav_obstacle methods,
delegating generation-safe protected Scene setters. These authoring methods
compile but have not yet received callback-flow acceptance. Meshes/paths/jobs/
worker IDs/tickets are excluded from persistence. This is saved intent, not live
runtime steering. Five new scene cases cover strict round-trip/protection, invalid
live/registered/load rollback, four profile slots/256-agent count caps, mismatch
admission and three prefab goal-override restores with stable global slots.

Focused verifier57123 is terminal0 at
artifacts/phase-5/nav-intent-a955c24ed15543c580572bd1655027a5. Ten scene navigation
cases,20 graph/provider/search/worker cases,12 native geometry cases, full physics
and both strict lints pass. An earlier guard used a substring search and matched
the legitimate repath_ticks setting as if it were a saved path. The corrected
guard checks exact JSON field names; failed evidence8fd73ff9fa754c68bf62c69e4cf5c316
is preserved. No engine behavior was changed to satisfy that assertion.

Full13-command verifier18263 and raw42-case source/log/binary review are
terminal0. Acceptance: artifacts/phase-5/nav-intent-final-f5d89c5adfdd4975bdedbc62d93b04d1/acceptance.json.
529 exact product inputs, 232 retained test/application executables.
Workspace passed/ignored counts: default-debug:797/17; default-release:797/17; asset-debug:802/17; churn-debug:821/28; watch-debug:819/18; headless-debug:800/17; all-debug:832/81; all-release:832/81. Zero failures.
Format, both strict lint gates, eight CPU variants and both application builds
pass. No verifier is live. Guarded14-file local commit helper is prepared;
postcommit.json is written only after commit and exact source/binary/evidence
recheck. Read that receipt for the accepted local identity before new work.
Runtime integration/live-agent/callback-flow acceptance remains explicitly false.

Next required integration is the ordinary gameplay loop, not another standalone
demo: own navigation in GameplayServices so reset drops/joins all old work; poll
current physics+complete obstacle overlay before callbacks; wait for build readiness
in record/replay before consuming input/time; use persistent profile/goal records
to admit and fairly advance real agent searches, steer native motors, separate and
repath. Configuration/geometry changes must hide old meshes and invalidate owned
paths/searches; unavailable capture must release them and join/cancel workers.
Never drive the selected player from NavAgent. Define explicit interaction with
manual actor drives and report profile/actor/posture mismatch rather than silently
using a different capsule. Need real50-actor counted-work, ordinary public callback,
closing-door/street, saved/cold-owner, replay and debug-grid/path controls. Existing
CPU kernels and authoring proof do not cover those requirements. Camera/P6b/P6a/
spatial audio/P7/P8 remain mandatory. Owner away; no desktop control/clicks or remote
writes. Full engine goal remains ACTIVE.

## Authored navigation obstacles: active unattended continuation

Prior turn made authoritative progress: committed/reviewed regional/search/worker
kernel as4eb4ea6b4d2a3d10106a560e301bf58ae16fd2ae. Its postcommit receipt and
clean HEAD were inspected on resume. No old verifier remains live. The earlier
services entry's pending-commit wording is historical; that commit is complete.

New NavObstacle is a protected persistent engine component exported by engine.
It declares center/positive half extents, enabled state and bilateral layers.
Game code authors a stable doorway/volume anchor and toggles enabled based on
door rules; solver-driven body poses are not automatically navigation sources.
Local boxes project all eight corners through the complete finite affine world
matrix to intentional world AABBs, including parent scale/rotation/shear. These
are navigation-only blocking volumes, not static-mesh proxies, physical bodies
or floor sources. Disabled intent remains persistable. MAX_NAV_OBSTACLES=2048;
live setter, registered replacement, scene load and prefab validation obey limits.
Invalid intrinsic values/non-affine or out-of-range derived world volumes reject.
Generic mutable component APIs cannot bypass the protected setter.

NavGeometrySnapshot::with_scene_obstacles replaces the complete logical overlay
under the source's existing collider cap and a counted capture budget. It retains
exact native geometry/shape ownership; logical boxes have value identity so fresh
allocations do not invalidate routes. Sorted identity includes native/logical role,
allowing one stable entity to own both. Repeated overlays never accumulate boxes.
Overlay tops never become sampled walkable floors. Disabled/filtered/removed
intent disappears and yields exact changed bounds for transactional updates.
Conservative native half extents cover both declared ends despite distant float
rounding. Native world colliders are unchanged by capture. Call after native sync
at the same committed owner step; current Runtime does not yet call this service.

Focused final verifier58729 is terminal0 at
artifacts/phase-5/nav-obstacles-638299afe8d44baaaeb0e32835237b3d. Five scene cases,
twenty navigation cases and twelve native navigation cases pass with full physics
and both strict lints. Tests include protected byte/document round-trip, invalid
live/registered edits, capacity/load rejection, three prefab restores with stable
override IDs/world bounds, parent transform projection, value-stable/no-floor
overlays, same-entity native/logical roles, layers/work/caps/distant bounds and
closed/open volume rerouting while a dynamic door moves by0.00001m/radians. The
door case persists authored intent through SceneData; it is not a runtime street,
actual hinge/game-interaction or cold-process complete session certificate.

Full13-gate verifier99306 and raw37-case source/log/binary review are terminal0.
Acceptance: artifacts/phase-5/nav-obstacles-final-ef61bda4ca874943a70ba24261492a0d/acceptance.json.
526 product inputs and 232 retained test/application executables.
Workspace passed/ignored counts: default-debug:792/17; default-release:792/17; asset-debug:797/17; churn-debug:816/28; watch-debug:814/18; headless-debug:795/17; all-debug:827/81; all-release:827/81. Zero failures.
Format, both strict lints, all eight CPU variants and both application builds
pass. No verifier is live. A guarded15-file local commit follows; its exact
identity is authoritative only in the postcommit.json receipt written afterward.
This does not certify runtime obstacle integration or live agents.

Next: guarded local commit of this reviewed slice, then wire persistent navigation configuration,
goals and owner-scoped build/search/agent state into the ordinary gameplay path.
GameplayServices already resets on session changes; reuse that ownership rather
than introducing a second desktop/runtime path. Replay must wait for authoritative
build readiness without consuming logical input, and unavailable source must
release meshes/searches/paths. Fifty search jobs are not50 live actors. Agent
steering/separation/repath, debug grid/paths, public context commands/events,
integrated closing-door/street/session tests and all remaining phases stay required.
Owner is away; unattended CPU/offscreen work only. No desktop control, owner clicks
or remote writes. Full goal remains ACTIVE.

## Navigation regional/search/worker kernel: current continuation

Entry15613fc2f2f273a65c133e0253d232c540dfc6bc. Focused verifier90085 is
terminal; its process handle expired, but all five authoritative results/log
hashes were inspected in nav-kernel-e8a0e78451654afcbd35355971dfb735. Nineteen
navigation tests, ten native geometry cases, the complete physics suite and both
strict workspace/all-target lints pass. Subsequent source changes only clarify
the module scope and mandatory worker polling contract.

The new NavProvider kernel supports transactional update_region. Exact old/new
shape bounds must all fit the supplied region; changed filter, incomplete
coverage, capacity/native errors and work exhaustion preserve the original mesh
and path identity. Only radius-padded affected columns resample their surfaces;
connectivity is recomputed globally against actual new native geometry, not
claimed to be a fully local edge update. Unchanged-source updates retain identity.

NavSearch retains the heap, edge cursor, sparse64-record pages, scores and
reconstruction/reversal across frame budgets. Initial headers, heap pops, edges,
reconstruction and reversal consume counted work. Endpoint native checks are
separate admission work. Fifty real persistent jobs finish under rotating small
quanta and a shared128-operation frame budget; this is not50 moving NavAgents or
a frame-time/memory target certification. The synchronous API uses the same
algorithm and still returns explicit exhaustion rather than a partial route.

NavBuildWorker admits one real thread and no unbounded queue. It validates owner,
settings and geometry even when output finished before a change. Call poll with
authoritative current state before gameplay use, or poll_unavailable when the
collision source cannot be captured. Missing source is not an empty map: cached
navigation is released, pending work cancelled and ready stale results joined
and discarded. Same-owner stale meshes remain private regional rebuild bases.
Owner reset drops them. Shutdown/Drop cancel and join; no thread is detached.
Cancellation is cooperative at charged boundaries; native BVH setup/query internals
are bounded by existing capacities but not instruction-counted or wall-clock limited.

Full13-command verifier91020 is terminal0. The raw evidence review requires
all29 native/navigation cases in every CPU variant and verifies input/log/binary
hashes. Acceptance: artifacts/phase-5/nav-services-final-ea77a4ac37124783b6fe99e47760a3e2/acceptance.json.
Scope: 522 product inputs; 232 retained test/application
executables. Counts: default-debug:784 passed/17 ignored; default-release:784 passed/17 ignored; asset-debug:789 passed/17 ignored; churn-debug:808 passed/28 ignored; watch-debug:806 passed/18 ignored; headless-debug:787 passed/17 ignored; all-debug:819 passed/81 ignored; all-release:819 passed/81 ignored. Zero failures.
Format, both strict lint gates, all eight CPU variants and both workspace builds
pass. The guarded local commit helper is prepared; postcommit.json will be
written only after its exact14-file commit and source/binary/evidence recheck.
No verifier is live. Full runtime/agent integration remains explicitly false.

Next: guarded local commit of this reviewed core slice, then explicit authored obstacle
volumes and runtime owner/agent integration. Dynamic hinged bodies remain
excluded from the static bake; do not invalidate background work continuously
using their solver-jittering poses. The planned obstacle contract must make
closed/open doorway blocking intentional and preserve actual native static mesh
geometry. Still required: protected scene/config/goals, bounded live-agent
steering/separation/repath, public GameplayContext commands/events/debug paths,
closing-door/street/save acceptance, camera obstruction/recovery/fade, P6b then
P6a, spatial audio, measured P7 and P8. No scene/session format or gameplay
navigation facade is introduced by this core slice.

Owner is away approximately12 hours. Continue unattended CPU/offscreen work;
do not request clicks or resume desktop control after the prior Escape stop.
Historical native and save/load passes remain preserved in their source scopes.
The complete goal stays ACTIVE; no remote writes, workflows, spend or deploys.

## Layered static navigation kernel: verified scoped milestone

Entry3ed677675ba2a5496e09a3aa1c88afab7c733a91. Full13-command kernel matrix40789,
independent raw review and both-profile standalone worker client77548 are terminal0.
Proof: `artifacts/phase-5/nav-kernel-final-30611654109b4b1f91da297138fa4699/acceptance.json`,
`worker-probe.json` and `postcommit.json` (written only after guarded local commit).
The source boundary is516 product inputs;234 test/application/probe executables
are hashed. Default debug/release770 passed/17 ignored, asset775/17, churn794/28,
watch792/18, headless773/17, all debug/release805/81, zero failures. Format, both
strict workspace/all-target lints and both application builds pass. Eight native
geometry/snapshot cases and seven graph/path cases run in every CPU variant.

A standalone public client in ignored artifacts built the actual LayeredNavMesh
on a thread after dropping source scene/world, returned it to the owner and found
a route in both profiles. The client registry dependencies are an exact subset of
the pinned workspace lock; product inputs and all pre-existing proof binaries
remain unchanged. This proves worker graph ownership/mobility; it does NOT prove
runtime asynchronous stale-result publication or any live NavAgent behavior.

The implementation is a real static source/grid/connection/A*/smoothing kernel.
Full NavProvider/update_region, dynamic obstacles, incremental runtime searches,
agent steering/separation/repath scheduling, persistent targets, public gameplay
services/debug visuals and the integrated closing-door/street path remain required.
The full engine goal is ACTIVE. No desktop control or remote writes occurred.

Next: transactional region resampling with complete changed-geometry coverage,
then lifecycle/settings/geometry-scoped worker publication and agent services.
Keep existing kernel limits, exact source ownership and directed endpoint guards.

## Selected player actor and v3 session: verified milestone

Entry4cd906c00a9e4f00610b0750d2c4705cb9ed28b5. Owned full matrix44190 and
chained raw review are terminal0. Proof:
`artifacts/phase-5/player-actors-final-5bf6664f7a8e446bba8dcf81f2b482ca/acceptance.json`
and its `postcommit.json` (written only after a successful guarded local commit).
The matrix freezes511 product inputs,231 retained test/application executables,
29 commands and531 hashed evidence files. Default debug/release755 passed/17
ignored; asset760/17, churn779/28, watch777/18, headless758/17; all debug/release
790/81, zero failures. Both strict workspace/all-target lints and application
builds pass. GPU44 invocations,21 distinct cases/profile. No verifier is live.

Three native selected-player cases and five ordinary-loop controls pass, plus
strict session migration/candidate validation. Eight reviewed public subcases
cover both-profile airborne complete saves/cold owners, actual camera pixels,
360-tick six-pair rendered input/camera replay and loose/packed collision-only
mesh preparation. Callback player pose/stance matches real actor state. Trigger
counts are exactly2 enter/2 exit. Saved binding/config/pose/motor match scene
identity and invalid candidates reject. Complete snapshot and decoded diagnostic/
actual-camera pixels remain exact. The mesh idle guard permits only0.00001m of
contact drift, distinct from held-input displacement. No cross-process player-save,
future exact contact warm-start trajectory, native avatar, minimum-PC or complete
engine acceptance is claimed.

The first raw review referred to the old v1/v2-only migration test name. It was
corrected to the new stricter v1/v2-to-v3 test; the full chained review then passed
with all state, image and event assertions retained. Historical failures and
prior source-bound passes below retain their own scopes. Desktop control remains
stopped after owner Escape; continue unattended code/offscreen work.

Next: navigation geometry snapshots and the full layered2.5D provider contract,
then dynamic obstacles/agents, camera recovery and the integrated street. P6b
animation/avatar precedes P6a lighting; spatial audio, P7 performance and P8 tools
remain required. No remote write is authorized by this local milestone.

## Prior NPC actor milestone (historical entry)

Entry: `ab925a489f5d0f7d3b52fe4acd9899e6a0b9f7e9`, clean verified event milestone.
Previous goal turn made progress: recorded the terminal HUD-copy assertion failure
and exact next action. This continuation corrected that expectation, completed the
fresh matrix and reviewed raw evidence. Owned session92948 is terminal0; no verifier
is live. The accepted local identity is in the following proof postcommit receipt.

Outcome: game and navigation code drive generation-checked player/NPC capsules
through one real physics world, retain the tested P2 movement behavior, collide
with other actors, receive trigger events and optionally push props. Complete
snapshots retain authoritative actor posture/motion, not held movement requests.
The modern actor player is integrated explicitly while legacy trajectories stay
compatible until the new path passes its own controls.

Reuse the existing validated CharacterConfig/PlayerStance as scene-authoring
types, re-exported at their existing public physics/runtime paths. This avoids
duplicated configuration and a scene-to-physics dependency cycle. Actor intent
and motor state are protected persistent scene components with stable identity;
native ownership/status and request queues remain private. Guard invalid edits,
world bounds, incompatible body/capsule/posture and unavailable endpoints.

- [x] Shared CharacterConfig/PlayerStance now originate in engine_scene and
  retain existing public physics/runtime paths. Backend capsule helpers remain
  private; two configuration tests moved with the implementation, not deleted.
  No dependency/manifest change.
- [x] Protected ActorDefinition/ActorMotorState intent, checked live attachment
  and motor state,256-actor live/codec budget, orphan/config guards, dirty
  notification and stable-reference save roundtrip are implemented. Attachment
  needs an explicit upright unit-scale position-kinematic matching capsule.
  Later incompatible body edits retain intent for explicit native suspension;
  actor removal releases controller state while retaining authored body/shape.
- [x] Atomic ActorMotorFrame/body publication preflights the entire prospective
  hierarchy before changing any pose/capsule/posture/motion. Two-actor rejection
  leaves the whole document exact. Scene v5 persists stable intent, not handles.
  Seven actor cases pass with all151 Scene unit cases plus the compile-fail doc
  test; all87 physics cases pass with1 explicit scale-test ignore. Default strict
  workspace/all-target lint passes. Owned session70650 is terminal0; evidence
  actor-authoring-f8e86c2940ac4c38a7d7279ac004a52a. First compile only needed
  SceneError-to-string conversion; failed evidence is preserved.
- [x] Six source-frozen foundation gates and raw review pass; owned session66136
  is terminal0. Evidence actor-foundation-dc1a735ddd3b4e9abec606f83f6245e6/acceptance.json:
  504 inputs,61 test executables,84 hashed files. Default CPU733/17 and all CPU
  768/76 (passed/ignored), strict all-feature lint, four existing public event/
  joint GPU save/replay cases. Saved/cold bytes and decoded PNG pairs match.
  Native actor movement/player support/release-profile acceptance are NOT RUN.
  This working slice remains uncommitted until actor integration.
- [x] Native shared-world NPC motors and real Active/Suspended status now prepare
  in persistent-ID order, exclude self/sensors, reserve actor destinations privately
  and restore native start poses before one solver step. Drives consume once.
  Configured direct prop impulses are opt-in, mass-weighted and budgeted per step.
  Global frame rejection restores original capsule/motor/pose; unchanged motion
  retains its native capsule. The Legacy/player controller factory is shared.
- [x] Twelve native actor cases and the full99-case physics suite pass. Cases
  include50 actual capsules (all1225 pairs checked each tick), NPC four-step
  ascent/landing with matched P2 trajectory, stance/headroom, jump/idle input,
  identity/mode lifecycle, actual sensor enter/exit, bounded pushing, exact cold
  airborne continuation and held-drive omission, rejected global publication,
  retained capsule ownership, authored pose/yaw, and actor teleport motor reset.
- [x] Public request_actor_drive/ActorDriven callbacks preserve entry queries and
  match single/batched fixed steps. Scalar validation precedes admission; commit
  synchronizes/checks actual native ownership. New Outcome matches are updated.
- [x] Both-profile public NPC save and360-tick GPU replay pass. Tick67 captures
  an airborne Standing motor with vertical velocity4.333332; whole snapshot and
  decoded pixels restore exactly in same/cold owners. Cold owner continues210
  steps with no duplicate enters, real capsule rays, drives and posture changes.
  Source actor-scoped7-command run: actors-public-f913d3424aa24422a4b357313678e125,
  owned session68482 terminal0. This precedes the following small copy edit.
- [x] Native collision-check hints shortened after actual300px HUD ellipsis was
  observed. Copy-only; new native visual check deferred after owner Escape.
- [x] Source-frozen27-gate NPC matrix and independent chained raw-evidence review
  pass. Evidence: `artifacts/phase-5/npc-actors-final-e1257698010845b98d9cd7f8ee47deea/acceptance.json`
  and `postcommit.json` (written only after successful local commit). Source inputs508,
  test/application executables231, hashed evidence files302. Format, default/all
  strict workspace/all-target lint, eight CPU variants and both application builds
  pass. Default debug/release746 passed/17 ignored; asset751/17, churn770/28,
  watch768/18, headless749/17; all debug/release781/78, zero failures.
  GPU38 invocations,18 distinct cases/profile. Review checks complete airborne
  actor snapshot/cold-owner state, actual capsule queries, four decoded PNG pairs
  for each360-tick actor replay, event histories and prior joint/body/mesh controls.
  Presentation expects the shortened rejection message while unchanged-scene,
  query and exact-pixel guards remain. Earlier failure is retained below.
- [x] Selected player actor, camera/sprint/input adapter and coherent v3 saved binding.
  Exact scope and representative matched P2 controls are in the latest proof above.
- [x] NPC 50-motor non-overlap, stairs, stale/reused identity, rejected edits,
  matched P2 stairs/posture, public GPU/save/replay and feature/profile verification.
  Full selected-player P2 trajectories remain in the preceding pending item.

Desktop control is stopped after owner Escape. Continue code and offscreen checks
without manual launchers; defer work requiring owner input or fresh authorization.

NPC services have final source-bound kernel/public and feature/profile evidence.
The local commit receipt binds the accepted identity; no remote write is authorized
by this milestone. Player actor services are not yet certified. Navigation,
camera recovery and integrated street work remain after this contract.

Next native integration constraints:
- Reuse one native world and existing authored kinematic capsule handles. Resolve
  EntityRefs at admission/commit, consume each bounded drive request once, and
  prepare motors in persistent-ID order before the shared dynamics step.
- Reuse the P2 gravity/jump/stance/step/slope/headroom math. Actor query filters
  exclude their own collider and sensors and apply bilateral layers. Prepare all
  authoritative actor poses/capsules/motor states through ActorMotorFrame plus
  BodyFrame publication; rejected global frames restore native temporary shapes
  and retain prior scene motor state. No partially published posture.
- Multiple actor requests must account for previously prepared actor occupancy
  without leaking temporary query poses into game callbacks or the native solver.
  Test50 approaching capsules and actual dynamic-prop impulse limits.
- Add explicit native Active/Suspended status for retained incompatible intent;
  do not mistake authoring persistence or successful queue admission for movement.
- The modern player adapter must share camera/sprint/input planning and run its
  motor exactly once. Keep the legacy path until matched trajectories pass. A
  selected player actor needs stable persisted binding and candidate coherence
  checks across scene/game/camera/physics before load publication. Extend typed
  session migration explicitly if that authoritative field requires a new version.
- New sessions drop unsaved held drive requests; rejected loads keep the active
  owner. Actor posture/vertical state, actual body pose and contact history persist.
  NPC movement/save/replay now has focused evidence above. Player triggers and
  complete player/source-lifecycle acceptance remain NOT RUN.

## Committed-build native collision UI: verified

Owner explicitly authorized idle-PC checks. Release owned session33023 and debug
session24057 both exited0, with5 requests/receipts,2 rejected primitive selections,
2 real cooked-mesh publications and1 original restoration each. Native HUD pending,
rejection and recovery were observed through targeted Computer Use, with JPEG
acceptance evidence. Original ray distance8.75; installed source distance8.22875595;
rejected edits retain the exact working query distance. Source/collision fixture
hashes and accepted committed executable hashes are checked. Proof:
artifacts/phase-5/mesh-native-committed-7d01aebe916442e492556aa26f10d3e9/acceptance.json.

This certifies event commit ab925a489f5d0f7d3b52fe4acd9899e6a0b9f7e9, not newer actor
WIP. Baseline binding uses its observed exact-source/binary postcommit receipt;
Git blob/checkout filtering cannot recreate prior mixed LF/CRLF working bytes.
Current504-input WIP was separately frozen and unchanged for both windows.
Earlier default-access launch failed to initialize app data; a normal-access
capture attempt timed out before input and its owned child was terminated by the
watchdog. A fresh shorter retry succeeded after selecting/activating the actual
returned UBE window. No guessed handles, custom input protocol or focus bypass.
The first rejected key guard was reobserved before retry. No test process remains.

Follow-ups: the300px example panel ellipsizes long hints/error summaries; shorten
that copy. The large mesh intersects the legacy player's starting area beyond
bounded depenetration; warning/retained pose observed. Locomotion through this
fixture and complete P5 native acceptance are not certified. Actor/native street
checks remain. No physical audio, model serving, remote write or spending.

## Collision/trigger/contact-force events: verified

Entry: `500eea146b42f2f31079dafaaa5f02671d8d44bd`, clean verified joints.
Previous turn made authoritative progress: joint implementation and 23 passing
gates committed with source/binary/evidence hashes and a clean-worktree receipt.

Contract: derive real solver collision/overlap transitions, stable canonical
persistent endpoint order, checked optional force threshold, bounded history and
queued output. Preserve deleted endpoint references and distinguish sensor-mode
changes. Expose restorable intent/history without native handles, then wire
next-tick game delivery and transactional complete saves. Acceptance requires
native crossing/no-repeat/exit, filtering, despawn/slot reuse, teleport/mode edits,
invalid configuration/history rejection, cold restoration without duplicate enter,
real force threshold tests and integrated game save/replay. Existing player
controller has no entity collider; actor-backed trigger delivery follows actor work.

- [x] Six real-native event cases pass: discrete static sensor crossing/no repeats,
  despawn/slot identity, sensor/filter/body-mode transitions, retained pending/cold
  history and invalid-state rejection, actual force thresholds/teleport exit and
  explicit dense-pair capacity failure without partial history publication.
- [x] Ordinary public callbacks pass single/batched fixed updates with receipts,
  next-tick enter/exit then game update in exact order. Configuration is staged;
  callback query ownership remains read-only.
- [x] Session v2 captures pending events/history/configuration and restores them
  through provisional mesh-physics replacement. Explicit v1 migration and v2
  missing/invalid history guards pass. Scene v5, save framing v1 and game-owned
  payload versions remain independent. Native persistence helper expects v2.
- [x] Debug public complete save/same-owner/cold-owner and rendered 360-tick
  replay pass. Saved whole bytes and pixels match; subsequent callbacks assert
  exact enter/exit counts without duplicate enters. Real falling-body contact and
  positive force reports are required. Proof:
  artifacts/phase-5/events-public-first-6e24d7fbad8c4f17be6a49f9bbd5f612.
- [x] First final matrix session57246 is terminal exit1. Format/default/all lint,
  default debug/release, asset/churn/watch/headless CPU configurations passed.
  All-features exposed a genuine mesh ownership race (7 native builds, expected6):
  artifacts/phase-5/event-final-aa2ba04155c0436191fbee2ae65d8b8c.
  A fast worker could complete several unbound variants during one owner pass;
  source LRU eviction dropped their last strong owner before entity publication.
- [x] Deterministic real-worker red regression confirms startup starvation with
  delivery forced between entity visits:
  event-mesh-guard-red-53351074e6e8488bbbe81fa5773c3f27. Its earlier constructor
  compile error is preserved separately. Fix collects completion once per refresh,
  pinning its real native geometry throughout the entire owner pass. Test-only
  scheduling waits for genuine work; no result or geometry is fabricated.
  Both natural and forced schedules retain6 exact shapes/builds and clear tozero.
  Strict all-feature lint and7 worker cases pass in
  event-mesh-guard-green-69089843401349cd9de42dbf4ac72e6f; owned session37725 is
  terminal exit0. Revision-race and canceled-worker controls also remain passing.
- [x] Corrected-mesh 25-command matrix session62892 is terminal exit0. Independent
  raw review passes, proof event-final-54ad42f2d64d43b6bd572dec008a59d9/acceptance.json:
  501 inputs,231 test/application executables,217 hashed files,34 GPU invocations
  (16 distinct cases/profile; presentation repeated separately). Default725/17,
  asset730/17, churn749/28, watch747/18, headless728/17, all debug/release760/76
  (passed/ignored). Both builds and strict lint pass. This precedes the strict
  decoder correction below and is not a certificate for the newer source.
- [x] Final compatibility audit reproduced a real migration regression: using a
  JSON Value intermediary silently accepted duplicate session seed fields.
  Red proof event-session-guard-red-d93976a8ecf24212a36a350da2cc939c; owned
  session82984 terminal1. Direct typed SessionWire decoding restores duplicate
  rejection in clock/view/event history while preserving explicit v1 migration,
  required v2 state and rejection of explicit null. No JSON dependency added.
  Default strict lint and7 save cases pass in
  event-session-guard-green-e4e44432ffb4448cbd29efa963a134b4; session50237 terminal0.
- [x] Final strict-source matrix session50678 is terminal exit0; independent
  event-review.py also exits0. No verifier remains live. Proof:
  artifacts/phase-5/event-final-70eac16c66d74ce3a4f9f0d2c3b5bf24/acceptance.json.
  All501 inputs,231 retained test/application executables and219 linked evidence
  files are hash-checked. Format/default/all strict lint and both builds pass.
  Default debug/release726/17, asset731/17, churn750/28, watch748/18, headless729/17,
  all-feature debug/release761/76 each (passed/ignored); zero failures.
  Both profiles pass2 event save/replay cases plus joint/body/command/mesh controls:
  34 GPU invocations,16 distinct cases/profile (presentation repeated separately).
  Raw review checks360 event ticks, exact enter/exit counts, real contact/forces/
  queries, saved/cold whole bytes, pending/history/config encoding, four decoded
  PNG pairs/profile and retained geometry counts. Earlier representative event
  render inspected: moving/trigger cubes and resting prop above the floor.
- [x] Local milestone commit and clean-tree source/binary/evidence receipt are
  recorded in the proof folder's postcommit.json. No remote write or workflow
  operation. Actor work starts from that committed boundary.

Preserved failures: first runtime compile required the real public registry
constructor and staging configuration through services rather than mutating the
read-only callback physics view. Broad runtime first attempt passed186 but the
native junction fixture lacked normal Windows access; its guard was retained.
Focused rerun has normal Windows access. Strict lint first caught an unnecessary
test return binding; corrected without assertion changes. All evidence remains
under events-integration/events-public-first artifacts. Documentation edit first
hit Windows default text encoding; UTF-8 retry succeeded without source changes.

No desktop test windows/input/audio/model/remote/spending work started. Native HUD
idle question remains pending. These events currently cover scene bodies/colliders,
not the legacy non-entity character; actor integration is still required. Sensor
crossings are discrete, not swept. Pair/output capacity errors retain previous
history but do not roll back a completed solver step. Further integrated street,
native lifecycle/performance and later-phase work remains. Full goal ACTIVE.

## Persistent fixed/hinge joints: verified

Entry:84c83534fcc02e5686126a024e3f62ae767bbb25, clean body-command milestone.
Previous goal turn made progress: public body services, eight native cases,
ordinary callback/batch/interpolation control, exact GPU replay and21 passing
workspace/profile/feature gates committed with matching source/binary receipts.

Current slice adds protected persistent engine.joint.v1 intent on separate joint
entities: two stable EntityRefs, checked body-local metre frames/quaternions,
fixed or hinge kind, angular limits, force-based motor gains/target/torque and
connected-body contact policy. Anchors are independent of visual node scale;
hinge axis is frame X. Explicit rigid-body endpoints and at least one Dynamic
body are required for a live edit. Scalar/reference/frame errors preserve the
prior definition. Imported/saved intent can survive unavailable endpoints;
native status is explicitly Suspended and cannot retarget a recycled slot.
Scene v5's strict registered-component format persists it without a new wire
version; older registries reject the unknown type instead of discarding it.

Explicit Static bodies now own fixed native bodies; implicit static collision
remains unchanged. Fixed bodies are excluded from moving-body counts and solver
frame publication. Native joints use sorted persistent owner order, retain
unchanged constraints/warm state, and rebuild on real intent/body-handle changes.
Static cooked geometry's baked rotation is adjusted so frames remain in the
public scene-body orientation. Joint status/stats and checked context setters
are exported through the public engine facade. Joint definitions are bounded4096.

- [x] Three Scene joint cases pass: protected storage and exact reference/data
  roundtrip, rejected edits, saved missing-target intent and descriptor guards.
- [x] Four real-native joint cases pass: fixed restraint/native reuse, motor
  reaches0.6 rad, both limits resist impulses, endpoint removal/slot reuse,
  mode suspension/recovery, component removal and fresh-world reconstruction.
  Exec59459 is terminal exit1 (test-only borrow conflict); corrected exec and
  proof artifacts/phase-5/joint-native-ffbe438bf8ca4b6181d121a552b69118 pass.
- [x] Public complete saved-session/cold-owner and360-tick rendered mechanical
  replay checks pass. Exec40144 terminal exit1 first hit a fixture's per-object
  draw-call expectation; the renderer batches these shared-model instances.
  Correction verifies exactly36 submitted triangles and records draw/geometry
  counts, preserving the three-object requirement. Failed output:
  artifacts/phase-5/joint-public-first-608f2908a65f46a99be6ea0c138c1ccb.
  Corrected exec79768 terminal exit0, both cases pass under
  artifacts/phase-5/joint-public-first-9975e7067492497189df0bfa8956868c.
  Tests cover invalid edit preservation, hinge/fixed/hinge transitions, opposite
  motor targets, real queries/active counts, exact restored snapshot/pixels and
  four exact recorded/replayed PNG pairs. No claim of serialized solver contact
  caches or exact cold-contact future trajectories.

- [x] Reproduced two guard failures before fixing them:
  artifacts/phase-5/joint-guard-red-2ccc8f5792e746858ae64aa2231c00d8.
  Registered joint replacement omitted physics dirty notification; the mode
  transition also revived an old force as0.20000002 velocity. Registered apply
  now preflights the joint budget and marks both replacement/removal dirty;
  native mode changes clear force/torque. Four Scene and19 dynamics cases pass
  in joint-guard-green-14764b6c30134d8baf7e31ecead218c6; exec23721 terminal0.
- [x] Seven native joint cases now also cover moving kinematic anchors, static
  anchor teleport and rotated cooked static geometry with public-frame meaning.
  All pass in joint-extra-a44b827ac1a04268ba2b9c021747a2dd. A moving-body index
  keeps explicit static bodies out of solver publication/force loops.
- [x] Final23-command verification session86545 is terminal exit0; no verifier
  remains live. Proof:
  artifacts/phase-5/joint-final-5a69802af2b544a2bfe7ef66ee724aa0/acceptance.json.
  Its postcommit receipt records the local commit and clean worktree. All497
  source inputs and231 retained test/application executables match. An earlier
  matrix stopped at strict collapsible-if lint; correction preserved behavior.
  Formatting/default/all-feature strict lint pass. Default debug/release716/17,
  asset720/17, churn740/28, watch738/18, headless719/17, all-feature debug/release
  750/74 each (passed/ignored); zero failures.
- [x] Both profiles pass joint save/replay, existing body dynamics/commands,
  mesh and presentation controls.30 GPU invocations,14 distinct cases per profile;
  separate presentation invocation repeats its mesh-filter case. Both workspace
  builds pass. Raw review hashes135 linked files and validates complete saved/
  restored/cold bytes, three-object geometry counts, decoded exact images,
  endpoint encoding, motor/limit traces, hinge/fixed/hinge phases, rejected edit
  flags, native active counts and real queries. Representative earlier joint
  render inspected: textured moving cube/anchor above floor.

Guide/plan/migration notes describe authoring/activation, body-local metre frames,
explicit static endpoints, limits/motors, contacts and suspended intent. Native
HUD runner is refreshed to this passing receipt; idle question remains pending,
with no windows/input opened. Native HUD, cross-process joint restoration and
exact cold solver warm-start future trajectories are not claimed.

Next: collision/trigger/contact-force delivery and lifecycle with stable ordering
and deleted-target semantics, then actors/navigation/camera/street. Native HUD
checks when idle. Later phases and fresh full native acceptance remain required.
Full goal ACTIVE/incomplete; no remote write/audio/model/spend changes.

## Public body command services: verified

Entry:6a4b10ae2ef4a715c82efff2508b4865c7300efc, clean verified public collider UI
example; its native HUD checks remain NOT RUN and the idle question is pending.
Previous goal turn made progress: shipped example, two GPU cases, existing
command/unit controls and both application builds locally committed/reconciled.

Current slice implements BodyCommand impulses/forces (optional world-space
application points), torque impulses/torques, velocity, teleport, sleep and wake.
No backend handles are exposed. Commands validate finite/bounded inputs, stage
only the targeted native body, preflight actual mass/inertia-derived motion and
use existing transactional scene publication. One-step force/torque accumulators
clear after a real solver step; sustained force intent belongs in game state.
Teleports retain world scale, validate quaternion/parent/TRS, support static and
position-kinematic collision, optionally reset motion and mark interpolation
discontinuities for the whole affected subtree. Other operations require Dynamic.

Runtime request_body_command shares the existing bounded session queue and emits
BodyChanged on next-tick completion. It keeps callback-entry queries unchanged.
Numeric invalid input rejects before admission; stale/unsupported/overflow cases
report commit errors. Exhaustive consumer matches need the new outcome arm.
Camera correction propagates any native depenetration from command publication.

- [x] Eight focused real-native kernel cases pass in debug, including off-center
  angular response, one-step accumulated forces, exact12-step continuation in a
  fresh world from persisted motion, sleep/wake, static/kinematic teleport, real
  new query bounds, marked descendants, numeric/mass-scaled overflow, unrepresentable
  parent transforms and stale handles. Failed fixtures/compile logs preserved.
- [x] Ordinary EngineApplication integration passes: actual callbacks/commands/
  solver/next-tick receipts, unchanged in-callback scene/query geometry, identical
  eight fixed steps when batched1/2/4, rejected native overflow and teleport render
  interpolation without a GPU claim. Exec44889 terminal exit0.
- [x] First public-facade production-GPU60-tick command record/replay passes;
  exec40235 is terminal exit0. Output:
  artifacts/phase-5/body-command-public-first-66e3bc0b0c664cf682b2db573c54a001.
  It exercises ten commands including one expected native rejection, real
  query/motion observations and four exact screenshot pairs. Representative
  teleport image inspected: the real textured cube is visible above the floor.
- [x] Final21-command verification session38571 is terminal exit0; no verifier
  remains live. Proof:
  artifacts/phase-5/body-command-final-fadb840eb47343ca9d940ebe7efac2e3/acceptance.json.
  Its postcommit receipt records the resulting local commit and clean worktree.
  All492 source inputs and231 retained test/application executables match.
  Formatting and default/all-feature strict workspace lint pass. Both default
  profiles pass705 cases/17 ignored. Asset debug709/17, churn729/28, watch727/18,
  headless708/17, all-feature debug/release739/72 each; zero failures throughout.
- [x] Both profiles pass three public dynamics cases, two command cases, seven
  mesh cases (including the presentation example) and its separate targeted
  presentation control.26 GPU invocations,12 distinct cases per profile; the
  separate presentation invocation repeats an existing mesh-filter case rather
  than adding unique coverage. Both full workspace builds pass.
- [x] Independent raw review hashes55 new-case/log files. It verifies both60-tick
  public traces, actual linear/angular response, one-step force/sleep/wake,
  rejected overflow, preserved teleport position, next-tick receipt sequence and
  eight decoded exact screenshot pairs. Previously verified mesh/dynamics cases
  are current source-bound regression controls, not new native HUD acceptance.
  No joint/contact-event or new complete game-save-schema certification claimed.

Preserved corrections: first compile found private Scene TRS helper use and one
negative literal spacing error; replaced it with local checked decomposition,
without broadening Scene visibility. A parent fixture attempted an already
forbidden dynamic arrangement; valid dynamic coordinate-bound and static shear
fixtures now exercise the intended rejection. Eight kernel cases pass. Runtime
compile identified an old exhaustive outcome match; it now explicitly rejects
unexpected BodyChanged in its existing spawn/despawn probe.

Guide, plan and migration notes now describe BodyChanged, supported body modes,
limits, world-space inputs, one-step unsaved force intent and interpolation.
The native HUD runner now targets this passing build/source receipt, with exact
application/fixture hash checks; it has not opened a window or sent keys. Its
async idle question remains pending. Do not infer approval from elapsed time.

Next: fixed/hinge joints with persistent references, limits/motor and their
ownership/save/reload guards; then collision/trigger/contact-force events,
actors/navigation/camera and integrated street. Native HUD checks when idle and
fresh full native acceptance remain required. Full goal ACTIVE/incomplete;
later phases remain required. No desktop/audio/model/remote/spend changes.

## Public collision-command example: GPU verified; native presentation pending

Entry:dc0226c624876a8ad1ed6d6998ef582e7f73ab47, clean repeated large-lifetime
milestone. Previous goal turn made progress: eight larger cycles, ten GPU
lifecycle controls and worker controls verified/committed with matching receipts.

New public-facade `mesh_commands::MeshCommandExample` and `--mesh-commands` CLI
demonstrate pending, successful, rejected and recovered collider updates. T/B/R
use ordinary action mapping; one current command is correlated to its real event.
Working collision remains identified while private geometry prepares; rejected
geometry retains that binding. Requests are blocked while one result is pending;
held keys cannot duplicate work. Optional stderr observations never inject input.
No new core engine API, dependencies/manifests/workflows or device changes.

New packed-source GameHost acceptance runs the shipped example behind an
observing delegate. It checks actual public requests/events, HUD model lines,
query distance8.75 before/8.5 after, exact pending/rejected/reset scene documents,
unchanged production GPU scene pixels, held input, successful retry and zero
managed shutdown. It does not claim headless captures include native HUD pixels.
Initial compile corrected external handling of non-exhaustive GameEvent. First
fixture failed before host creation because its user-data base was absent;
creating the owned directory fixed it without changing engine/assertions.
Both failed logs remain under
artifacts/phase-5/mesh-presentation-check-ca2a1fe6d6e6477ca951d7dbf6898319
and mesh-presentation-first-9a577c4af3204d94a50d276475ab27c8.
Corrected first GPU run passed1 case:
artifacts/phase-5/mesh-presentation-first-1b8da593af5f47558bd0caeea261de52/1.log.
Native CUA read-only list_windows succeeded; no app input/windows opened yet.

- [x] Final session81568 is terminal exit0; no verifier live. Formatting, strict
  persistence all-target lint, both-profile example checks, both prior command
  controls, six unit cases per profile and both native executable builds pass.
 29 unrelated ignored cases remain ignored in the unit commands; no broad pass
  is inferred. Ten commands total.
- [x] Raw review of five observed stages per profile confirms HUD strings and
  request/receipt counts, preserved active geometry on error, old/new query
  distances and recovery.488 source inputs/six test/application executables match;
  34 linked files hashed. Proof:
  artifacts/phase-5/mesh-presentation-final-8d10eaba36bd416e8ecc03f444b50447/acceptance.json.
  Its postcommit receipt records the resulting local commit and clean worktree.
- [x] An isolated native fixture copies the previously verified524,288-triangle
  cooked model plus ordinary visible GLB/metadata, preserving hash provenance:
  artifacts/phase-5/mesh-native-presentation-1827a97e75f1436abe2af7f60d1d433b/fixture.json.
  Native runner is artifacts/phase-5/mesh-native-presentation-driver.py. It owns
  exactly one profile process/timeout, logs transitions and holds the normal
  verification lock. Source/executable/fixture identities are checked.
- [ ] Native HUD visual acceptance. An async idle question is pending; do not
  infer approval from elapsed time or an accessible desktop. The ready runner
  opens a game window and test keys could collide with owner work. Once idle,
  run release/debug sequentially, use fresh returned CUA window state, inspect
  pending/rejected/recovered HUD and confirm actual native query observations.
  Headless scene captures do not include HUD pixels. All native claims remain
  NOT RUN; no window, key press or physical audio opened in this slice.

Next: native visual checks when idle, while remaining P5 physics services can
proceed independently when no owned verifier/window is live. Preserve verified
GPU/model/command controls; do not rerun old manual acceptance without reason.
Full goal ACTIVE/incomplete. Actors/navigation/camera/street and later phases
remain required. No remote write/spend/model change.

## Repeated larger mesh lifetime/cancellation: verified

Entry:c8a7e03b444de54f2c36e5feae532fedd63dc731, clean verified CPU-revision
milestone. Previous goal turn made progress: four revision-race observations,
strict feature lint and six worker cases per profile committed with matching
source/test-binary/log receipts. Full goal remains ACTIVE/incomplete.

This slice adds one real-GPU GameHost acceptance case: four rounds alternating
294,912/524,288 triangle collision meshes within one runtime owner. Each round
must install actual geometry, return to the original primitive, reject missing
convex data, then cancel a genuinely partial GPU upload through complete save
restoration. Assert real query distances, unchanged visible pixels, exact saved
snapshot bytes, once-only receipts, and no late publication across32 continued
ticks. Disabled asset caches require exact return to baseline managed counters;
test-only cloned budget monitors must observe zero retained native shapes/charges
after each round. Process-memory samples are observations, not exact leak/scratch
or minimum-hardware certification. No production API/behavior change is intended.

Initial compile caught an indexed-array expression unsupported by the report's
JSON macro; computing the report cells/triangle values first corrected it. The
engine implementation/assertions were unchanged. Both compile sessions45926 and
21770 are terminal, exit1 then0. First GPU session30388 is terminal exit0:
artifacts/phase-5/mesh-large-churn-first-24253636adff4730ac9e7c87ca45b8d5/test.log.
All four debug cycles passed in89.57s. Raw report/PNGs/snapshots are under
artifacts/phase-5/mesh-large-churn-ebcd18aa958cae23b7690cb39773eb13.
Baseline image visually inspected: unchanged visible textured cube, blue clear
color; collision-only surfaces deliberately add no visible geometry.

Final ten-command verification session86826 is terminal exit0; no verifier
remains live. Proof:
artifacts/phase-5/mesh-large-churn-final-a6b179f712d94f8bbe8bba892da69bd2/acceptance.json.
Its postcommit receipt records the resulting local commit and matching486 source
inputs/two test executables.

- [x] Four rounds pass in each profile, eight larger cycles total. Each profile
  verifies16 requests,12 exact command receipts and four canceled uploads.
  Restored complete snapshot bytes and16 recorded PNG/RGBA comparisons per profile
  match baseline. Actual ray distances alternate9.978756/9.228756; primitive9.75.
- [x] Each round returns all seven asset counters to the same baseline, including
  zero pending/queued CPU/jobs. Retained native monitors across all prior rounds
  report zero shapes/charges. Installed native charges28,911,028/51,392,948 bytes
  remain below the unchanged256MiB owner limit. Shutdown counters are zero.
- [x] Formatting and strict all-target lint for combined/asset-only/churn-only
  features pass. Both profiles also pass the five existing GPU lifecycle controls
  and six worker/revision tests. Ten commands total; no production API/behavior
  changes, dependencies, manifests or workflow edits.
- [x] Independent raw review hashes284 linked files, validates both reports,
  changing native distances, query samples, actual partial-upload counters,
  complete snapshot bytes and decoded PNG/RGBA pairs. Source/test executable
  hashes match. Process memory is recorded without asserting a zero RSS floor
  or exact allocator/scratch bound. No native desktop acceptance is implied.

Next: native pending/error presentation for the mesh path, then remaining P5
physics commands/joints/events, actors/navigation/camera and integrated street.
Later phases and fresh final native acceptance remain required. General device
faults, unbounded churn and exact aggregate/scratch accounting remain uncertified;
this finite repeated-lifetime requirement now has both-profile evidence.
Full engine goal ACTIVE/incomplete. No desktop/input/audio/model changes, remote
writes or spending. Munch tools unavailable; targeted fallback reads used.

## Unchanged-graph CPU revision race acceptance: verified

Entry:43fd26c76800496cf531c47f6d279c1a0c62f2c5, clean484-input/two-test-executable
loose/packed acceptance receipt. This turn completed that milestone, then began
the next recorded mesh requirement. New lower-layer tests use two real cooked
model payloads and actual native geometry, with a deterministic post-construction
barrier. AssetServer custom loader/zero-upload backend isolates CPU revision
ownership; this is not a new GPU/game-watcher acceptance claim.

Keep handle and graph layout token constant by reusing unchanged graph metadata
while replacing vertex/collision buffers. Hold old completed result, publish new
AssetServer CPU revision, then release. Valid replacement must produce the new
native ray distance1.0 instead of1.5; missing convex data must return its error
without changing working scene/resolved identity/query geometry. Cleanup must
release budget/CPU/job ownership. Initial debug cases pass after correcting the
fixture: layout_id is a fresh graph-instance token, so equal separately decoded
graphs initially differed; the fixture now first asserts node/instance equality
and deliberately clones the unchanged graph to retain its token. The original
same-token assertion remains. An initial constructor name was corrected to the
actual PhysicsWorld::from_scene API. No production implementation changes.

Final proof:
artifacts/phase-5/mesh-revision-final-80dc57311232448183992f38ed5c991b/acceptance.json.
Owned session54825 is terminal exit0; no verifier remains live. Its postcommit
receipt records the resulting local commit and matching485 source inputs/two
test executables.

- [x] Both revision races pass in debug and release, four observations total.
  Same handle and graph token remain asserted. Valid geometry publishes ray
  distance1.0; invalid convex data preserves identity/document and distance1.5.
  Pending working content and zero charged-native/asset/CPU/job cleanup checked.
- [x] All six worker tests pass in each profile, retaining the four existing
  controls. Formatting and strict all-target lint pass for combined features,
  asset-tools alone and resource-churn alone. Six commands total.
- [x] Independent raw review checks all four JSON observations, source/test
  executable hashes and six command logs. No production behavior/API change;
  custom-loader/zero-upload scope does not add GPU or native-watcher acceptance.

Next: repeated larger lifetime/churn coverage and native pending/error
presentation, then remaining P5 physics commands/joints/events, actors,
navigation/camera and integrated street. Later phases and fresh native acceptance
remain required. Full engine goal ACTIVE/incomplete; no desktop/audio/remote/spend.
Owner ETA update: phases1-4 are complete, phase5 active, phases6-8 remain. Initial
game integration may take several focused sessions; full roadmap may take weeks.
These are provisional estimates, not delivery commitments. The two waiting games'
required services have not yet been compared with the current public contract.

## Loose cooked mesh complete save/process/replay acceptance: verified

Entry:b51e0679a8c69f64ed289d2b5c31fdfa74b3af7f. Final proof:
artifacts/phase-5/mesh-loose-final-89fff94b30fa4d29a59e8678c671a1db/acceptance.json.
Its postcommit.json records the resulting local commit and matching484 source
inputs/two test executables. Owned session84587 is terminal exit0; no verifier
remains live. Previous turn committed ten verified lifecycle cases: progress.

- [x] Public facade exports genuine cooked model bytes through existing offline
  pack cooker/reader into a separate loose root. Cooking pack/original collision
  GLB are outside configured root. Visible GLB/prefabs remain ordinary loose
  resources. No dependency, runtime API, manifest or production behavior change.
- [x] Complete snapshot byte equality and exact PNG/RGBA after same-owner load,
  cold-owner load and a real separate OS process in both profiles. One continued
  dynamic/query tick also matches payload/pixels. PID/exit/stdout evidence retained.
- [x]60-tick loose record/replay verifies real changing native surface distances,
  game tick state, scene observations and four exact PNG pairs per profile.
  Collision-only cooked references remain persisted by path/ID, never native data.
- [x] Four packed mesh cases also pass in both profiles after source-parameterized
  fixture/factory refactor. Twelve parent integration cases total, plus owned
  packed/loose child readers. Default packed source contract remains unchanged.
- [x] Formatting and strict persistence all-target lint pass. Four commands total.
  Independent raw review hashes376 files; validates cooked payload hash/status,
  saved/continued bytes, decoded images, real query traces and process identity.
  All484 source inputs and two test executables match. No source correction needed
  after the first two loose cases passed; final run includes both profiles and
  packed regressions. Guide/migration/plan status reconciled.

Next: explicit unchanged-graph source-revision races, repeated larger lifetime/
churn coverage and native pending/error presentation. Generic raw-source mutation
replay, broader device faults and aggregate/scratch bounds remain uncertified.
Then remaining physics joints/commands/events, actors/navigation/camera, integrated
street, later phases and native acceptance remain required. Full goal ACTIVE and
incomplete. No desktop/input/audio/model change, remote write or spending. Munch
unavailable; targeted reads used. All fixtures remain inside owned artifacts.

## Mesh partial-upload and saved-session lifecycle acceptance: verified

Entry:d94440ebbad5e071960262962c08aa67ee2a60c6. Final proof:
artifacts/phase-5/mesh-lifecycle-final-de5c31ee7376435d8ab312d6f58a63d3/acceptance.json.
Its postcommit.json records the local commit and matching483 inputs/two test
executables. Owned session8902 is terminal exit0; no verifier remains live.
Previous turn committed verified scale measurements: progress.

- [x] Five production-GPU GameHost cases in each profile. A4KiB commit budget
  exposes real partially uploaded32K-triangle private meshes. Source geometry,
  private native preparation, callbacks, commands and save coordination are real.
- [x] Partial-upload shutdown preserves working scene/queries/pixels and drains
  all asset/CPU/GPU/job counters. Actual partial CPU/GPU/transfer statistics are
  retained; no fake completed asset is injected.
- [x] Successful load during partial upload restores byte-equal complete snapshot
  and pixels, cancels the old request and emits no late publication/receipt across
  64 continued ticks. Rejected factory load preserves exact active snapshot/pixels
  and lets its original pending request complete exactly once with new-mesh queries.
- [x] Two more cases pause a genuinely completed native result before delivery:
  good load discards it; rejected load keeps it and receives one original-ticket
  completion. The test-only barrier changes timing, not native/source/GPU work.
  RAII release precedes host join on unwind. Test cfgs exclude it from production.
- [x] Eight local commands pass: formatting; strict runtime all-target lint for
  combined, churn-only and asset-only features; five lifecycle and four worker
  cases in each of debug/release.10 GPU fault cases total. All483 source inputs
  and two test executables match;172 linked files independently hashed/reviewed.
- [x] Raw review checks partial counters, equal scene documents, exact saved and
  active snapshots, decoded PNG/RGBA, real cooked triangle counts/hash and native
  completion observations. Guide/migration reconciled. Production behavior and
  public API unchanged; prior36-gate worker milestone is separate evidence.

Preserved lesson: first run passed shutdown but both load cases timed out
(1 pass/2 fail). Fixture enqueued load then only polled; queued save requests
start at a fixed boundary. Adding that required tick fixed the fixture; the
rejection comparison captures the active snapshot after that boundary. Timeout
and preservation assertions retained. No engine fix was needed for these cases.

Next: loose cooked-mesh complete save/process restart and exact replay, explicit
source-revision races and repeated larger lifetime/churn coverage. Broader device
faults, native pending/error presentation and aggregate/scratch bounds remain.
Then remaining physics joints/commands/events, actors/navigation/camera, integrated
street, later phases and native acceptance remain required. Full goal ACTIVE and
incomplete. No desktop/input/audio/model changes, remote writes or spend. Munch
unavailable; targeted reads used. All fixtures are isolated under artifacts.

## Large worker game-step and process-memory observations: verified

Entry:be06ae88a50eb87c9e8d6c8d67a19b5a763bbbdd, clean480-input/16-executable
worker milestone receipt. Previous turn completed that milestone: progress.
This slice adds only a cfg(test) measurement module/hook and own-process memory
sampling helper; production behavior is unchanged.

Final proof:artifacts/phase-5/mesh-worker-scale-final-a74c9191ace64fd5abad6753e0e717b3/acceptance.json.
Owned session62226 is terminal exit0; no verifier remains live. The folder's
postcommit.json records the local measurement commit and matching481 source inputs,
two test executables, eight commands, six cases and56 hashed evidence files.

- [x] Three sizes in separate owned test processes per profile:32,768/294,912/
  991,232 triangles. Actual UBEM collision counts, section lengths and payload
  hashes verified. Real GameHost, production GPU, deferred shape command, working
  box queries then exact surface-distance queries and once-only receipt.
- [x] Working scene document and PNG/RGBA remain unchanged through pending work;
  collider-only replacement leaves the visible model unchanged.32 steady steps
  per case. Shutdown reports zero live asset/CPU/GPU/job counters in all six.
- [x] Strict runtime all-target lint passes for the combined measurement features
  and resource-churn alone. Test-only helper feature guards avoid unused code.
- [x] Release publication milliseconds:0.29/2.50/6.89; steady-step medians:
  0.06/0.48/1.61. Largest waiting-step p95:0.11ms; maximum:6.45ms.
  Screenshots are outside timed fixed steps; this is not rendered-frame FPS.
- [x]10ms actual own-process sampling, including fixture cook/GPU startup. Release
  private peaks388.5/446.0/661.9MiB; working peaks216.3/272.0/483.5MiB.
  Largest debug publication580.43ms, steady median144.21ms, private peak818.9MiB.
  Private memory after shutdown remains337–346MiB across fresh-process cases;
  declared zero counters do not imply zero RSS or certify repeated-churn behavior.
- [x] Detailed results/limits in docs/performance/mesh-worker-observations.md and
  guide. Baseline worker implementation's36 gates/26 focused commands are
  preserved separately; no need to claim they were rerun for this test-only slice.

Preserved diagnostics/lessons: first strict lint corrected an irrefutable internal
GameEvent pattern; first native fixture lacked its required userdata base folder.
Initial six cases all passed; the final repeat separates the receipt step from
waiting time, tightens helper cfg and retains sampler cleanup errors without
panicking during unwinding. Supplemental CLI asset-check lacked budgets.toml and
returned budget_config; it is not claimed as asset acceptance. Raw UBEM records
were verified independently instead. No project content budget raised.

Next: repeated large replacement/cancellation and lifetime faults, especially
save replacement/partial GPU upload; loose restart/replay; native pending/error
presentation. Aggregate active/staged owner and exact native scratch/peak bounds,
district-scale graphics, actors/navigation/camera and later phases remain required.
32GB/8GB/Ryzen5 target uncertified. Full goal ACTIVE/incomplete. No desktop input,
audio/model changes, network writes or spending. Munch unavailable; targeted reads.

## Cold mesh worker integration: verified

Entry:f5f8bb0f5d01a8702ce37d0a31f638ddc3835e36. Frozen proof:
artifacts/phase-5/mesh-worker-final-6b4a724ba3c94711b0325290f8981d3f/acceptance.json.
The folder's postcommit.json records the local commit and matching source/exes.
Owned session56066 is terminal: implementation/tests passed; its first raw review
caught an outdated pre-worker phase assertion. Review-only reconciliation then
passed with frozen source/executable hashes unchanged. No verifier remains live.
Previous turn fixed a real capture-path bug and launched verification: progress.

- [x] Ready CPU snapshots share exact model allocations and retain/count old
  immutable revisions across reload/clear, with bounded/deduplicated admission.
  Real worker release recovers counters. Process-local monotonic revision IDs are
  in source keys; changed revisions invalidate pending work/cache with same graph.
- [x] One lazy owner CPU worker,8 admitted tickets and bounded8-slot queue performs
  source hash/selection/copy and native build without owner-thread model clones.
  Cached-only probes do not build or wait on contended native caches. A separate
  cold-builder lock leaves current variants readable. Per-pose guards retained.
- [x] Startup/live, resource commands, saved-session and watched/developer loads
  wait for prepared geometry. Controlled replay waits for outstanding worker
  results. Warm ownership survives cache eviction/publication, including6 scales
  from one source. Cancellation prevents publication; shutdown joins before asset
  drainage. Immediate checked setters retain synchronous validation semantics.
- [x] All36 local gates pass (passed/ignored, zero failures): default696/17,
  cook702/17, watch718/18, churn720/28, headless699/21, game-tools704/48.
- [x]20 integrated focused commands plus6 worker/snapshot/log-health commands
  pass. Both profiles:20 gameplay,22 public,68 physics,138 scene,4 worker,
  3 snapshot and7 logging cases. Real watcher corruption/selection/byte-repair,
  source-free mesh saved sessions/separate-process restoration, exact mesh and
  command replay, native cache contention and canceled IO drainage retained.
- [x] Independent raw review checks454 linked files, decoded PNG/RGBA, exact
  states/events/process receipts and error controls. All480 source inputs and16
  executables match. No manifest/dependency/lock/notice/workflow changes.
- [x] Guide, migration and plan status reconcile worker semantics and limitations.

Preserved failures and lessons:
- c93ff944... /37833 passed5 configs then failed subscriber-loss logging. A
  deterministic retained-dispatch test failed0/1 in mesh-worker-log-health-
  61ea9e89f0354fd9b8f53a64899fbb5b/before.log. Fresh nonce span probes now check
  the active path at begin/failed/finish; missing coverage remains unhealthy even
  after reinstallation. Seven logging cases pass; no ERROR events suppressed.
- Initial6-scale probe stalled (3 pass/1 fail): an incoming shape could be evicted
  before its matching entity was visited. Completed and per-entity warm leases
  fix this, with the original assertion retained. Existing variants also stay
  readable while cold builder ownership is held.
- Restricted filesystem denied hard-link cook publication; normal-access rerun
  passed without weakening safety checks. Compile/lint diagnostics corrected
  tuple/conditional syntax and deprecated atomic use; minimum Rust unchanged.
- First final review expected pre-worker phases. Actual debug/release sequences
  were identical and replay reports/pixels exact. The reviewer now requires
  phases[1,1,1,2,2,3,3,4,4,4,4,5,6,6,6,6] and events
  [0,0,0,1,1,2,2,3,3,3,3,3,4,4,4,4]. An initially mistyped17-entry expectation
  was corrected to the actual16 ticks. Historical contention red log restored
  to the review package. Review-only reruns changed no verified implementation.

Next: measure large worker path and owner frame impact, then stronger pending
replacement/partial-upload/revision/cancellation faults, loose restart/replay and
native pending/error presentation. Native scratch/peak and aggregate active/staged
owner memory remain uncertified. Remaining physics joints/commands/events,
actors/navigation/camera, full street, later phases and owner native acceptance
remain required. Full goal ACTIVE/incomplete. No desktop/input/audio/model,
remote writes or spend. Munch tools unavailable; targeted fallback used.


## Large-mesh preparation measurements: verified

Entry:38a568dbceddabd6fa9c56e44663c24080a470e2; prior milestone committed
with clean475-input/16-executable receipt. Previous turn changed authoritative
checkpoint state and checked completed acceptance: progress, not a live wait.

Evidence:artifacts/phase-5/mesh-scale-cafb0e2f8574466e959aa1c1733ddd26/measurement.json.
Its postcommit.json records the local milestone commit,476 matching source inputs,
six passed commands and a clean worktree. No production implementation changed.
Owned session95971 is terminal exit0. No verification remains live.

- [x] Explicit public physics integration probe measures real cooked sinusoidal
  surfaces through encode/decode/source selection/native creation and64 translated
  preparations. Both profiles pass; full65-case physics library passes in each.
  Formatting and strict physics/all-target lint pass. Production code unchanged;
  no desktop/GPU/audio/network/model activity. Six verification commands passed.
- [x] Topology, world bounds, invalid world rejection,1 native build/64 hits,
  charged-data bounds and zero last-owner retained allocations are asserted.
  Cook/decode/source-copy times are recorded separately from native preparation.
- [x] Release observations on this PC, milliseconds (cold / reused p50 / reused p95):
  32,768 triangles:6.16 /0.053 /0.066;
  294,912 triangles:64.72 /0.473 /0.482;
  991,232 triangles:285.62 /1.545 /1.937. Largest retained charge97,158,068bytes.
  Debug largest:3841.65ms cold /128.53ms reused p50. These synthetic samples
  are not complete-game FPS, target-hardware certification, peak/RSS or worst-case
  arbitrary-topology claims. Hardware inventory CIM read was unavailable.
- [x] Preserve production producer cap: the originally proposed768-cell surface
  (1,179,648 triangles) exceeds the3M tangent-corner limit. The explicit probe
  now proves that rejection and measures a valid704-cell near-limit surface.
  Earlier UV-less textured fixture was invalid and corrected to authored UV0;
  strict lint's expect_err advice was fixed. All failed logs remain preserved.

Next required implementation: bounded cold native preparation on workers. The
release285ms miss and15ms source preparation show that source extraction/hash
validation and native construction both matter. Retain candidate revision, exact
world/body key, cancellation/late-result rejection and shared budget ownership;
keep working scene/queries/pixels until success, and drain worker ownership at
shutdown. Integrate startup/live/resource-command/save/reload paths deliberately;
commands alone do not certify the full lifecycle. AssetServer currently exposes
borrowed with_ready, so avoid a full model clone on the game thread as a hidden
substitute for moving preparation off-thread. Inspect ready-payload ownership and
source bounds before choosing the transport. Save/partial-upload faults, loose
restart/replay and native pending/error presentation also remain required.
Full Phase5 and full engine remain ACTIVE/incomplete.

## Native mesh preparation sharing and retained-data budgets: verified

Entry: `8e70dc73475dbaa59a0e38af344dda003a9f8a90` (resource-command milestone,
clean473-input/16-executable postcommit receipt). New preparation work is
Frozen verification and contract documentation are complete. This folder's
postcommit.json records the resulting local commit and source/executable match.

- [x] Red regression proved repeated preparation rebuilt native geometry even
  with unchanged linear transform (native-reuse-before.log:0 pass/1 fail).
- [x] Cached native shapes are keyed by the exact linear transform, with translation
  and moving-body rotation left in independent poses. Four strong LRU variants per
  immutable selected source. Every pose retains full vertex-coordinate validation;
  body-kind/moving-size restrictions still run, with no AABB geometry substitute.
- [x] Shared per-binding-owner MeshPreparationBudget tracks weak native-shape
  ownership beyond source-cache eviction, allowing an installed shape to be reused
  without reconstruction. Default256MiB charged retained native data/4096 shapes.
  Source-buffer cap64MiB remains separate. Triangle charge uses upstream capacity/
  BVH estimates; convex charge conservatively expands exposed occupied buffers.
  This is NOT exact allocator/RSS, construction scratch, concurrent build peak or
  a combined budget across separate active/staged binding owners.
- [x] Both profiles pass65 physics cases and four public mesh scenarios (GPU
  placement/shutdown, saved-session/process restore and record/replay). Strict
  workspace lint passes. Reuse observation:1 native build,31 hits,1 live shape,
  charged3824bytes for32 translated poses. Cached-mode/coordinate guards, eviction,
  source/last-owner release, concurrency, contextual budgets and unchanged actual
  scene/dirty/query state on rejected budget edit all pass.
- [x] Frozen36 gates passed: default689/16, cook695/16, watch711/17,
  churn713/27, headless692/20, game-tools693/47 (passed/ignored, zero failures).
  Frozen acceptance also records successful focused commands and raw review.
- [x] Contract documentation reconciled. Precommit independent hash review matches
  all475 source inputs,16 executables and447 linked review files. The local
  milestone commit and clean-worktree confirmation are recorded in postcommit.json.

CURRENT OWNERSHIP:
`artifacts/phase-5/mesh-preparation-final-a6c992d891304cffaa553d723bcbbe00`.
**Owned exec session38270 is terminal exit0**. The completed acceptance.json and
verified-build.json both report PASS; no verifier remains live. Driver:
`artifacts/phase-5/mesh-preparation-work/freeze.py`, with65 physics/138 scene,
20 gameplay and22 public cases per profile;20 focused commands. Old cache
red/parallel-suite receipts are reused for unchanged cache code, while both-profile
native contention/drain tests are rerun. Sources/manifests/lock/notices/workflows
are frozen against entry. First compile diagnostic corrected a nonexistent Result
convenience method to an explicit match; no guard/assertion was relaxed.

Next: continue
broader mesh allocation/scratch/peak and preparation timing, save-replacement/
partial-upload/lifetime faults, loose restart/replay and native pending/error
presentation. General native construction is still synchronous on cache misses;
measure relevant large-mesh work before treating this as a frame-time guarantee.
Joints/commands/events, actors/navigation/camera, full street and later phases
remain mandatory. Full goal ACTIVE/incomplete. No desktop/input/audio/model,
remote writes or spend. Resource-command milestone below remains committed.

## Resource-aware mesh/prefab commands, safe cache repair and complete shutdown: verified

Entry: `2737a871190e6ef76dde52897578c9ce9c1456d7`.
Frozen proof: `artifacts/phase-5/mesh-command-final-9e1d31fd7d0344349b9675b7a6ffe76f/acceptance.json`.
Owned session7671 is terminal exit0. This folder's `postcommit.json` records the
local commit and source/executable match. No verifier remains live.

- [x] Resource-aware instantiate and new request_collider_shape prepare models,
  materials, poses and real mesh geometry before scene+lease publication. The
  immediate setter retains its prepared-resource contract. Pending attempts rebase
  over the latest live scene and preserve committed asset versions. Stale/reused
  targets cannot receive an old request.256 outstanding commands, one waiting
  resource attempt; simple spawn/despawn may pass it. Queue/reset guards pass.
- [x] Ordinary games keep ticking during private IO. Controlled record/replay
  waits before logical time/input consumption, preserving publication and receipt
  ticks. The public packed game proves new-source collider replacement, mesh-
  backed prefab placement/removal, bad-selection preservation, latest-game edits,
  four once-only results and exact16-tick command replay in both profiles.
- [x] Native Windows sharing denial reproduced the old corruption-repair failure
  before the fix. Atomic replacement and root/reparse/link/quota checks remain.
  Bounded2s worker retries (5ms up to50ms) recover150ms/1s holds; persistent denial
  fails without changing old corrupt bytes or leaking temporary files. Both
  profiles and five complete parallel asset suites pass. The original external
  locker remains unidentified; no ACL/permission change or process closure.
- [x] AssetServer::clear_and_wait cancels/releases ownership and receives every
  dispatched result, dropping canceled payloads without uploads. Counters reflect
  real drainage, not a reset. Its pool remains reusable. Windowed, GameHost and
  headless shutdown joins scene IO/drains before GPU wait. Nonblocking clear is
  retained for reuse tests/resource-churn. Both-profile blocked-worker/reuse and
  real pending-request GPU shutdown prove zero remaining jobs/resources.
- [x] All36 local gates pass. Default/cook/watch/churn/headless/game-tools totals
  (passed/ignored):683/16,689/16,705/17,707/27,686/20,687/47; zero failures.
- [x]18 focused commands pass. Both profiles retain59 physics/138 scene tests,
  20 gameplay cases and22 public scenarios, repeated command cases, actual native
  watcher repair, prefab bounds, Windows contention and canceled-worker proofs.
- [x] Independent raw review checks444 linked files: pending/ready/removed scenes
  and decoded PNG/RGBA, exact event sequences, complete save/process/replay proofs,
  native contention red/green logs and pool reuse. Placement render inspected.
  Frozen473 source inputs and16 executables match. Manifests, dependencies, lock,
  notices and workflows are unchanged. No desktop/input/audio/model/remote/spend.
- [x] Migration and game-builder guide describe the scoped public contract,
  completion timing, new outcome and remaining requirements.

Preserved failures/lessons (mesh-command-work and old frozen folders):
- First eab6def... run/session97614 caught two old mutable World asset borrows in
  live_proof; corrected all callers. Earlier compile diagnostics corrected the
  save fixture borrow, wrong Result match and external non-exhaustive event match.
- f0020ee... run/session26117 exposed intermittent Windows error5 during corrupt
  cache replacement. Three isolated attempts passed, so real sharing denial was
  added as a controlled regression (cache-contention-before.log:1 pass/1 fail).
-500ms retry passed focused checks but failed under suite activity. Failed cook
  fixtures now remain on panic. A preserved object was regular, nonreadonly,
  single-link and still corrupt, with no current Restart Manager holder. A2s
  bounded policy passed both profiles and five full asset suites. The read-only
  diagnostic's initial temp-path comparison was corrected; guards were retained.
-2dc5c65... run/session77630 passed36 gates but its new pending GPU shutdown case
  found outstanding_jobs1 (21 other public cases passed). Explicit real job
  draining fixed the ownership defect. Both-profile focused session64455 passed;
  final run above includes it. No assertion/counter was weakened to claim zero.
- Earlier50-action checkpoints retained exact live handles and resumed those
  processes. All those old handles are now terminal. Reflection helper was absent;
  Phase2 logs retain the failure patterns. No source edits occurred during freezes.

Mandatory remaining mesh scope: broader allocation/source-buffer/native memory
limits and preparation cost, save-replacement/partial-upload/lifetime/fault
negatives, native pending/error presentation, and loose restart/replay. The
commands use registered root resources and prepared prefab blueprints; this is
not arbitrary network importing or full mesh lifecycle certification. Next:
close those remaining lifecycle/budget boundaries, then joints/physics commands/
events, actor/navigation/camera services, full street and later phases. Full P5
and overall engine goal remain ACTIVE/incomplete.

## Packed mesh replay and actual OS-process restore: verified

Entry: `be5bec1590ab57df57596202c09d380f283914ad`.
Frozen proof: `artifacts/phase-5/mesh-replay-final-1c78b221fdbc4fe3a4d49519edf6f4e6/acceptance.json`.
Owned session47924 is terminal exit0. Source/executable/local commit confirmation
is in that folder's `postcommit.json`. No verifier remains live.

- [x] Packed meshes with their loose source folder offline restore in a new OS
  process. Child and parent PIDs differ. Complete saved snapshot bytes and pixels
  match, then one native game/physics boundary produces identical continued
  snapshot bytes/pixels. Actual callback queries execute on restored geometry.
  Both same-process fresh-host and real separate-process paths remain verified.
- [x]60-tick packed mesh record/replay passes in both profiles. Four production PNG
  pairs are byte-identical; replay reports zero differing pixels/channel error.
  Bounded canonical game observations now contain the latest real collider-ray
  distance, progressing from3.5 to about7 as the convex body falls/rests on the
  triangle floor. The full inner game ticks and scene hashes are checked too.
- [x] All36 local gates pass. Default/cook/watch/churn/headless/game-tools totals
  (passed/ignored):678/16,684/16,700/17,702/27,681/20,682/45; zero failures.
- [x] Fourteen focused commands pass; both profiles retain59 physics/138 scene
  tests,18 gameplay cases and now20 public scenarios, plus repeated commands and
  explicit CPU prefab/native watcher checks. Child-only probes run only from
  their owning parent tests and are skipped in the top-level public filter.
- [x] Raw review checks370 linked files: complete wire bytes, child reports/PIDs,
  restored and continued RGBA/decoded PNGs, sixty actual replay query observations,
  source-free packs and existing command/query/body/primitive/reload proofs.
  Frozen468 source inputs/16 executables match. Manifests, dependencies, lock,
  notices and workflows are unchanged. No desktop/input/audio/model/remote/spend.

Preserved initial diagnostic: parsed serde_json Value equality failed even though
saved/restored JSON bytes were EXACTLY IDENTICAL. Independent Python comparison
found zero differences. The fixture now compares exact full wire bytes and saves
both inputs before asserting; it adds no tolerance or omitted fields. Continued
snapshot fixtures use the same serialization path. These changes are acceptance
fixtures/proofs, not new engine runtime behavior.

Mandatory remaining mesh scope: resource-aware live prefab placement/new-asset
commands; further fault/budget/lifetime negatives; native pending/error UI; native
allocation bounds and repeated preparation cost. The new restart/replay proof is
for the packed fixture and simple mid-flight continuation, not universal contact-
rich continuation, loose restart/replay, cross-platform determinism or full mesh
lifecycle acceptance. Next: resource-aware mesh placement and new-source requests,
then remaining lifecycle limits and full street/physics/gameplay requirements.
Full P5 and later phases remain ACTIVE/incomplete.

## Mesh reload/recovery and scaled-prefab publication: verified

Entry: `f7c9a06ad35e61142403f006b116fa2856d485ac`.
Frozen proof: `artifacts/phase-5/mesh-reload-final-10b050e9e4a041e7aae9b91e0ae4335e/acceptance.json`.
Owned session56749 is terminal exit0. Local commit and source/executable identity
are recorded in that folder's `postcommit.json`. No verification process is live.

- [x] Reproduced private resource candidates validating a changed transform against
  old derived mesh bounds. The fix clears only the clone's derived bindings and
  dirties those meshes, retaining persistent intent and the active live scene.
  The original failing regression is preserved in mesh-reload-work/candidate-before.log.
- [x] The new CPU prefab integration uses the actual asset/cook/publication path:
  old mesh half5000 plus parent3 would exceed moving bounds; new geometry gives
  valid half150 and native ray distance850. External child/stable identity,
  health65/max200 and runtime Transient42 survive. It deliberately uses explicit
  reload/Sink, not native notifications/GPU; those are proved separately below.
- [x] Actual loose glTF -> development cook -> native notifications -> public
  GameHost passes in both profiles. Source scale1/2/3 changes rendered pixels and
  gameplay ray distances4.5/4/3.5. Corrupt bytes and valid glTF with a missing
  selected collision node reject without changing the live scene, pixels or
  native geometry. Byte-only source repair recovers; reference/metadata remain
  stable. Both owners shut down with zero live leases/outstanding jobs.
- [x] All36 local gates pass. Default/cook/watch/churn/headless/game-tools totals
  (passed/ignored):678/16,684/16,700/17,702/27,681/20,682/43; zero failures.
- [x] Both profiles pass59 physics tests,138 scene tests and ownership guard;
  18 gameplay cases;19 public scenarios plus repeated command cases and the
  new explicit prefab/native-reload checks. Fourteen focused commands pass.
- [x] Raw review checks318 linked files, including each staged glTF input, missing
  selected-node intent, corrupt bytes, canonical scene references, actual ray
  sequences and decoded PNG/RGBA comparisons. Frozen466 source inputs and16
  executables match. Manifests/dependencies/lock/notices/workflows are unchanged.
- [x] Owner-requested game-builder guide is current with this scoped reload proof.
  No desktop windows, physical input/audio, model serving, remote action or spend.

Preserved fixture/lint failures: first GameHost fixture omitted its isolated
user-data base; explicit creation corrected the fixture. Strict lint required
as_chunks for constant-sized RGBA comparisons. No engine assertions were weakened.
The earlier50-action checkpoint preserved live session56749, which was resumed
rather than restarted. Reflection helper was absent; no playbook change was made.

Remaining mesh acceptance is mandatory: mesh record/replay and fresh OS-process
restart; resource-aware live prefab placement/new-asset commands; memory/budget/
fault/lifetime negatives; native pending/error presentation and preparation cost/
native allocation accounting. Existing source-buffer counters are not total
native/BVH/solver memory bounds. Next: public packed-mesh replay and actual child
process saved-session restore, then remaining lifecycle/service gaps and the full
street scenario. Full Phase5 and all later phases remain ACTIVE/incomplete.

## Game-builder guide handoff: refreshed 2026-11-17

`docs/UBE-GAME-BUILDER-GUIDE.md` is the shareable integration guide for agents
building separate games. Its version contract now names verified commit
`f7c9a06ad35e61142403f006b116fa2856d485ac` and the scoped packed-mesh evidence,
and explicitly excludes uncommitted work from that acceptance. It covers the
public facade, engine/game ownership, assets, physics, persistence, roadmap and
first playable slice. All 17 referenced source/example/evidence paths were checked.
This refresh changes documentation only; no engine tests were rerun or new
runtime acceptance claimed. Mesh reload work remains in progress as stated below.

## First public packed mesh scene/session path: verified

Entry: `8e83fdb1c87bb6c7d07551291bfdfad9c3ef3a74`.
Frozen proof: `artifacts/phase-5/mesh-binding-final-aa87aae8a4684ae2888d833908240f1e/acceptance.json`.
Owned session95269 is terminal exit0. Local commit and source/binary confirmation
are in that folder's `postcommit.json`. No verification process remains live.

- [x] Persistent CookedMesh references identify asset path/ID and node/primitive/
  type. Immutable derived geometry is excluded from wire state. Authoring/private
  resource candidates may await bindings; live setters and generic replacements
  require prepared geometry. Identical references retain validated bindings;
  changed source revisions dirty real native geometry without handle replacement.
- [x] Actual static/dynamic meshes enter physics/query/body publication. Invalid
  body/type/world/parent edits reject before live changes. The inspector shows
  source intent. Codec restoration produces unresolved intent, not fake bounds.
- [x] Collision-only model leases participate in scoped readiness/invalidation.
  Prepared source buffers are shared by asset revision/selection with a64MiB
  per-owner cache cap; removals release leases/cache entries. Collision sources
  need no visual scene entity, but currently reuse model loading/GPU residency.
  This cap/counter is not total native/BVH/solver memory accounting.
- [x] Native/GameHost/headless poll paths bind before gameplay. Scene/watch/save
  readiness prepares geometry before candidate publication. Saved sessions defer
  motor validation until real candidate mesh collision exists, then rebuild it.
  The asset-free Snapshot.prepare rejects unresolved mesh snapshots; use the
  resource-aware saved-session coordinator for this path.
- [x] Context edits consume committed/prepared assets and reject unknown ones
  before mutation. Source-free pack/scene/prefab references are typed as models.
  Prefab mesh ID enrichment does not create accidental game overrides.
- [x] All36 local gates pass. Default/cook/watch/churn/headless/game-tools totals:
  677/16,683/16,698/17,700/27,680/20,681/43 passed/ignored; zero failures.
- [x] Both profiles pass58 physics tests,138 scene tests and the ownership guard;
  18 gameplay cases;19 actual public scenarios plus repeated command examples.
  Raw review checks276 linked files, including both public mesh packs, complete
  saved snapshots, decoded game bytes, mesh references and PNG/RGBA comparisons.
- [x] The mesh public case runs with its source asset folder offline. A separate
  collision-only asset drives actual floor/body queries, falling/resting convex
  simulation and failed-edit preservation. Two hull instances share prepared
  source data. Complete saved state and pixels restore in the existing host and
  a fresh GameHost. Existing command/query/body/primitive/replay/save/pack proofs
  remain passing. This is not a fresh OS-process or mesh replay proof.
- [x] Frozen464 source inputs and16 tracked executables match verified builds.
  Manifests, dependencies, lock, notices and workflows are unchanged from entry.
  No desktop windows, physical input/audio, model serving, remote action or spend.

Preserved failures in `artifacts/phase-5/mesh-binding-work`: the first new fixture
selected glTF root node0, which has no primitive; inspected source node1 is the
correct fixture selection. The explicit error prevented false geometry. Two lint
naming/structure corrections and the action-limit live-run checkpoint remain.
No verification safeguards/assertions were weakened.

Remaining mesh work is mandatory: loose cooked/development roots; mesh-specific
reload/repair/invalidation and live prefab placement/source updates; record/replay;
fresh OS-process restart; budget/fault/lifetime negatives; native memory bounds;
arbitrary asynchronous resource commands and native pending/error presentation.
In particular test private resource candidates with changed geometry bounds:
cloned old derived bindings must not prematurely validate intermediate new source
transforms against old geometry. Also profile/cache repeated native preparation
and account native ownership rather than claiming source-buffer stats cover it.
Live mesh-prefab commands require resource-aware preparation; the current simple
structural queue does not automatically load/resolve their mesh dependencies.

Next: mesh lifecycle/reload coverage and these gaps, then joints/physics commands/
events, actors/navigation/camera, the complete street proof and later phases.
This is the first public packed mesh path, not full mesh, full P5, minimum-PC
performance certification or a finished survival game. Full goal remains ACTIVE.

## Cooked mesh native preparation and game-builder guide: verified

Entry: `dfab686a0dbb443e239b81d7181bb9b0cd0fe948`.
Frozen proof: `artifacts/phase-5/mesh-kernel-final-71c954faf9d94eb2b19ad63c0a7702de/acceptance.json`.
Owned session14092 is terminal exit0. Local commit and exact source/executable
confirmation are recorded in that folder's `postcommit.json`. No verifier is live.

- [x] Cooked convex/triangle conversion selects a primitive within an authored
  source-index/named node; it applies graph transforms, including reflection and
  winding correction. Real native shapes preserve topology, rather than using an
  AABB or regenerating a hull at runtime. Stale/missing cooks fail explicitly.
- [x] Preparation rejects unsupported dynamic triangle meshes, moving-world shear,
  unsafe finite/affine/vertex/triangle precision and convex mass/inertia values.
  Static affine and position-kinematic triangle preparation are supported.
  Shared source buffers survive model release and drop with the last owner.
  Native geometry owns its own data. source_bytes excludes headers/native BVHs.
- [x] Five converter/native tests pass in both profiles: actual surfaces/reflection,
  bad selection/stale/missing data, body/scale policy, a sheared-hull AABB-miss ray,
  shared ownership, and a convex body falling/resting/sleeping on a prepared
  triangle-mesh floor with identical final outcomes in two native runs.
- [x] All36 local matrix gates pass. Default/cook/watch/churn/headless/game-tools
  passing/ignored totals:674/16,680/16,695/17,697/27,677/20,678/42; zero failures.
- [x] Both profiles pass55 physics tests,138 scene tests and the ownership guard;
  18 gameplay cases;18 existing public scenarios plus repeated command examples.
  Raw review checks248 linked files and preserves command/query/body/primitive
  GPU, scene/cold-load, replay and save/package regression proofs.
- [x] Frozen462 source inputs and16 tracked executables match verified builds.
  Only the internal physics->assets dependency and model-cook test-fixture feature
  were added. Lock records add no external package; notices/workflows unchanged.
- [x] Owner-requested `docs/UBE-GAME-BUILDER-GUIDE.md` is complete:337 lines with15
  source/example paths checked. It identifies the verified public baseline and
  covers independent game repos, facade/hooks, assets, saves, physics and testing.

This is preparation/native-contact infrastructure, not complete public mesh
colliders. No public engine facade mesh installation API is advertised. Persistent
mesh asset references, collision-only leases/readiness, revision/cache ownership,
Scene validation/publication, failed reload preservation, game commands, prefab/
save/source-free pack integration and an actual public mesh game proof remain
required. The native test does not establish those higher layers. Resource
accounting must include future native/preparation ownership, not asset counters
alone. The physical converter uses authored model transforms; visual ModelPose
changes do not implicitly move collision.

Next: connect this converter through resource/scene publication, retaining the
full mesh contract in the plan; then joints/physics commands/events, actor motors,
navigation/camera, the restored street scenario and later phases. No desktop,
writer-kill, model, remote or spending action was performed. Full goal is ACTIVE.

## Rounded collider geometry: verified

Entry: `b156a81212795eabc16836f58bf9db5f8ca1dbfa`.
Frozen evidence: `artifacts/phase-5/primitives-final-8c27156681174cbcbf01afc56b03402d/acceptance.json`.
Owned session 41293 is terminal exit0. The local milestone identity and post-commit
source/executable verification are recorded in that folder's `postcommit.json`.
No verification process remains live. Full Phase5 and the engine remain incomplete.

- [x] Guarded Box/Sphere/Capsule intent, protected persistent geometry records,
  compatible legacy box wire/accessors, complete shape getter and public context
  setter. Actual Rapier balls/capsules back static/dynamic queries and simulation.
- [x] Round geometry rejects unsafe dimensions, reflection, nonuniform world
  scale/shear, bad ancestor edits and invalid prospective body publication.
  Resulting physical box extents determine derived safety; local transform limits
  and finite axis/determinant/topology guards remain unchanged.
- [x] Prefab roundtrip/source updates validate final instance geometry. Staged
  capsule-to-nonuniform-box replacement clears old round intent before intermediate
  edits; final publication remains strict. Invalid records reject atomically.
- [x] All36 local gates pass across default/cook/watch/churn/headless/game-tools.
  Passing/ignored test totals:669/16,675/16,690/17,692/27,672/20,673/42; zero failures.
  Ignored tests are not counted as ordinary unit passes.
- [x] Both profiles pass50 physics tests,138 scene tests and the component ownership
  guard;18 runtime gameplay cases;18 actual public scenarios and two repeated
  command examples. Existing persistence/migration/district/pack flows still pass.
- [x] Raw review checks248 linked files, preserving all command/query/body proofs
  and adding four rounded public runs. Public callbacks create actual balls and
  capsules; analytic hit distances and bounding-box-miss rays validate real shape
  geometry. Both bodies fall/rest, scene IO restores mid-flight pose/motion and
  pixels, ten continuation ticks match, shutdown releases managed resources.
  Two60-tick primitive record/replays add eight byte-exact PNG pairs; all prior
  command/query/body comparisons remain passing.
- [x] Frozen459 source inputs and16 tracked production/sample executables match
  verified builds. No manifest, dependency, lock, notice or workflow change. No
  desktop windows, physical audio/input, model loads or remote actions were used.

Preserved focused failures in `artifacts/phase-5/shapes-work`: the old derived
scale fixture checked axis size instead of unsafe physical extent; an initial
replay fixture copied growing history into every tick and exceeded the existing
16KiB explicit-state limit. Plugin state now keeps two current observations; the
trace still records every tick. Two source-free packaging fixtures were denied
hard-link publication under restricted access. The final normal-access run passes
with assertions/filesystem safeguards intact. The action-limit continuation and
its live-process handle remain recorded as historical evidence in the frozen folder.

Public examples use existing cube art as visual proxies, rather than new rounded
render meshes. This certifies scene wire/motion restoration, not a new game-save
schema or arbitrary contact-rich continuation. P4 native/kill certificates retain
their historical scope; full P5 native/street acceptance remains required.

Next: cooked convex/trimesh resource identity/readiness/reload/ownership on this
pipeline, then physics commands/joints/events, actors/navigation/camera and the full
street save/restart path. The mesh contract is in the existing Phase5 plan. No
owner desktop action or model change is needed. Full engine goal remains ACTIVE.

## First real box-body dynamics flow: verified

Entry: `4088bbb33cffe8004a1cdc6965b9d4e8aabff8a1`.
Frozen evidence: `artifacts/phase-5/bodies-final-470d27d62a504b9980e091fc890a415c/acceptance.json`.
Owned session 26550 is terminal exit 0. Local milestone commit identity and the
post-commit source/executable check are recorded in that folder's `postcommit.json`.
No verification process remains live. Full Phase 5 and the engine goal remain open.

- [x] Guarded persistent Static/Dynamic/KinematicPosition intent and BodyMotion;
  real fixed-step Rapier box bodies; mass/density, damping, gravity, CCD, friction
  and restitution. Public context setters reject invalid state. No raw backend
  handles are serialized or exposed.
- [x] Physics -> scene parent-local publication and ordinary interpolation; stable
  identity, saved pose/velocity/sleep and actual moved query bounds. No-body legacy
  behavior remains passing. Last-body removal clears solver/contact ownership.
- [x] Scaled-prefab schema/intrinsic checks are separate from final world-space
  validation. Public loads/live edits and final instance publication remain strict.
  Regressions cover authored bodies, three-session body overrides, added nodes,
  live updates, source-loss recovery and rejection of bad final worlds/numbers.
- [x] Body pose/motion batches validate one prospective hierarchy before any scene
  writes. Nested rejection retains scene/body pose and motion, actual query
  geometry and usable handles; recovery passes. Duplicate/invalid frame rejection
  and parent/child compensation pass. Contact warm-start caches and game effects
  are not rewound. Continuing rejection warnings are emitted once per episode.
- [x] All 36 local gates pass across default/cook/watch/churn/headless/game-tools.
  Passing/ignored test totals: 660/16, 666/16, 681/17, 683/27, 663/20 and 664/40;
  zero failures. Ignored cases are not relabeled as ordinary unit passes.
- [x] Both profiles repeat 46 physics + 133 scene tests and the ownership guard,
  18 gameplay unit cases, 16 actual public integration scenarios and two repeated
  command examples. Tests include falling/resting/sleep, ten-box stack, 5 cm-wall
  CCD, parent writeback, kinematic targets, cleanup and same-build determinism.
- [x] Independent raw review checks 194 linked files: eight command runs, four
  query runs and four body runs. All existing command/query observations and P4
  save/fault/migration/district/pack scenarios remain passing. Body tests verify
  actual rendered movement, exact mid-flight cold scene/motion restoration and
  ten continuation snapshots/frames; two 60-tick body record/replays have eight
  exact PNG pairs. Existing command/query proofs retain 16 and eight exact pairs.
- [x] Frozen 455 source inputs and 16 tracked engine/CLI/sample executables match
  verified builds. No manifest, dependency, lock, notice or workflow change. No
  new native desktop, writer-kill, physical audio/input, model or remote action.

Preserved failures: the original moved-query-bound and prefab component-install
regressions, scaled-node rejection, internal cache-access/compiler/lint setup,
new fixture library misuse and restricted hard-link fixture failures remain in
older `artifacts/phase-5/dynamics-work/focused-*` folders. The final normal-access
run passes with assertions and filesystem safeguards retained. Private prefab
validation cannot resolve instance data or bypass public world publication.

This is the first real body flow, not complete dynamics, complete P5 or a finished
survival game. Only existing box geometry is body-backed. The body example proves
scene wire/motion restoration, not a new game-save schema or arbitrary contact-rich
continuation equivalence. P4 native/kill certificates keep their historical scope;
the full P5 native and street acceptance remain required at phase end. Event
history and physics shape/resource services remain to be integrated.

Next: extend validated collider shapes/cooked geometry and physics commands/joints
on this real pipeline, then events/actors/nav/camera and the complete public street
save/restart path. Preserve the rest of the approved plan and later phases. No
owner desktop action or model change is needed. No push/Actions/deployment,
credential/access change or spending action is authorized here.

## Collision layers and public queries: verified

Entry commit: `258b6060a5413fc4c1f996cdcbf90576bb8fda05`.
Final evidence: `artifacts/phase-5/queries-final-0e4bb1d0429140729c576e2b72a84a6f/acceptance.json`.
Owned session 49766 finished with exit 0. The local milestone commit and its exact
source/binary check will be recorded in that folder's `postcommit.json`.

- [x] Seven reserved collision layers and 16 explicit stable game slots. AppConfig
  names slots; modern callbacks resolve names. Invalid/duplicate/reserved names
  reject atomically. Replay identity includes the catalog.
- [x] Guarded persistent CollisionProfile records in existing scene v5 codecs.
  Old scenes default to solid World/All. Generic mutation/registration cannot
  bypass setters. Staged codec replacement/removal dirties physics; no-op does
  not. Invalid masks and unknown fields reject before publication.
- [x] Actual collider groups/sensor settings and stable identity flow into Rapier
  on synchronization. Character movement, stance and depenetration queries use
  bilateral Player/All filtering and exclude sensors.
- [x] Public read-only callback queries: nearest/all rays, sphere/capsule sweeps
  and overlaps. Results carry stable EntityRef values, world-space geometry and
  deterministic ordering. Masks, exclusions and sensor selection are explicit.
  Optional interaction groups enforce bilateral filtering. Invalid inputs,
  unsupported geometry and bounded-output/candidate overflow return errors.
- [x] Queries read the synchronized callback-entry snapshot. Callback edits take
  effect after publication/sync. The standalone player capsule is not a scene
  entity and is absent from query results. Dynamic/actor queries remain later.
- [x] All 36 local gates pass across default, cook, watch, churn, headless and
  game-tools configurations. Passing/ignored test totals respectively:
  644/16, 650/16, 665/17, 667/27, 647/20 and 648/38; zero failures.
- [x] Both profiles pass 39 physics tests, 124 scene tests and the ownership
  compile-fail guard; 18 runtime gameplay tests; 14 actual public integration
  cases plus the two repeated public command examples. The new collision-config
  replay-identity case also passes in the full workspace runs.
- [x] Independent review checks 140 linked files, the existing command/event
  examples and four new public query runs. The query proof checks two actual
  GPU/cold-scene flows and two record/replays: sensor conversion retains pixels,
  query-selected removal changes pixels, cold scene reload restores pixels and
  profiles, and all eight query replay PNG pairs are byte-exact. The existing
  command examples retain their 16 exact replay PNG pairs. Full query/game
  observation sequences are decoded and checked, not inferred from process exit.
- [x] Frozen 448 source inputs and 16 production executables match the verified
  build. No dependency, manifest, lock, notice or workflow change. No desktop
  windows, physical audio/input devices, local language models, remote writes,
  Actions, deployment, credentials/access changes or spending were requested.

Scope: query geometry currently targets the actual static scene boxes and their
resolved affine convex shapes. Query shapes are spheres/capsules. This does not
implement dynamic bodies, collision/trigger event delivery, multiple actor motors
or general collider shape components. Limits and snapshot semantics are in
`docs/migration/phase-5.md`. The public query fixture certifies scene-wire reload,
not a new game-save schema or minimum-PC performance. No P5 native desktop or
writer-kill suite is claimed rerun; P4 certificates retain their historical scope.

Preserved failed evidence: initial compile fixture errors are under
`artifacts/phase-5/query-work/focused-*`. The first frozen attempt,
`artifacts/phase-5/queries-final-c16991dcc6b443c7a7b4344605524667`, stopped at asset
tests explicitly denied hard-link/junction fixture operations. The normal-access
rerun passes with assertions/protections retained. No permission bypass or learned
playbook rule was added. The prior 50-action checkpoint is in the local work log.

## Prior verified context/command slice

Commit: `258b6060a5413fc4c1f996cdcbf90576bb8fda05`.
Evidence: `artifacts/phase-5/context-final-9e674926a75b4366bc82b80d025cdb2b/acceptance.json`
and its `postcommit.json`. It introduced context-first callbacks, deterministic
clock, validated component edits, bounded deferred structural commands, session-
scoped tickets, next-tick outcomes and context HUD output. The default None hook
retains the legacy after-motor callback chain exactly once. Successful scene/load
publication resets transient services; rejected loads retain them. The command
example has no game-save implementation. All previous assertions remain passing
in this slice's broader matrix and public acceptance.

## Remaining work and next action

Next: navigation using the verified player/NPC, collider, body-command, joint
and event pipeline. Navigation, camera recovery and the complete restored
street scenario remain required. Reuse the
protected persistent-component and query mechanisms.

- [x] Dynamics services: cooked convex/trimesh resource ownership, deferred
  impulse/force/velocity/teleport/sleep/wake commands, persistent fixed/hinge
  joints with limits/motors and explicit active/suspended native status.
- [x] Scene-body collision/trigger/contact-force callbacks and saved overlap history;
  actor/source lifecycle and full native street acceptance remain below.
- [x] NPC actor motors, actor collision and configurable direct prop pushing.
- [x] Selected-player actor, camera/sprint/input adapter and coherent saved binding.
- [ ] Layered navigation, dynamic obstacles, asynchronous build, agent steering
  and counted path budgets.
- [ ] Third-person camera collision/recovery and avatar fade state.
- [ ] Public street scenario: hinged door, pushable crates, NPC path changes,
  trigger, interaction, mid-scenario save/restart and final native acceptance.
- [ ] Remaining P6b animation/avatar before P6a lighting, spatial audio, P7 measured
  district performance and P8 authoring/replay/package work under the full plan.
- [ ] Online co-op remains the explicit later owner decision gate.

P4 entry is `0bab6ff09498626aea31428659344d2a9c04ab50`, with source-bound exit
proof in `artifacts/phase-4/exit-reconciliation/phase4-exit-postcommit.json`.
Its 68/68 desktop and explicit save/load owner passes remain preserved; do not
repeat them simply because the conversation resumed or relabel them P5 results.
Single-player first, both cameras with third-person priority, broad asset reuse
and small authored breakables remain agreed. The 32 GB RAM / 8 GB GPU / Ryzen 5
minimum is an eventual target, not certified. Full goal remains ACTIVE.


Actor implementation observations retained in artifacts: initial x-axis-only crowd
assertion rejected valid sideways sliding; replaced by actual all-pair capsule
intersection tests. Trigger checks scope actor/trigger refs, excluding legitimate
static-floor sensor pairs and solid-floor collisions. Posture comparison now uses
identical legacy steps including the blocked ceiling step; relative controller
skin changes are not mislabeled foot drift. The initial short stair traversal
ended mid-ascent; the real four-step/landing route now compares each P2 pose.
Native shape rebuild was reproduced red before fixing unchanged-shape ownership:
actor-shape-red-f6e6b5270a3e4644b986bde8fd9d8341. Authored pose loss and stale
teleport fall state were reproduced in actor-pose-red-6402f432c2d54bbd8697098ce8c6a3c2,
then corrected without relaxing those assertions. Compile fixture errors and
strict collapsed-if correction are retained. No Computer Use after the owner
stopped it with Escape; do not resume desktop control without fresh authorization.


### Preserved first unattended NPC matrix failure

The 27-command frozen run at `artifacts/phase-5/npc-actors-final-882b85ef00e64a12a43c482c0bb8053a` stopped with owned session 86309 terminal exit1. Format, both strict lint gates, all eight CPU variants, debug actor/event/joint/dynamics/command GPU filters passed. Debug meshes passed six cases and failed only the presentation assertion at `examples/persistence/src/acceptance/meshes/presentation.rs:130`: it expects `Working collision preserved` after the product hint was shortened to fit the native panel. This is not a passing final certificate. No source edit or new run followed that failure.

Resolved in the fresh matrix above: only the expected message changed; preservation assertions stayed. All27 gates and the chained review pass. Local commit requires rechecked source/binary/evidence hashes. Player binding remains incomplete. All native owner passes retain their prior scope. Desktop control remains stopped; continue unattended code/offscreen work without asking for clicks.


### Selected-player integration boundary

After the NPC milestone is verified and committed, integrate one authoritative
player actor using stable scene identity. Ordinary input must feed its drive before
the same shared solver step; the camera/sprint adapter must observe the resulting
actor posture/pose without moving a second character. The legacy capsule is a query shape, not an installed native collider (confirmed
in PhysicsWorld::build/penetrations). Skip its independent movement/depenetration
when an actor owns the player and exclude the selected actor from private candidate
overlap checks; do not invent a second native collider to disable. Keep the unbound
legacy path and all prior P2
trajectory controls intact until matched player-actor controls pass.

Persist the binding with explicit session migration when introduced. Validate it
against candidate scene identity, active actor config and saved pose/motor before
transactional publication; reject inconsistent candidates without changing the
active scene, camera, input or physics. Missing/reused/suspended targets must not
silently steer another entity or manufacture a success receipt. Restore held
input as clear, expose the player handle to modern game code, retain the documented
PlayerSnapshot adapter, and test player/NPC contact and trigger semantics directly.
Camera obstacle recovery, navigation and complete street acceptance follow.


### Selected-player orientation after NPC commit

NPC accepted local commit is `b5551cea5f9c9ebe69c308c6e446f0080bd95dc4`.
The27-command driver and chained review both ended0; postcommit rechecked508
source inputs,231 binaries and302 evidence files. No verifier is currently live.
No remote writes or desktop control occurred. This continuation made progress by
correcting the stale fixture, completing the matrix and committing the NPC slice.

Concrete integration sites inspected: gameplay_step.rs currently steps dynamics
and then independently calls player_step::update; camera_controller.rs owns input,
sprint energy, requested posture and legacy movement; save_runtime.rs reconstructs
PhysicsWorld::from_character_state before event-state restoration, including a
provisional empty-scene path for pending meshes. PreparedGameSession::resolve_mesh_physics
later rebuilds physics and retains event history. All these paths must preserve
selected stable identity before candidate overlap checks, not attach it only after
legacy overlap rejection. GameplayContext currently exposes PlayerSnapshot only.

Next action: implement authoritative selected-player binding and the ordinary
input/camera adapter together, with explicit session migration if adding a field.
Keep direct NPC drives and the single shared dynamics step; supply player intent
before it and observe published state afterward. Expose the stable handle to modern
callbacks. Preserve legacy mode when no binding is selected. Add matched P2 input,
sprint, diagonal, posture/headroom, stairs/slopes, jump/ceiling, dirty collider and
batched-step controls; then coherent save/cold-owner/replay and negative load cases.
The entire feature remains pending; no current NPC proof certifies player integration.


### Selected-player native foundation — uncommitted

After verified NPC/doc commits b5551ce/4cd906c, five physics files now add an
explicit stable player-actor binding. The legacy character mirrors actual actor
pose/config/posture/vertical motion, skips independent movement/depenetration,
and rejects legacy jump/stance/respawn while selected (use real actor/body services).
Missing/suspended selected targets stop before the solver; invalid reselection
preserves binding. Explicit deselection restores legacy mode; scene replacement
clears the transient binding. Runtime input/camera adapter and save binding are
NOT implemented yet. These changes remain WIP, not a final product certificate.

A private selected-player candidate constructor stages selection before occupancy
checks, matches saved config/motor exactly, excludes only its real body and checks
other blocking geometry. A new regression reproduced backend capsule/capsule
contacts returning zero depth for identical centres. Evidence: player-binding-68c032fdb9714edda460345f32413523/actors.log.
Native collider positions and masks were correct; initial position/mask guesses
were disproved. The required foreign-overlap assertion was retained. Added exact
upright segment/radius separation with a deterministic coincident normal, plus
self-exclusion, exact coincident rejection and nonpenetrating touching controls.
Generic tilted-shape behavior remains on the prior backend contact path.

Focused latest evidence: `artifacts/phase-5/player-binding-2fbfa3589ae14aa1ac9bb9b30da9ca09/focused-checkpoint.json`.
Terminal=True, passed=True, owned session32554. Commands completed: actors:0, physics:0, lint-default:0, lint-all:0.
CPU counts: {"actors": {"passed": 15, "failed": 0, "ignored": 0}, "physics": {"passed": 102, "failed": 0, "ignored": 1}}. Initial two binding controls and default/all lint passed before
the candidate regression was added (player-binding-5e6f56dca2ad4e9a9f4687a11e5bcf7c).
No new release/workspace/GPU/native-desktop acceptance is claimed by these focused
checks. The prior508-input NPC certificate retains its historical source scope.

Next: if32554 is still live, poll that exact handle and preserve source freeze.
Then inspect focused logs/diff and integrate player input/camera/sprint/posture,
public stable handle, explicit coherent session binding/migration and both mesh
candidate preparation paths. Retain negative load, all matched P2 trajectories
and full feature/profile/public replay requirements before committing the actor
player feature. Desktop control remains stopped; no owner input is needed.


### Player adapter and v3 session — active full verification

This continuation made progress: implemented ordinary selected-player input/camera/
sprint/jump/posture/respawn over the single shared dynamics step, a public deferred
request_player_actor and next-tick PlayerSelected receipt, stable context handle,
and strict saved-session v3 with explicit null-or-reference binding. v1/v2 migrate
only from their original field sets; duplicate/missing/future fields and invalid
actor/motor/config candidates reject. Pending mesh preparation retains selected
intent and returns it in candidate metadata; final physics rebuild binds before
occupancy checks and restores event history. No model, desktop control or remote IO.

Five ordinary-loop controls cover450-tick input/sprint/diagonal/posture/jump/camera
comparison, single/batched steps, matched actual stairs/slopes, low-ceiling posture/
jump and dirty geometry, and coherent standing respawn. A real0.025m dirty-geometry
difference was reproduced in player-integration-dbdde96a8ab04f8d9b7d96a73228efe6.
The selected player now uses the existing bounded P2 overlap correction before
input, preserving jump/posture/grounded state. The original exact comparisons pass
after the fix (player-integration-fd1ed6f3b8a1499aa0920a989391ee81, terminal0).
The first normal-access test attempt needed Windows fixture access; assertions
stayed enabled. A test constructor and strict helper-type lint were corrected.

Both profiles' three public offscreen cases pass in player-public-99e9ccf0e2e8458ba371ef36b46a386e.
They cover airborne complete saved binding/body/game/camera, same/cold owners,
held-input omission,360-tick actual-camera replay with six exact PNG pairs through
three camera modes, exactly two scoped trigger enters/exits, and cold-owner loose
and source-free packed collision-only mesh preparation. Exact complete saved
payload, diagnostic pixels and actual camera pixels remain required. A mesh idle
check measured0.0000008m contact drift; it now bounds idle X by0.00001m, far below
a held input step. Saved bytes and both image comparisons stayed exact. Failed
evidence remains player-public-70165b5c1ed146f39c44edfb3d19c1f9. No fresh-process
player-save or exact future contact-warm-start trajectory claim is made.

FROZEN SOURCE: full29-command matrix is live in owned session44190, folder
`artifacts/phase-5/player-actors-final-5bf6664f7a8e446bba8dcf81f2b482ca`. Format,
both strict lint gates and default debug CPU have passed. No source/helper/asset
edits until this exact process is terminal. Docs/artifacts alone may be updated.
On terminal0 run `artifacts/phase-5/player-actors-review.py`; its chained body,
joint, event and NPC controls require29 commands/44 GPU invocations/21 distinct
cases per profile and final selected-player raw state/query/PNG/trace review.
Do not accept an intermediate chain-generated acceptance.json without final
SELECTED PLAYER REVIEW PASS and selected_player_cases=8/player_actor_adapter_complete=true.
The current integration is uncommitted until full evidence/diff review and any
remaining required player controls pass. Do not relabel focused proof as full
feature/profile, native-desktop or complete engine acceptance.

Next: poll44190, review any failure, run the prepared raw review after terminal0,
inspect current player render(s), reconcile guide/migration/checkpoint, then local
commit and exact source/binary/evidence receipt. No push. Navigation, third-person
obstacle recovery/fade, integrated street, P6b/P6a/P7/P8 and co-op gate remain.


### Action-limit continuation pointer

Owned full verifier44190 terminal=False; 9 of29 commands completed, last cpu-headless-debug.
All completed commands passed=True. Source inputs still match frozen inputs.json.
CPU summaries observed: {"cpu-default-debug": {"passed": 755, "failed": 0, "ignored": 17}, "cpu-default-release": {"passed": 755, "failed": 0, "ignored": 17}, "cpu-asset-debug": {"passed": 760, "failed": 0, "ignored": 17}, "cpu-churn-debug": {"passed": 779, "failed": 0, "ignored": 28}, "cpu-watch-debug": {"passed": 777, "failed": 0, "ignored": 18}, "cpu-headless-debug": {"passed": 758, "failed": 0, "ignored": 17}}.
Raw review has NOT run and no final player acceptance/local commit is claimed.
If live, POLL44190 FIRST; do not restart based on file/lock/timeout or edit source.
If terminal0, run artifacts/phase-5/player-actors-review.py and require its final
SELECTED PLAYER REVIEW PASS, eight selected-player subcases and v3 metadata.
The prepared Python review chain compiles. The same-source public release
player-camera render was inspected (cube proxies, no avatar/animation acceptance).
A final source/binary/evidence diff review and checkpoint/guide reconciliation
are required before the local player commit. The full engine goal remains ACTIVE.


## Navigation static kernel: active implementation after player commit

Player milestone is committed locally as3ed677675ba2a5496e09a3aa1c88afab7c733a91;
its29-gate proof/postcommit receipt remain historical511-input evidence. This
continuation made progress by finishing/reviewing that full run, reconciling docs
and committing, then implementing the actual navigation geometry/graph kernel.

New engine_navigation crate uses only existing pinned workspace dependencies
(engine_physics/engine_scene/thiserror); Cargo.lock adds that local package only.
Physics exposes immutable synchronized static-geometry snapshots and opaque
strong-owned keys. Sensors/moving bodies are excluded from the base geometry;
invalid synchronized colliders reject. Source capture shares native shapes,
worker preparation builds private query acceleration, and shape lifetime remains
visible to the existing weak-shape native budget. Keys include ordered stable IDs,
shape ownership, pose, groups and filter. Runtime MUST also gate by scene/session
lifecycle; geometry identity alone is not an owner domain.

The sampler finds every upward triangle surface inside one native mesh (including
three distinct floors), preserves transformed normals/heights and samples convex
primitives by actual native rays. Geometry/column/surface/work caps fail explicitly.
Native capsule clearance inflates radius. Walking links simulate the P2 fixed-step
gravity/controller sequence; endpoint clearance or one long cast is insufficient
for autostep. A real1m single-cast stair attempt ended0.824m across and airborne;
that failure is preserved in nav-geometry-c34593ee9f7a472a9b6c35cbc39a440c. The
working fixed-step sequence retains all blocking/grounded/target guards. An initial
flat test endpoint was inside the next stair's inflated capsule region and was
moved to an actual clear location. Strict empty-list lint was corrected.

LayeredNavMesh builds0.25–0.5m standing-clearance columns, native-tested cardinal/
diagonal links and deterministic bounded octile A*. Short checked walking links
bridge the radius band beside traversable curbs; unsupported large profile reach
rejects explicitly instead of silently clamping it. Diagonals require real corner
connectivity. Native-controller path smoothing retains geometry ownership and
rejects paths from another mesh. Heap pops/edge visits have an actual counted
search budget; geometry sampling/queries/outer operations are separately charged.
Native BVH internals are not claimed instruction-counted. Fifty bounded path
requests are tested; this is NOT50 running NavAgents or a minimum-PC benchmark.

Seven graph cases and eight native snapshot/geometry cases pass with the full
110-case physics suite and both strict workspace/all-target lints (focused run
nav-kernel-f787eb71b49541c1a33736962944d4f7, terminal0). Cases include real wall
detours/smoothing, separate floors, sealed-room failure, actual stairs,50 shared-
budget searches, explicit capacities/work failure, boundary cells and directional
endpoints. Partial boundary coverage was reproduced red in
nav-kernel-fc811cf3aa65417cb82aa9bd501a2158. Grid-index octile uses the smallest
actual centre spacing so partial-cell A* remains admissible; a separate relaxation
reference checks route cost. A tiny elevated platform proves that falling down
cannot be used as evidence that the reverse goal link can climb up.

FROZEN SOURCE: full13-command navigation-kernel matrix is live in owned session40789:
`artifacts/phase-5/nav-kernel-final-30611654109b4b1f91da297138fa4699`.
Format, both strict lint gates and default debug CPU have passed. No source,
manifest, lockfile, test, helper or asset edits while that verifier is live.
Docs/artifacts only. After terminal0 run artifacts/phase-5/nav-kernel-review.py;
the prepared review compiles and its executable regex found32 actual test binaries
in the default log. It must check all15 named cases in all eight CPU variants,
source/log/binary hashes and both application builds. It explicitly records
runtime_navigation_complete=false/regional_update_complete=false/
nav_provider_complete=false. Do not relabel this as full navigation acceptance.

Remaining mandatory navigation work: verify the built LayeredNavMesh itself can
return from a worker thread (snapshot/source ownership is tested already), the
full NavProvider/update_region contract, stale-result publication under lifecycle
and geometry/settings versions, NavObstacle region/path invalidation, bounded
incremental search/agent steering/separation/repath scheduling, persistent goals,
public context commands/events, debug grid/path output and the closing-door/public
street controls. The current synchronous kernel find_path discards search state on
budget exhaustion; incremental runtime scheduling still needs implementation.
Then camera obstruction/recovery/fade, integrated restored native street and
P6b/P6a/P7/P8 remain. No new navigation API is exposed through GameplayContext.


### Navigation continuation at action limit

Owned verifier40789 was authoritatively polled live; completed 6 of13,
last cpu-asset-debug, all completed passed=True. Product inputs remain frozen/exact.
Observed counts: {"cpu-default-debug": {"passed": 770, "failed": 0, "ignored": 17}, "cpu-default-release": {"passed": 770, "failed": 0, "ignored": 17}, "cpu-asset-debug": {"passed": 775, "failed": 0, "ignored": 17}}.
Full proof is NOT accepted and raw review has NOT run. POLL40789 FIRST on resume;
no source changes while live. After terminal0 run artifacts/phase-5/nav-kernel-review.py
and inspect the actual source/binary scope. The review compiles and requires
engine_navigation executable hashes. Cargo.lock adds only the new local package,
with no new external dependency versions. Current source WIP is Cargo.lock,
engine_physics lib/nav_geometry module/tests, engine_navigation manifest/lib/tests;
guide/checkpoint are the documentation changes. No other files were changed.

Before accepting/committing the kernel, add/verify a built LayeredNavMesh returned
from a worker thread (source/snapshot worker isolation already passes), inspect
the final core API/edge cases and complete required checks after that change.
Then implement regional updates, lifecycle/geometry/settings stale guards,
bounded incremental searches/agents and the public runtime navigation flow.
This is progress toward the full engine goal, not completed navigation. No owner
input or desktop control is needed for the next steps.

### Unattended continuation checkpoint

Current continuation reaches the50-action task boundary after guarded local
commit/receipt. Read the services postcommit receipt and exact HEAD before new
work; do not rerun the completed matrix merely because context resumed. There
is no live verifier after91020 terminal0. Next authorized implementation is the
explicit obstacle source contract and runtime navigation/agent integration
described above. All next CPU/offscreen work is unattended; no owner clicks or
new desktop-control authorization is needed or requested. Full goal stays ACTIVE.

### Next unattended continuation

Read the current intent postcommit receipt and HEAD; both scoped milestones in
this turn have real source/log/binary proofs, not completed full navigation. The
next work is Runtime navigation ownership and the ordinary public gameplay path.
Keep the complete P5–P8 objective intact. No user action or new model is needed.
The record/replay readiness gate must run before logical input/time consumption;
empty/unavailable sources must never publish stale graphs. Cancel all profile
workers before sequential joins during runtime teardown, then release every search
and path before native source/resource cleanup. Manual actor drives need an
explicit policy versus active NavAgent intent; selected player input stays owner.
After fresh implementation, test real native50-actor steering and ordinary public
callbacks, goal/profile/obstacle edits, save/cold owners, replay and debug outputs.
No desktop control: the prior owner Escape stop remains in force.


### Navigation debug continuation at action boundary

50-action boundary reached. Owned sequential verifier76265 was last polled LIVE:
5/13 gates completed, all completed passed=True.
Current completed counts: {"cpu-default-debug": {"passed": 809, "failed": 0, "ignored": 17}, "cpu-default-release": {"passed": 809, "failed": 0, "ignored": 17}}. Source inputs are still exact.
POLL76265 FIRST next turn; retain source/test/helper/asset/manifest freeze until
terminal. The wrapper runs CPU review after all13 pass. GPU review already accepted
the current source; do not rerun it merely because context resumed. Its acceptance
and client binary/file hashes must be rechecked before any local commit.
Prepared ignored artifacts/phase-5/nav-debug-commit.py is NOT RUN and must only run
after full CPU proof plus final source/diff review and checkpoint reconciliation.
Current HEAD remains bee15d0d19dd1d9dce25f39cbc2643fa5b81b8c4. Full goal ACTIVE.
Continue independently; no owner response or desktop action is needed.


### Camera continuation at50-action boundary

Previous turn made authoritative progress: local navigation commit344b496 plus
integrated camera source and11 focused passing cases, old camera/save cases and
both strict lints. Exact focused proof logs:
artifacts/phase-5/camera-obstruction-focused-1db73e9dd7af463898227f8fe76f618d.
All six focused commands exit0. This is NOT full camera acceptance.

Current owned verifier94043 is LIVE, running the independent13-gate CPU matrix:
artifacts/phase-5/camera-obstruction-final-2c5f9ba4ba884efdb9b5feafa85d357f.
Completed gates at checkpoint:3, all completed passed=True.
POLL94043 FIRST next turn. Keep product source/tests/helpers/assets/manifests frozen
until terminal. The wrapper runs camera-obstruction-review.py after CPU success.
Its GPU diagnostic failed before CPU work; no GPU acceptance is claimed even if
this wrapper ultimately exits0. No camera commit is authorized by a CPU pass alone.

Current GPU diagnostic: artifacts/phase-5/camera-obstruction-gpu-4ac922b9b19f4e57996431aa38aa610e.
Raw analytic-reference comparison metrics:{"changed_pixels": 44, "max_channel_difference": 1}. Actual and expected
PNGs are retained under debug for visual inspection. Initially the fixture used
callback-before-step positions and a fresh default CharacterConfig; actual saved
SessionState.character/motor values differ. It now uses the CURRENT completed
motor/config and an independent plane/sphere reference against the known wall.
The mismatch fell from16413 pixels to44, but exact equality still rejects. The
remaining discrepancy must be measured/reviewed against native solver tolerance,
not bypassed or described as a pass. Source product was unchanged by these fixture
corrections. Latest GPU stage stopped in debug; release NOT RUN for this camera.

Next after CPU terminal: inspect/review actual raw frames and geometric numeric
error; finish public both-aspect/both-profile GPU acceptance, source-pending and
complete-session/rejection/reset controls, final diff and scope audit, then fresh
required gates if source changes. A narrow analytical tolerance may only be used
with measured justified native precision and independent geometric safety checks.
Keep full street/fresh-process/cooked/native/P6b/P6a/P7/P8 requirements intact.
No user action or model change is needed. No desktop control or remote writes.


### Combined camera/endpoint continuation at50-action boundary

This turn made authoritative progress: reproduced/corrected the legal tight-room
camera failure, reproduced/corrected the recorded doorway endpoint attachment bug,
passed endpoint/camera focused and strict checks, and reran all public GPU/session/
watcher/archived-state scopes at the combined source. No local camera commit yet.

Owned sequential verifier80935 was last polled LIVE. Current13-gate matrix:
artifacts/phase-5/camera-obstruction-final-6f3fe3f031a146619cc2b4425d423c99.
Completed at checkpoint:7/13, all completed passed=True.
Current counts:{"cpu-default-debug": {"passed": 825, "failed": 0, "ignored": 17}, "cpu-default-release": {"passed": 825, "failed": 0, "ignored": 17}, "cpu-asset-debug": {"passed": 830, "failed": 0, "ignored": 17}, "cpu-churn-debug": {"passed": 849, "failed": 0, "ignored": 29}}. All539 input hashes still match.
POLL80935 FIRST next turn. Keep source/tests/helpers/assets/manifests frozen until
terminal; the wrapper runs raw CPU review after all13 gates. Do not restart solely
because this turn ends. Full engine goal remains ACTIVE.

Current both-profile executions before the matrix are terminal0:
- camera-fallback-559817fa14c7483abb4136d03c934f34
- camera-obstruction-gpu-eacda24351434b7b909e632ecf14cbb0
- camera-session-095c22b1549e48e9a92a7ea625ca7f22
- camera-mesh-watch-79c7f67e7ba34ea89838feb704fb06cb
Current debug archived900-state reproduction is
camera-archived-repro-aff1abadda004c0686c35af1fb8743d1: all three cold/hot modes reach
goal in968/981/990 frames; original complete bytes were restored exactly first.
The latest six fallback/eighteen ordinary/twenty mesh raw RGBA frames byte-match
previously visually inspected corresponding frames. Four latest saved/arrival
session frames were directly inspected. No new source modifications followed.

After CPU terminal0: run camera-supplement-review.py (it now covers all FOUR
supplements, including fallback), independently inspect current raw outputs and
final code diff. It must bind the NEW CPU proof, not older equal-count source maps.
The prepared camera-core-commit.py is NOT RUN. Its exact26-file guard and all source/
binary/log/client/image hashes must pass before a local commit. Reconcile the first
checkpoint/guide entries to final verified scope before running it, then record the
postcommit receipt and clean worktree. No remote writes. Native-window/source-pending
positive branch/avatar fade application remain NOT RUN; do not claim full Phase5.

Then implement the complete public hinged street/fresh-process/cooked scenario and
remaining native exit; P6b/P6a/spatial audio/P7/P8 and co-op decision still required.
No user action, model switch or new desktop-control authorization is needed for the
next CPU/offscreen work. Prior Escape stop remains in force. All failures/evidence
are retained; no reflection helper was available in prior checks.

## Integrated regular release district result

The ordinary release passed the 15-minute 720p and 1080p neighborhood runs on
the development Windows guest. With 5,000 props and 50 moving workers, the
worst crossings were 14.48 and 15.54 ms. Each run recorded 818 changes and
passed the memory plateau check. The earlier 720p spike remains unexplained.
See the [scale checkpoint](plans/PHASE-7-scale.md#regular-release-district-recheck)
for the exact scope, raw evidence and outstanding minimum-PC run.

## Reusable animation cues and physical crate contacts

The integrated engine imports glTF/GLB clip events and preserves them in source-free
packs. The public game callback delivered one event to each of two independently
paced actors in debug and release. The street crate now emits a spatial thud at the
beginning of a solver contact. Left and right drop tests reversed the stereo energy
as expected and stayed silent at rest. Both full suites passed 982 tests, with 137
ignored in each. The three selected graphics-backed cases were run explicitly in
each profile. The fresh-checkout save-session test now creates its evidence directory.

The local receipt is `artifacts/phase-6b/clip-authoring-1795123195886/verified.json`.
`integration.json` compares the tested and merged source and fixture blobs.
The [animation plan](plans/PHASE-6B-animation.md) and [audio checkpoint](phase-6c-checkpoint.md)
give the test setup and scope. The district timing table above identifies its
earlier release executable separately. The subsequent clip-event build passed both
15-minute district runs. Its 720p and 1080p frame p99 values were 4.69 ms and
4.99 ms. The largest district crossings were 14.86 ms and 17.91 ms. Both
resolutions passed the per-tick asset and process memory checks. See the
[measured release record](plans/PHASE-7-scale.md#district-timing-with-clip-events-and-street-impacts).

## Gameplay asset requests

The gameplay callback can now request a typed handle from the running asset
server before a scene entity uses it. Games can inspect its state, read committed
data and retry a failed request after repairing a loose asset. An independent consumer of the public
`engine` crate requested a model from an empty scene, observed Pending and Ready
on ordinary gameplay ticks, and read its 12 triangles. Requests by registered
path and stable ID shared the same handle. A damaged model reported failure
while the first model stayed ready. After the loose file was repaired, a new
request succeeded, the previous handle retained its original error, and
dropping the last strong handle released the lease. The game also loaded the
model after the test removed the original source directory and reopened its pack.

Debug and release passed the consumer test, the inspector prefab placement and
undo test, and delivery of packaged clip events to two independent actors.
Each complete workspace suite passed 982 tests and listed 138 opt-in cases.
The three named graphics-backed tests were run explicitly per profile. Formatting
and strict all-target, all-feature lint passed. The integrated local receipt is
`artifacts/phase-5/game-preload-1795126474261/verified.json`; the profile logs are in its dated subdirectory.

The integrated source and test blobs match the tested branch. The merged
street game and asset tool rebuilt in release, and the public release preload
test passed again. Depot Row then recorded and replayed 54,000 fixed ticks
across a save and cold restore. Both sessions passed seven scene assertions
and reproduced the same trace and four screenshot files. The changed expectation
and wrong-boundary controls were both rejected. See `integration.json` and
`survival-verified.json` beside the preload receipt. The initial restricted
run was denied a Windows hard link while cooking its pack. The recorded
successful run used native file support.

## Viewport-aware interaction and recorded camera obstruction

The street's door and storage queries and the fixed third-person obstruction
report previously assumed a square view. Both now use the native renderer's
aspect ratio. Windowless games use their configured size. Replay captures the
ratio per tick and restores it across resizes. The public explicit-aspect
raycast remains available for games with separate camera views.

A real collider behind the third-person player moved the ray origin enough to
change the distance to the same target by more than 0.1 m between a square
and a 32:9 view. A separate 90-tick callback test changed from 4:3 to 32:9
during recording, observed a wider collision probe and reproduced every
obstruction state when replayed in a windowless world configured at 4:3.
Trace decoding also covers old square-view frames and invalid aspect ratios.
The verification runner and its per-profile receipts are under
`artifacts/phase-5/viewport-aim-1795129969091`.

Both complete suites passed 987 tests per build with 138 opt-in cases listed.
Formatting and strict lint passed. The street interaction route passed on
both builds. Each 600-tick street replay matched five PNGs byte for byte.
In a separate isolated Windows guest the portable native game recorded
383 ticks at 4:3 and 157 at 16:9. A fresh, unresized window replayed all
540 ticks without divergence. The earlier desktop driver had measured the
launcher window; its constant-ratio recording is excluded from this result.
Physical high-refresh movement and minimum-PC qualification remain open.

## Removing a wall authored in a district file

In four fresh-process tests the authored eastern wall collider stopped the player at
x = 11.432 m. The game removed the original wall with a deferred despawn,
walked through, left the district and saved in the west. A second process
loaded the snapshot, verified its bytes and the collected supplies, and
walked to x = 12.982 m with the eastern district resident. The original
wall ID was absent. The existing player-built barricade check also retained
its pixel and collision comparisons.

Debug and release each exercised loose district files and a pack with the
loose source moved aside. Each used a separate reader process. The two file
types gave the same stop and passage positions. The initial debug verifier
expected two passing tests. Cargo also selected the repaired-file regression,
so the verifier now checks all three passes and both named district receipts.
The four independent records are in
`artifacts/phase-7/presented-memory-1795132236239/frame-targets/wall-debug.json`
and `wall-release.json` in the same directory.

## Sound requests from gameplay events

A game can submit a sound or an entity-attached emitter directly in a collision,
animation or command callback. The engine preserves call order across events and
fixed updates, resolves emitters against the committed scene, and delivers each
voice result once. The two methods share a 256-request limit per tick. A game
using the older feedback hooks still receives its usual callbacks.

Three new tests passed in debug and release. They covered callback order under
both update styles, queue saturation and recovery on the next tick, actual
nonzero stereo samples, the returned voice handles and removal of a playing
emitter. The two existing tests for clip and stream aliases, controls and
asset ownership also passed in both profiles.

An independent game spawned a door, queued a registered clip and an attached
emitter in the spawn callback, and removed the door in the same tick. The
fixed-step host returned the expected unavailable-device and missing-attachment
errors once each, in order, in debug and release. The probe explicitly disabled
physical output. The real mixer test covers successful sample production.
The first consumer setup omitted the required storage identity, and the second
supplied a missing base directory. The accepted probe used a game identity and
an existing isolated directory. The earlier strict-lint report flagged a test
assertion that was corrected before verification.

The candidate commit is `b899a79` and its integration commit is `006e8a6`.
The test logs and independent game are in
`artifacts/phase-5/event-audio-1795134817709-game-identity`.
See `checks.json` for the runtime checks and original startup rejection, and
`independent-results.json` for the corrected external runs. The first integrated workspace run used restricted Windows file access. Its
asset tests reported 23 failures, including denied hard-link publication and
junction creation. The logs are in `artifacts/phase-5/current-desktop-1795135170799`.
With normal local file access, the integrated workspace passed 992 tests in
each of debug and release, with 140 opt-in cases listed per profile. Formatting,
all-feature/all-target checking, strict lint and both ordinary native builds
also passed. The native suite has the resulting 14 executables and 663
fingerprinted inputs. Its receipts are under
`artifacts/phase-5/current-desktop-1795135170799-local`.

The offline Windows run finished all 68 distinct native cases. Sixty-six
passed. Both movement cases passed their diagnostics and five gameplay images,
then sampled at 32.1 frames per second on the virtual desktop. The 120 Hz
motion check requires at least 100 samples per second and failed in both builds.
The physical-display follow-up passed its setup check against 85 frozen inputs.
The full results and the two remaining cases are recorded in `reconciliation.json`
and `suite/results.json` in the same directory.

## Street sound bindings in automated play

The original cooked-loose street creation logs recorded 138 unknown sound
requests in release and 136 in debug. The native example registered the two
game cues only after constructing its shared configuration. Street callbacks in
windowless runs therefore referenced sounds the host had never registered.
The shared configuration now binds both cues to the same WAV asset. The native
game selects optional physical output and the walkthrough explicitly disables
the device while retaining the bindings. The cooked-loose fixture carries the
clip and its stable identity when present in the source.

Both profiles passed the two sound-specific graphics tests. For every observed
request, the ready clip reached device admission. Restoring a save reproduced
the player's foot-contact sequence. Dropping a crate five metres to either
side produced one impact at tick 35 per drop, with over four times the energy
on the corresponding stereo channel. The first workspace run overlapped the
debug walkthrough: Windows refused to replace its running executable during
the test build. Its failed log is preserved. The sequential workspace and street
receipts are recorded below.

All four street runs passed creation, separate-process restore, interaction
and 600-tick replay with cooked loose assets and with a pack in debug and
release. Every save matched its restore byte for byte. Each run recorded one
trigger entry, one exit and one supply. All 20 recorded/replayed frame pairs
matched byte for byte and there were zero unknown-cue warnings. The four NPC
arrivals ranged from 0.1354 to 0.1453 metres from the upstairs goal.

Evidence is in `artifacts/phase-5/street-cue-parity-1795140358008`. The sequential workspace rerun passed all seven gates. Each profile passed 995 tests with 140 opt-in cases ignored. See `sequential/gates.json` and `sequential/inputs.json`. Separately, the cooked replay
logged a bounds warning for entity zero, the static cooked floor, during
startup. Identify whether preparation is pending at that point before changing
the physics diagnostic. The create run certified the resolved floor by raycast.

## Cooked collider during startup and replacement

The street sound milestone is local commit `03572bd`. On that build an
ordinary static floor with a valid transform reported a world-bounds warning
before its cooked mesh was bound. The sync path used the same missing return
value for an absent resource and unusable geometry. The rigid-body path could
also keep a previously installed collider when presented with an unresolved
replacement. Queries could then hit geometry absent from the current scene.

The regression in `engine_physics` reproduced the original invalid count.
It exercises a standalone collider and a dynamic body through initial load,
binding, invalidation and rebinding. While waiting, a ray misses and there is
no active rigid body. After each binding the ray hits. Invalid transform
handling continues through the existing geometry checks. The runtime street
comparison uses the same loose and packed content as the earlier sound run.

The old debug loose and release packed runs each reported three erroneous
warnings across creation, restore and replay. Each corrected run reported
zero. The street resolved both cooked colliders, hit the floor with the native
ray query, restored the exact saved state in a fresh process, and replayed
600 ticks and five byte-identical frames. All seven workspace gates passed,
with 996 tests passing and 140 opt-in tests skipped per profile. The existing
invalid-transform removal and recovery test passed alongside the new pending
mesh regression. Full logs and executable hashes are in
`artifacts/phase-5/pending-mesh-1795141146828`.
