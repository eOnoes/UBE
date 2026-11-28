# Phase 2 checkpoint

ACTIVE / incomplete. Base fcea2d5; interpolation implementation commit 7e95c96; branch phase-2-feel. Owner acceptance is not recorded. Slices 1–4 (interpolation, character settings/course, eye/feet presentation and actor-preserving collision sync) are locally verified. Next is generic actions/contexts, then gamepad, generic HUD/DPI, settings and logging.

## Slice 1: verified presentation interpolation

Simulation retains the final two consecutive fixed-step world snapshots, including multi-step catch-up and zero-step render frames. Translation and scale lerp; rotation uses shortest-path slerp. Invalid/degenerate history falls back to current. Authoritative Scene and PlayerSnapshot values do not interpolate. Camera presentation blends the last two character positions while yaw/pitch remain current. Ordinary out-of-step edits display immediately. The public Scene::mark_teleported marks an entity/current descendants; reload and respawn clear relevant history. Teleport suppression persists until an ordinary next simulation step. New/despawned/reused entity handles cannot inherit unrelated poses.

Six local locked/offline Rust gates PASS: fmt, all-target check, strict Clippy, 94 regular tests, debug build and release build. Evidence: artifacts/phase-1/phase-2-interpolation-accepted-rust. One hardware-dependent GPU test remains ignored by this ordinary suite; its explicit Phase 1 result remains historical, not newly rerun here.

Native matrix: 38 distinct debug/release checks PASS after one focused correction. Artifacts/phase-2/interpolation/acceptance.json links every result. Original phase-2-interpolation-accepted-native result retains one release inspector FAIL: its immediate log check raced a delayed UI response. Inspector commands now wait up to five seconds for the matching engine acknowledgement, retaining all content assertions. Debug inspector passes in the complete run; focused release-inspector-ack passes. Do not call the raw 37/38 run an all-pass run. The earlier phase-2-interpolation-native 38/38 pass remains evidence before extending motion capture.

Native movement includes a static, HUD-free public-facade scene and 72 scheduled foreground-client captures. Only the owned test window client rectangle is captured; PNG encoding happens after sampling. Horizontal geometry bounds ignore tiny resting-contact texture-color noise. At about 119.9 samples/second, debug and release each show changed horizontal geometry in 70/71 consecutive pairs (98.6%); stationary horizontal range is 0 pixels. Images were visually inspected: coherent stationary cube moves left across the image while strafing right. Native captures are not a city benchmark or proof under every hardware/load condition.

Test sensitivity: temporarily forcing the renderer to use the latest camera pose produced changes in only 35/71 pairs (49.3%) at 119.95 samples/second; the same test correctly rejected it. Source bytes were restored exactly before all final Rust builds/native acceptance. Evidence: artifacts/phase-2/interpolation/negative-control. The first capture attempt failed Windows handle cleanup; the second rejected an unstable exact-pixel metric. Both failures are retained; the accepted measurement uses geometry bounds with an explicit stationary control.

No new external Rust package. engine_runtime directly uses existing glam (MIT OR Apache-2.0); final strict cargo-about HTML regeneration PASS and unchanged bundle. Capture tooling uses existing Python/Pillow and Windows APIs. No workflows changed, no pushes or remote runs. QFN weights were not loaded.

## Carry-forward

Interpolation adds at most one fixed-step of presentation latency. Snapshot extraction currently walks model entities each presentation; measure and improve alongside P3/P7 rather than claiming district-scale performance. Parent links and entity identity remain the existing world model. Teleport marks current descendants: mark after discontinuous hierarchy/transform edits. Camera eye/feet semantics, automatic collision sync and obstruction/avatars are not solved by interpolation. High-refresh capture requires a suitable active desktop; gamepad hardware and 150% DPI acceptance remain NOT RUN pending their dependent slices.


## Historical owner-requested restart WIP (resolved below)

CharacterConfig implementation is saved but NOT accepted. See upgrade-checkpoint.md for the exact source changes, gate results and first resume action. In the pre-restart run, fmt/check/Clippy pass and the workspace test gate fails on the newly added low-jump trajectory test (0.0445 m rise). Standalone physics course tests pass 15/15. No new debug/release builds or native acceptance are claimed. Do not confuse this WIP with the accepted interpolation slice above. The street blockout has not started. Eddie requested a safe pause to restart the PC.


## Slice 2: character settings and course — PASS

Implementation b14c753, following restart WIP bbe0d01. CharacterConfig/CharacterConfigError and AppConfig::with_character are public, validated before opening a window. Immutable validated settings reach initial physics, editor rebuilds, F9 reload and gameplay feedback rebuilds. Capsule dimensions, walk/sprint/stance speeds, jump, gravity/fall cap, sprint energy, autostep/slopes/snap are connected to real movement. Custom capsule height preserves initial feet location. Eye-height parameters are validated/stored; presentation wiring remains the next slice.

The saved low-jump failure was traced to Rapier's ground prediction band: departing jumps were treated as landings. The motor now preserves ascent until contact is actually descending; blocked ascent cancels vertical velocity instead of hanging at a ceiling. The original custom-jump assertion is retained and passes; a new ceiling-contact regression passes. Physics course assertions prove 20 cm curb pass, 50 cm obstacle block, disabled-autostep control, 30-degree climb, 60-degree slide, grounded stair descent and custom dimensions/gravity/fall limits. Invalid configuration fails through the public facade before a native window opens.

All six locked/offline Rust gates PASS, 105 regular tests PASS. Complete 38/38 native checks PASS in artifacts/phase-1/phase-2-character-accepted-native/results.json, covering debug/release and the 120 Hz static-scene interpolation check. Rust evidence: phase-2-character-accepted-rust. Prior phase-2-character-final-native failures are retained: release movement attempted an empty minimized-window capture, and the audio check lacked keyboard scan codes. The capture helper restores the owned window and waits for a drawable area; audio messages carry proper press/release fields. All original behavioral assertions remain.

Street lifecycle acceptance: artifacts/phase-2/character/{debug,release}-street-lifecycle/results.json, four PASS cases. Both profiles complete the curb/stair course with zero airborne descent steps and observed custom 2.5 m/s speed. Disabling autostep blocks at the same curb. Before walking, the native check edits/reverts an inspected transform, saves/reloads, and exercises game-feedback physics rebuild; the settings remain effective. All processes exit cleanly. Visually inspected the course screenshot: gold steps, green ramps, red obstacle and grey floor have coherent visible faces. Rendering uses the same generated dimensions as collision; this is original MIT procedural test content, not game art or district performance evidence.

No new external dependencies. Added MIT workspace example engine-street-blockout; public engine facade plus existing tracing-subscriber only. Strict cargo-about HTML and JSON regeneration PASS, bundle unchanged. No pushes, workflow edits, remote CI or model loading. Acceptance receipt: artifacts/phase-2/character/acceptance.json.

Remaining: eye/feet presentation and stance smoothing; actor-preserving automatic collision sync; generic actions/HUD/DPI; optional controller hardware acceptance; camera/window/render settings and logging. Third-person avatar/obstruction remain P5/P6b. Full phase and upgrade are incomplete.


## Slice 3: feet/eye presentation — PASS

107 regular Rust tests and all six local locked/offline gates PASS. Native 38/38 debug/release checks PASS; four enabled/disabled street lifecycle cases PASS after the camera changes. Evidence: artifacts/phase-1/phase-2-eye-height-accepted-rust, phase-2-eye-height-native and artifacts/phase-2/eye-height/acceptance.json (final implementation commit recorded there after commit).

First-person eye height is now feet + CharacterConfig stance eye offset. The eye offset approaches the target with an exponential 0.15-second time constant using presentation elapsed time; physics and PlayerSnapshot remain capsule-center authority. Previous stance is stored alongside previous position so interpolated feet do not jump when capsule height changes. Respawn resets stance/eye history. Shared CharacterConfig::capsule_center_height and eye_height helpers expose the same geometry interpretation through the facade. Third-person feet+1.25 m target preserves its old standing view; top-down follows feet+14 m. Configurable camera offsets remain the settings slice.

Pure tests cover stance target heights/convergence, equal elapsed time at 60/144 Hz and no stance-change interpolation bump. Existing camera tests intentionally now assert feet/eye semantics rather than center-as-eye; movement-authority checks are retained. Native captures of standing and prone were inspected: viewpoint changes with posture and coherent model faces remain visible. First eye-height gate failed Clippy on a test initializer; corrected, retained failure evidence. No new dependencies or notice changes since slice 2.

Actor-preserving automatic collider sync is next and is NOT complete. Existing rebuild paths still reset physics stance/velocity and may shift crouched/prone actors on edits/reload. The new camera presentation does not hide or solve that limitation. General actions/HUD/DPI, gamepad, settings and logging remain required before Phase 2 acceptance; P3–P8 remain pending.


## Slice 4: automatic collision synchronization — PASS

Implementation a151b66. Final six local locked/offline Rust gates PASS, 118 regular tests PASS, complete native matrix 40/40 PASS across debug/release. The matrix now includes physics_sync_smoke in both profiles. Four street lifecycle enabled/disabled cases PASS. Expanded focused collision tests PASS in both profiles, including spawning a pedestal beneath the player, receiving the corrected camera/player pose and landing when it is removed. Evidence: artifacts/phase-2/collision-sync/acceptance.json. Final Rust gates add a last test-only same-slot removal/replacement regression after native acceptance; production behavior is unchanged. Native queue/normal builds are terminal and restored.

Scene owns coalesced collider dirty batches and explicit child links. Ancestor transforms, reparenting and despawn update affected collider descendants; no-op edits add no work. Physics maps entity generations to existing handles and updates only affected geometry. Tests prove real moved/removed-wall queries, removal/replacement with reused scene slots, invalid derived-shape removal/recovery and one touched handle among 10,000 colliders. This is a functional count, not a district-scale timing benchmark. Private node access now borrows rather than cloning the node; scene-file format remains unchanged and all round-trip tests pass.

Sync retains actor stance, vertical velocity, grounded state and pending controls. Geometry replacement on debug reload explicitly retains the actor while replacing collision geometry. Respawn resets the actor without rebuilding static geometry. GameFeedback::physics_changed is deprecated and ignored. The street example intentionally exercises this compatibility no-op; its old rebuild diagnostic was renamed so the test no longer claims a rebuild occurred.

Overlap recovery tries twenty upward probes over at most 0.5 m, then eight contact-normal iterations within a total 2 m movement. Low crate and deeper normal-push cases pass; an enclosing unresolved box retains the original position and warns once. Successful corrections reset camera interpolation without resetting stance/input. Current geometry is BoxCollider and the character capsule; additional shape types need matching query/depenetration validation in P5.

A deliberately restored per-action physics rebuild causes the native queued-jump check to fail; exact source bytes were restored before normal builds and all final native runs. Evidence: negative-rebuild-control-checked. An earlier temporary control failed to compile because text writing doubled Windows CR characters; retained separately. Future byte-preserving temporary patches must use write_bytes, with finally restoration. The first normal Clippy run flagged a collapsible condition and was corrected; no error/behavior assertions were removed.

No new external dependencies, workflow changes, pushes, remote jobs or model loads. Existing notice bundle/dependency graph is unchanged. Owner acceptance remains unrecorded. R07 is resolved; generic input/context routing, optional physical-controller acceptance, generic HUD/DPI, settings/logging and later P3–P8 milestones remain incomplete.


## Slice 5: configurable actions and contexts — PASS

Implementation c9c5666. Six local locked/offline Rust gates PASS, 127 regular tests PASS. Complete 40-case native suite PASS across debug/release, plus four street lifecycle cases PASS. Expanded native actions pass repeat filtering, inspector blocking, noncapturing primary use, held-look release, game-defined blocking menu, runtime E-to-F rebind, a complete short key tap and wheel routing. The last batch-rebind duplicate-normalization fix is followed by all Rust gates and focused action reruns in both profiles; the other native cases precede that isolated fix. Exact combined evidence: artifacts/phase-2/input/acceptance.json. No failures/timeouts are relabeled as passes.

Removed the survival-specific GameAction enum/on_action and the obsolete hardcoded input_actions router. This is an intentional source-breaking migration, documented in docs/migration/phase-2.md. Engine defaults include only movement/camera actions; consumers explicitly bind game names. The action-aware fixed hook defaults to the old fixed_update, so existing fixed-update-only plugins run once per step. All local consumers use the public facade and compile. External-game migration/build is NOT RUN and no other repository was edited.

InputSystem tracks physical contributors, fixed-step edge latches, context ownership and cursor policy. A tap shorter than one step reports press/release once. Several bindings and separate gamepad devices preserve held state until their contributors release/disconnect. Analog values choose the largest absolute contributor; motor normalization preserves partial analog magnitude. Wheel values are transient bounded impulses, and duplicate batch bindings are normalized. Context changes/rebinds suppress newly exposed held inputs, single-action rebinds retain unrelated movement, focus loss cancels pending presses, and inspector remains a protected blocking overlay. Pointer sensitivity/invert-Y validate before window creation. Engine-owned physical keys, mouse buttons and wheel events are exposed without leaking winit types.

Pure tests cover edge retention, repeat, context stack, transparent overlays, protected inspector, contributor release, held rebind suppression, analog device disconnect, wheel impulses/deduplication, validation and real partial-speed motor motion. Native movement/camera, 120 Hz captures, collider sync/queued jump/reload/pedestal recovery, assets, HUD atlas and scene tests still pass under the new fixed-step hook. Physical gamepad behavior is NOT RUN: only synthetic source support exists until slice 6. No new external dependencies; the existing notice/dependency graph is unchanged. No pushes, workflow changes, remote jobs or model loads.

Still required for P2: physical controller backend/default bindings and hotplug; generic HUD/DPI; validated window/render/camera settings; logging hygiene. P3–P8 and the full upgrade remain incomplete. Owner acceptance is unrecorded.


## Slice 6: Windows controller software path — PASS; hardware — NOT RUN

Windows runtime now initializes pinned gilrs 0.11.2 with WGI after creating the native window. Initialization failure warns and leaves keyboard/mouse available; zero connected controllers is normal. Other operating systems have no physical backend in this slice. The adapter feeds engine-owned device/button/axis IDs into the existing InputSystem, preserving context/rebinding and fixed-step edge latches. Engine defaults add left-stick movement, right-stick look, South jump, left-stick sprint, East crouch, D-pad down prone, D-pad up camera, Select back/cancel. Game-specific actions remain game-owned. No gilrs API leaks through the public facade.

GamepadSettings validates finite dead zone 0..=0.95, exponent 0.25..=4 and look rate 0..=20 radians/second before window creation; defaults are 0.2 / 1.5 / 2.5. Radial stick conditioning removes drift, rescales full travel and caps diagonal magnitude. Triggers provide linear analog values plus digital hysteresis (0.75 press / 0.65 release). Backend Y is converted to engine negative-up. Rumble is disabled. Presentation-rate look reads routed values without consuming simulation edges, respects invert-Y and caps a stalled interval to 100 ms. Focus loss removes device contributors; end-of-poll observed neutral is required for rearm. Disconnect retains other devices' contributors.

Nine added regressions bring regular Rust tests to 136. All six locked/offline Rust gates PASS. The first serialized native matrix is 36 PASS / 4 FAIL, retaining both profiles' cursor permission failures (SetCursorPos/capture access denied; consequent action invalid handle). With approved desktop access and unchanged binaries, all four affected input/action cases PASS; combined distinct native coverage is 40/40 PASS. Four street enabled/disabled lifecycle cases also PASS. Native WGI initialization is recorded in every matrix launch with connected=0; no attached-controller movement, hot-plug, initial-held connection or sleep/resume acceptance is claimed. Synthetic tests exercise production gilrs event dispatch, axis signs, hat reversal, trigger values/hysteresis, short taps, focus/neutral, contexts, rebind, separate contributors and 60/144 Hz look equivalence. Existing real partial-analog motor test still passes. Render capture inspected: coherent textured geometry remains visible. Exact combined receipt and source hashes: artifacts/phase-2/gamepad/acceptance.json.

Both strict cargo-about generation commands PASS. Refreshed Windows notices contain 206 external packages / 45 nonempty license-text groups; the bundled asset/font suffix is unchanged and full font text is present after whitespace normalization. The source license remains MIT; gilrs/gilrs-core/fnv/vec_map offer MIT/Apache-2.0 alternatives. Validation receipt: artifacts/phase-2/gamepad/notices-verification.json. API/setup/migration/license docs and changelog updated. Sources used: https://docs.rs/crate/gilrs/0.11.2 and pinned local registry sources for gilrs 0.11.2 / gilrs-core 0.6.8. A failed web fetch was not treated as evidence for platform bugs.

Lessons: native cursor tests require Windows desktop access; preserve access-denied runs and rerun affected cases without weakening assertions. A direct font-text substring fails on HTML wrapping; check unescaped whitespace-normalized complete text and unchanged attribution suffix. Do not equate synthetic adapter events or zero-controller startup with physical hardware acceptance. All queues terminal, normal binaries built. No pushes, workflows, remote jobs, paid services or model loads. Owner acceptance unrecorded. P2 and full upgrade remain incomplete. Next: slice 7 generic HUD/display scaling; later settings/logging and P3–P8 remain required.


## Slice 7 work in progress (superseded by acceptance when recorded below)

Previous goal turn was progress: controller implementation a798ff1 and verified receipts. Current generic HudModel/Panel/Meter/ColorRole/Toast replacement, physical DPI/point/time integration and validated user UI scale are implemented but NOT YET accepted. All 145 regular tests pass; latest debug build passes. A release rebuild was mistakenly started during an owned native queue and hit a Windows executable lock. Diagnostic phase-2-hud-native contains mixed pre/post-height-fix binaries and MUST NOT be used for final acceptance. Wait for owned native session 45721 to end, then run final verify_local and a fresh entire serialized native matrix plus street cases. No other native queue may overlap.

Added an OS-released nonblocking wrapper lock to verify_local/run_native; actual subprocess test proves concurrent access rejected and subsequent acquisition succeeds (artifacts/phase-2/hud/verification-lock.json). Standalone desktop scripts still require serialized orchestration. Prompt clipping was spotted in a 150% screenshot, fixed by taller prompt/notice bounds and covered by an actual galley-vs-clip regression. Initial user zoom must initialize egui options before the first pass; scheduled set_zoom_factor derives its viewport from prior input, which does not yet exist. Exact raw viewport sizes are asserted before Context::content_rect's documented round_ui grid rounding; no sizing assertion was removed.

Diagnostic oversized-texture failure exposed a pre-existing oracle gap: once its sole cube was rejected, the old survival HUD supplied enough global image variation to pass a geometry-only check. The fixture now retains a separate larger valid textured reference and the existing geometry-variation threshold is preserved; an added green-logo check outside the HUD explicitly requires surviving geometry. This is a verification repair prompted by actual evidence, not acceptance of missing geometry. All earlier failed artifacts retained. Do not claim final native acceptance yet. Full P2/goal remain incomplete; settings/logging and P3–P8 remain outstanding.


## Slice 7: generic HUD and scaled UI — PASS locally; real monitor transition — NOT RUN

GameHud is removed in favor of renderer-neutral HudModel, HudPanel, HudMeter, HudColorRole, HudToast and existing HudSlot. GamePlugin::hud defaults to empty. Application-owned panel titles/lines/meters, selected slots, prompt, crosshair and timed notices replace survival fields/canned branding. Meter fractions sanitize nonfinite/invalid ranges. Panels adapt to available logical width, text ellipsizes, overflow is bounded/indicated, and slot windows retain selection. Eight panels / six lines / four meters, sixteen visible slots and eight tracked/three displayed notices are bounded; tiny viewports use a compact first-panel title. Timed notice IDs use monotonic first-observation time; they expire even while inspector presentation replaces the HUD. These are informational overlays, not clickable game menus.

NativeWindow exposes scale_factor; platform emits ScaleFactorChanged and runtime redraws/reads native scale each frame. Shared UiContext supplies logical point dimensions, root viewport native_pixels_per_point and real monotonic time. egui-wgpu continues using FullOutput.pixels_per_point once. AppConfig::with_ui_scale is a deliberate accessibility setting (finite 0.5..=3, validated before native startup), multiplied by actual native DPI. Tests drive native scale changes 1/1.5/2/1 with user factors 1/1.5 and assert raw viewport dimensions, output scale and explicit time. Initial zoom initializes context options before its first pass; scheduled zoom uses a prior viewport and was unsuitable before one exists. Context::content_rect rounds to its UI grid; exact dimensions are verified on the underlying input content rect.

Final six locked/offline Rust gates PASS / 145 regular tests PASS. Final native matrix is 41 PASS / 1 release physics-sync FAIL, preserved. That failure missed inspector close and left its game-input blocking overlay active. A focused followup proved Windows denied programmatic foreground focus. Native driver now performs a normal title-bar click only on its Popen-owned fixture when needed, confirms foreground focus, then waits for inspector transition acknowledgments. No physics assertions were relaxed and no production code changed after final builds. Two consecutive release and one debug physics checks PASS with this driver. Combined distinct final native coverage is 42/42, including the new HUD scaling script in both profiles; four street enabled/disabled lifecycle cases also PASS. Source hashes prove final engine inputs remained unchanged. Exact receipts: artifacts/phase-2/hud/acceptance.json and focused-followups/results.json. Physical-controller acceptance remains NOT RUN.

Native scale receipts record actual Windows scale 1.0 and UI multipliers 1/1.5. Both profiles measure a 175 px meter at 100% and 262 px at 150% (ratio 1.4971), with 800x600 responsive captures, inspector swap, timed notice expiry while hidden and resize restoration. Both notice pixel counts reach zero after expiry. Shared HUD/inspector minimize/restore checks remain in the complete matrix. The 150% compact capture was inspected: panel labels, calibration meter, prompt and slots fit; scene geometry remains visible. Actual cross-monitor/Windows 150% transition is NOT RUN; software input-DPI tests and effective-size native rendering are distinct evidence. Prompt clipping seen in the first screenshot was fixed with taller prompt/notice bounds and an actual text-galley-vs-clip regression, not a weaker image assertion.

Diagnostic mixed-build/native artifacts are excluded from acceptance. A rebuild mistakenly overlapped an owned native executable and failed with Windows file locking. Added a nonblocking OS lock to build/native wrappers; independent subprocess test proves a concurrent wrapper is rejected and the lock releases. Standalone desktop scripts still require serialized orchestration. Another diagnostic failure exposed an old oversized-texture oracle gap: after the sole model was skipped, a large survival HUD could satisfy image variation. The fixture now retains a separate larger valid textured model; the original geometry-variation threshold is retained and a new green-logo check outside the HUD requires actual surviving geometry. Both final oversized-texture checks PASS. All failed artifacts remain separate.

Public-facade consumers, creating-a-game, migration and CHANGELOG are updated together. External-game build/migration is NOT RUN; no other repository changed. No new external dependency, asset license or notice graph change; controller-era 206-package/45-group Windows notice bundle remains applicable. No pushes, workflow edits, remote jobs, paid services, deployment or model loads. All owned queues terminal, normal binaries built. Owner acceptance unrecorded. P2 and full upgrade remain incomplete. Next: slice 8 validated window/render/camera settings, then logging hygiene/full P2 audit; P3–P8 and deferred co-op remain outstanding.


## Slice 8: startup window/render/camera settings — PASS locally

Backend-neutral WindowSettings/WindowMode, RenderSettings/PresentPreference and CameraConfig now pass through AppConfig into real native window attributes, surface configuration and camera projection. AppConfig::new still supplies title independently. Logical size 800x600/resizable/windowed and automatic-vsync intent remain defaults; maximized and current-monitor borderless fullscreen are available. Render clear is linear RGBA. Only surface-supported present modes are configured: Vsync prefers FifoRelaxed/Fifo, Uncapped Immediate/Mailbox/Fifo, Mailbox Mailbox/Fifo. PresentationStatus exposes actual/requested engine-owned modes and intent fallback through an optional GamePlugin::on_presentation_ready startup callback; lifecycle logs retain the same status. No backend enums enter the facade. These are startup settings, not live settings menus/display-mode changes.

FOV/near/far and player-yaw-local third-person target offset/distance plus top-down height reach all camera modes and interpolated output. Default far plane changes from 100 to 500 m. ValidatedCameraConfig carries a proof across internal crate boundaries; no new user-configuration expect/panic path was introduced. Core settings and UI/character/input validation run before window creation. Logical dimensions are 1..=8192; actual physical surface extents are additionally checked against the active device texture dimension at startup/resize before allocation. Oversized extents return a contextual error, and low-level resize now returns Result. Camera/clear ranges and migration are documented in creating-a-game.md and migration/phase-2.md; their bounds are sanity checks rather than world-precision/performance guarantees.

All six locked/offline Rust gates PASS, 155 regular tests PASS. Complete serialized native matrix is 44/44 PASS across debug/release, including new permanent settings_smoke. Each profile runs fifteen actual-window/GPU cases: default/custom size and resize style, borderless, maximized, uncapped/mailbox actual selection, wide FOV, near rejection, far default/rejection, third-person near/far/offset and top-down low/high. Four street lifecycle enabled/disabled cases PASS. Exact receipts and source hashes: artifacts/phase-2/settings/acceptance.json. All engine/tool input hashes remain unchanged during the final matrix and street runs. First Rust attempt stopped on a collapsible-condition Clippy error; corrected and failed artifacts preserved. No assertions were removed.

Native receipts on the current PC record default 800x600, custom 960x540 with resize style disabled and corner RGB [137,44,56]; default RGB remains [63,108,149]. Borderless client is 5120x1440 and maximized 5120x1369 on this desktop. Vsync selects Fifo, Uncapped Immediate and requested Mailbox is supported. Fifo-only fallback and empty capabilities are independently tested in the actual selection function; unsupported modes are never blindly configured. Widening vertical FOV from 45 to 90 degrees changes retained-logo width 115 -> 47 px (0.4087). A model about 156 m from the camera renders at the default far=500 and disappears at far=100; near=10 clips the close model. Third-person distance 2 -> 8 gives width ratio 0.5595, target offset shifts framing left, top-down height 8 -> 16 gives width ratio 0.4433. Inspected third-offset capture: coherent textured geometry with the intended shifted framing. These are functional tiny-scene proofs, not city/minimum-hardware benchmarks. Physical-controller and actual cross-monitor DPI acceptance remain NOT RUN.

Only local engine_core dependency edges were added to platform/render. Strict Windows cargo-about HTML/JSON generation PASS: 206 external packages / 45 groups, HTML unchanged. No external package or asset/license change. No pushes, workflow edits, remote runs, deployments, paid services or model loads. All native/build/notice queues are terminal, normal debug/release binaries built. Owner acceptance unrecorded. P2/full upgrade remain incomplete; logging/full P2 audit and P3–P8 remain required.

Next slice preparation: root tracing-subscriber currently enables fmt only. Install EnvFilter in all four examples, keep lifecycle/asset failures at info/warn and move raw input, movement/footstep, editor event and periodic frame diagnostics to debug/trace. Native scripts and reference benchmark must explicitly request targeted engine diagnostics rather than relying on noisy defaults; add one shared per-child environment helper (preserve fixture-specific overrides, avoid module-import global mutation). Existing physics inspector acknowledgments need those logs. Add actual default-vs-diagnostic native logging acceptance, update migration/setup docs, regenerate notices if EnvFilter adds external packages, then audit the full P2 checklist before changing its status. Do not rebuild during any native queue; use the OS wrapper lock and wait for owned handles to terminate. Current model remains sufficient.


## Slice 9: logging, documentation and final integration — PASS locally

All four examples install EnvFilter with an info fallback when RUST_LOG is unset or invalid. Engine subscriber ownership stays with the embedding application. Input/character/stance/jump/sprint/footstep/editor-event/surface-resize and periodic frame diagnostics are debug; raw keyboard/mouse receipt is trace. Startup/shutdown/window/renderer settings, scene save/load and warnings retain their levels. Repeating street/physics fixture samples are gated by their own debug target. A shared tools/native_env.py creates explicit per-child diagnostic environments, preserving fixture overrides and the parent's environment; nineteen native-launching helpers and the reference benchmark use it. Native smoke tools no longer depend on noisy application defaults. The normal README example's retired GameHud type was found during review and replaced with the current facade; it now propagates runtime errors. Game setup/migration docs and changelog are current.

All six local locked/offline Rust gates PASS / 155 regular tests PASS. Complete serialized final native matrix is 46/46 PASS in debug/release, four street lifecycle enabled/disabled cases PASS. This includes thirty settings subcases, four HUD-size subcases and six actual default/invalid/diagnostic logging launches. Both default and invalid-filter launches emit lifecycle records and zero position/raw-key/frame/jump diagnostics; opt-in launches record two positions, four raw-key events, one frame interval and one jump each. Exact receipt/source hashes: artifacts/phase-2/logging/acceptance.json. All native engine and tool source hashes match the final run inputs. No engine source changes were made during the native queue. All owned build/native/notice processes are terminal and normal binaries remain built.

The reference benchmark explicitly captures diagnostics after this change: three complete intervals, approximately 119.97 FPS / 8.335 ms on the current RTX 4080 SUPER, DX12, 1280x720, vsync, two-cube reference scene. This validates log collection and a tiny scene; it does not prove district performance or the 32 GB / 8 GB / Ryzen 5 target. Receipt: artifacts/phase-2/logging/reference-benchmark/results.json. Native movement captures in both profiles remain 70/71 changed geometry pairs (98.59%), zero stationary horizontal drift and about 119.98/119.84 samples/sec. The historical deliberately stepped negative control remains 35/71 (49.30%). HUD-size meter ratio remains 262/175 = 1.4971 with notice expiry while hidden, atlas toggling and resize/minimize restoration checked.

EnvFilter adds four resolved lockfile entries, of which three appear in the active Windows notice report: matchers 0.2.0 (MIT), regex-automata 0.4.18 and regex-syntax 0.8.11 (MIT OR Apache-2.0). aho-corasick is resolved but inactive in that report. Strict cargo-about HTML/JSON generation PASS, 209 Windows external packages / 46 nonempty license-text groups; full bundled font text/asset attribution is retained. No license-policy changes, paid dependencies, Actions/workflow edits, pushes, external messages, deployment or model loads occurred. Owner acceptance and external-game migration/build are unrecorded/NOT RUN.

## Phase 2 completion audit — locally verified software milestone

The audit checks the complete reconciled nine-slice plan against the current Rust test output, final native JSONs and street cases, with source-level checks of snapshot rotation, character wiring and actual ramp/stair assertions. It does not treat a matching test name alone as completion. Machine-readable matrix: artifacts/phase-2/phase-2-audit.json. The prior goal turn was progress (settings implementation d841030); this turn adds verified logging and closes remaining documentation drift. Full upgrade goal remains ACTIVE.

| Requirement | Result and current evidence |
| --- | --- |
| 1. Per-step history, interpolation, teleports/reload/generations, camera authority | PASS: endpoint/slerp/catch-up/zero-step/discontinuity tests and both final 120 Hz static-geometry captures; historical stepped negative control retained. |
| 2. Validated character settings and real curb/wall/ramp/stair trajectories | PASS: 0.2 m curb/0.5 m wall, 30/60 degree ramp tests, zero-airborne descending stairs, valid/invalid/disabled-feature checks and four native street lifecycle controls. |
| 3. Feet/eye coordinates, stance smoothing and both cameras | PASS: equal elapsed time at differing refresh rates, no capsule-height interpolation bump, native camera/stance checks. |
| 4. Actor-preserving collider sync, overlap, respawn and F9 lifecycle | PASS: actual moved/removed/reparented colliders, one handle among 10,000, bounded depenetration/unresolved handling, current native queued-jump/ascent/fall/posture/reload/pedestal cases. |
| 5. Generic actions, contributors, edge latches, repeats, contexts and rebinding | PASS: pure source-state tests and both current action fixtures (menu/inspector blocking, short tap, E-to-F rebind, wheel, primary use/cursor release). No game-action names remain in generic input defaults. |
| 6. Optional controller backend | PASS software: pinned WGI integration, synthetic actual-adapter event dispatch/conditioning/focus/disconnect, absent-controller launches. Attached controller/hotplug/sleep-resume NOT RUN, as expressly permitted by optional D5 scope. |
| 7. Generic HUD, timed notices, shared atlas and display scaling | PASS software: point/native-DPI/time tests, actual 100/150% effective-size captures, text-galley clipping guard, notices expiring while inspector hides HUD, atlas/minimize/restore checks. Real cross-monitor OS-DPI transition NOT RUN; not conflated with UI multiplier. |
| 8. Window/render/camera settings and supported presentation | PASS: startup validation and thirty actual native attribute/GPU cases, including clear/FOV/near/far/third-person offset/distance/top-down height; supported-only selection/fallback unit cases. |
| 9. Quiet defaults, opt-in diagnostics and migration | PASS: six actual logging cases, reference collector, four compiled facade consumers and updated README/setup/migration/changelog. External game repository/build NOT RUN. |

P2's local software finish line is met; this does not certify optional hardware or owner acceptance. Remaining limitations are carried forward: interpolation has one fixed-step presentation latency; render extraction/snapshot costs need district measurement; current character collision is capsule/static boxes; third-person avatar/animation and camera obstruction remain planned P6b/P5 dependencies; HUD is bounded informational presentation; settings/rebind persistence and live menus remain later game/save/tool work. Minimum target hardware remains unverified. No requirement for P3–P8 is treated as complete here.

Next: create phase-3-assets from this verified branch after the local checkpoint commit, read the full asset section and re-baseline current engine_assets/ModelRegistry/renderer ownership. Write docs/plans/PHASE-3-assets.md with the entire P3 contract before coding its first slice. Preserve the original root-resolution/virtual-path, 128-bit sidecar identity/registry, asynchronous typed handles/CPU loaders/main-thread budgeted upload/lifetime, glTF hierarchy/material/instancing/culling, cooking/pack and sustained churn requirements. Reconcile original plan numbering (its P3 prerequisite calls dependency-license policy D9 while its decisions table uses D9 for shading) against existing about.toml/MIT policy. The supplied Step 0 approval pause is a reference process suggestion; Eddie has already authorized the full upgrade, so no repeated permission gate is needed. The goal remains incomplete until all later milestones and their evidence are handled.

## Corrective native-input focus gate (in progress, 2026-11-16)

Baselinebaea2354e97d142eadde1775a7c1162e93a62425. Previous turn PROGRESS: legal deep-hierarchy crash corrected/verified, actual partial native failures preserved, P4 brief prepared without bypassing P3. Follow-up on the actual Focused(false) then F5 trace reproduced a separate bug through the real EngineApplication dispatcher: an unfocused queued save overwrites an isolated existing scene file. Red proof artifacts/phase-2/focus-red/test.log, test exit101/assertion on changed file bytes. Add canonical native focus state seeded from the window/on Focused; ignore keyboard/button/wheel/raw-motion while unfocused before inspector/actions/cursor dispatch, and require focus for cursor capture. Preserve fixed gameplay/programmatic/headless input, lifecycle events, gamepad focus policy and fresh input after regain. Test actual save preservation/focused save, movement/view/discarded-input controls, startup/lifecycle and programmatic no-window gameplay, then complete local matrix/public regressions. No native windows/device until new availability; prior PC idle/manual questions were answered/used and owner was told PC is free. P3 native/P4 entry/full-engine gates remain open; no permission/security/API/data-format/dependency change.

## Corrective native-input focus gate (locally verified, 2026-11-16)

Baselinebaea2354e97d142eadde1775a7c1162e93a62425, phase-8-replay-foundation. Previous goal turn PROGRESS: legal deep-hierarchy crash fixed/verified, native partial/failure evidence preserved, P4 design prepared. This turn PROGRESS: followed the real Focused(false)/F5 trace, reproduced the existing-file overwrite through the actual app dispatcher, corrected focus routing and completed full local/standalone regressions. Full engine/P3-native/P4/G12 remain ACTIVE/incomplete; current model sufficient. Owner was previously told PC can be used normally; no desktop windows or physical devices were opened this turn.

- [x] Red regression compiles and fails on actual changed file bytes: create isolated existing workspace scene, focus/open inspector, lose focus, deliver native F5. The pre-fix application saves over the file. Evidence:artifacts/phase-2/focus-red/{results.json,test.log}, exit101 with the intended preservation assertion, not a compile failure. This matches the earlier real native event ordering; no screenshot was needed to invent the bug.
- [x] EngineApplication has private focus state, inactive before startup, seeded from NativeWindow::has_focus on Resumed and updated on Focused. Keyboard, mouse button, wheel and raw-motion events are ignored while unfocused before input state, inspector commands or cursor handling. Error/close/resize/redraw/lifecycle dispatch is preserved. Cursor capture additionally requires focus. Controller backend initialization uses the same state; existing focus-loss clearing, camera release and controller disarming remain.
- [x] Discarded background events do not revive on focus regain. Debug inspector visibility remains unchanged by ignored shortcuts. The same F5 saves a valid scene4 after focus returns, so save functionality is retained. Fresh focused keyboard/mouse movement/view and releases work normally. Fixed gameplay/physics/tick progression and explicitly routed programmatic InputSystem/headless replay remain usable without native focus; there is no automatic simulation pause. Relative native pointer capture still requires focus.
- [x] Four new ordinary tests drive the actual application handler: isolated file preservation plus focused-save/ignored inspector toggle; keyboard/button/wheel/motion discard with exact real-physics player control, no ghost input after regain and fresh positive movement/view/release; direct programmatic movement and five game ticks without native focus; inactive startup input and live resize/close lifecycle. Test fixture workspace saves are confined to its guarded owned directory. Existing ordinary respawn/cadence/collision tests unchanged and all seven focused gameplay-step cases PASS.
- [x] Thirty local Rust gates PASS across default/cook/watch/churn/headless:457/15,463/16,475/16,477/20,460/15 passed/ignored; zero failures. Release headless runtime141/3 and sandbox5/0 PASS. Standalone feature-only binaries pass32 public game-runner,30 ERROR-log and18 hierarchy CPU cases (80 total); same12000-parent case remains stack safe. No API/scene/trace/asset/pack or dependency/manifest/lock change.
- [x] Existing29-process CPU movement,10-process ordinary/live comparison,8-process internal screenshot/24PNG/two-negative proof, source-free pack and captured-root/readiness/seed proofs PASS. Eight instancing executions/32pixel comparisons retain5000props under200draws and zero steady staging growth. All12 legacy/controlled/spatial PCM WAVs byte-identical tobaea235 evidence. Fourteen native-parser and two feature-off guards PASS; parser checks stop before platform startup. No fresh windowed, physical controller/device/listening/soak or minimum-PC certification.
- [x] All396 frozen repository inputs unchanged through final queue/audit; only this checkpoint and the P3 status cross-reference changed afterward. Eight final executable hashes and exact public-report build identities retained. Same423 locked package/version/source entries, shipping/headless feature isolation and strict normalized-identical regenerated notices. Public setup/migration/changelog document ignored background input, trusted routing/lifecycle behavior and outstanding native requirements. Source/diff review PASS; no existing test weakened or safety/desktop/focus guard bypassed.
- [ ] Next: restore a working desktop-control/steady-foreground path, obtain current availability, and complete the still-open serialized P3 native suite/modular walkthrough. The focus gate prevents unintended background actions; it does not establish why Windows lost focus or repair disconnected desktop tooling. Do not re-label the earlier partial background F5 write as successful focused native input acceptance. All earlier idle/manual questions were answered and used; none is a current unanswered approval request. Preserve the P3 integration gate and prepared P4 brief.
- [ ] World/components/hierarchy cache/identity/prefabs/transactional saves/settings, expanded gameplay physics/navigation, lighting/animation, remaining audio acceptance, district performance/target PC and authoring/shipping remain required. Co-op later. No desktop focus/input action, model service, external message, push/Actions/workflow edit, deployment/spending/access change this turn. Full goal remains ACTIVE/incomplete.

Evidence:artifacts/phase-2/focus-final/{inputs,frozen-check,queue,source-review,dependency-review,acceptance,cli-guards,feature-off-guards,standalone-builds}.json; shipping/headless-active-features.txt/notices.html; public/logs-public/hierarchy/native/screenshots/instancing/gpu/runs receipts; packed-v3/results.json; PCM groups/release logs. Matrices:artifacts/phase-1/focus-final-{default,cook,watch,churn,headless}-rust/{results.json,1.log..6.log}. Red/focused evidence:focus-red andfocus-first. Local commit/postcommit receipt follows in acceptance.json.

## Controller disconnect during movement and rebinding

On the Windows input path, an axis event used to create a controller entry
even after a disconnect had removed it. A late neutral sample and deflection
then moved the first-person player another 1.5 m over 30 fixed updates.
A separate case showed a disconnected controller winning a button capture
over the first press from a controller still connected in the same poll.

The router now registers devices at startup enumeration or on a connection
event. Axis and button reports from an unregistered device are ignored.
Button capture keeps the first press per device until polling finishes and
drops the removed device's entry. Existing action edges still reach the next
fixed update. The regression drives the player motor through loss and
reconnection, confirms zero forward travel while disconnected and while held
on reconnect, and recovers the original travel distance after neutral.
The controls regression confirms the remaining controller wins the capture.

Windows Gaming Input enumerated zero gamepads and zero raw game controllers
on the host. These regression cases supply synthetic events to the Windows
input adapter. Physical unplug/replug remains open. Evidence is under
`artifacts/phase-2/gamepad-reconnect-1795148180589`.

All seven workspace gates passed. The debug and release suites each passed
1,001 tests with 140 opt-in cases skipped. Four additional game-window
checks in the offline Windows guest passed: keyboard movement, mouse look
and cursor release in the sandbox game, plus action rebinding, short taps
and inspector input isolation in the mutation example, in both builds.
Both game logs identified the Windows controller backend with zero devices.

## Settings and inspector input during viewport changes

A click arriving after a native scale-change event but before redraw could
close the settings menu at the Cancel button's former position. The regression
reproduced that action on the prior runtime. Settings and inspector pointer
actions now use the last valid layout. A resize, scale change or lost focus
invalidates it. A pointer movement delivered in the gap retains its physical
coordinates until the next frame can convert them at the new scale.

The input regression draws the real settings menu, dispatches scale and resize
events separately, clicks the old painted label before redraw and clicks the
new label after redraw. The inspector regression checks an interrupted press
and wheel input. A separate pointer test checks 150% Windows scaling combined
with 125% UI zoom. All seven local workspace checks passed, with 1,004 tests
passing per profile and 141 opt-in tests skipped by the general runs.

Evidence is in `artifacts/phase-2/settings-viewport-1795154246097`. The full native suite ran all 68 cases on the frozen build. Sixty-six passed.
Release and debug movement each passed five gameplay images and sampled at
32.1 Hz on the guest display, below the 100 Hz acceptance threshold. The
physical follow-up verified its 85 frozen inputs. See
`native-reconciliation.json` for case identities and input hashes.

A first Lookdev probe waited for a console message the example did not emit.
A fresh guest then verified the visible menu directly in release and debug.
At 96 DPI, the test opened settings at 640 × 480 and resized the client to
960 × 720. Clicking (486, 317), the old Cancel location, kept the expanded
menu visible. Clicking its new location at (646, 606) returned to the dusk
street. Each profile saved five screenshots. Independent image analysis
matched the measured panel coverage and executable hash in both profiles.
See `resize-verified.json` and `resize-only/result` for the original images.

A read-only host inventory found one active 5120 × 1440 display at 100%
scaling, zero enumerated gamepads and zero raw game controllers. A physical
cross-monitor DPI transition, controller use and high-refresh observation
remain open.

### Guarded high-refresh capture on the frozen movement builds

The capture now verifies that the window belongs to the launched fixture and
that its foreground client stays at the same coordinates and clear of visible
overlapping windows before and after each screen copy. In a private Windows
desktop, a 24 × 24 always-on-top window covered part of the game without
taking focus. Both profiles rejected that sample. With the overlay removed,
all 16 stationary samples had identical horizontal bounds (248–344 px).
Across 72 moving samples, release showed 44 distinct visible positions and
debug showed 45. The fixture left view during the longer low-cadence
sequence. Both runs measured 32.0 samples/s. The 100 samples/s minimum and
the movement continuity threshold are unchanged. Reading directly from the
window device context in a separate trial returned stale images despite a
119.98 Hz sampling rate; the shipped check samples the presented desktop.

Windows reported 119.97 Hz over HDMI on the physical Odyssey G95NC. The
idle host could not confirm an exposed test window in either of two positions
and produced no physical motion sample. Physical cadence and the by-eye
curb and stair assessment remain open. Evidence is under
`artifacts/phase-2/host-motion-1795155828517`: see `display.txt`,
`on-screen/release/visibility.json`, `presented-sequence/result`, and
`presented-sequence-verified.json`. The guarded physical follow-up linked
from the upgrade goal checks the previous 66 passes, 85 frozen suite inputs,
and the new capture tool and bootstrap hashes before launch. Its preflight
and bootstrap import check passed. All 22 Python tool tests passed.

### Physical curb and stair observation

The by-eye walkthrough opens the original release and debug street-course
executables. The operator holds W for about five seconds to cross the gold
curb and stairs, releases W after the descent, and closes the game with X.
The console then records smooth, judder, unsure, or a skipped observation.
Each run uses a temporary copy of the assets and an isolated player profile.

The tool keeps the native curb and stair events, player snapshots, executable
hash and Windows display readings. It queries the monitor carrying the
game’s foreground window at the sampled positions. A visual pass requires
a completed route and a definite smooth observation on a local 120 or 144 Hz
display. A definite report of judder on that route fails. An incomplete walk,
a remote session, a missing or changing display, a different refresh rate,
or a skipped observation yields an inconclusive result. The automated
frame-difference results remain separate.

The local launcher is `artifacts/phase-2/settings-viewport-1795154246097/physical-street/UBE Observe Street.cmd`.
Its preflight checked both executables, 78 frozen assets and the observation
tools. The maintained entry point for a source build is
`python tools/street_observation.py --executable target/release/engine-street-blockout.exe --assets assets --output-root artifacts/phase-2/street-observation`.

In a fresh offline guest, the launcher recorded both games going from
z = 6.0 beyond z = −4.5, with the curb event preceding the stair event and
zero airborne descent steps. Each recorded 20 player snapshots. Windows
reported a remote display at 32 Hz and both visual results stayed
inconclusive. An earlier rehearsal closed before the curb and correctly
recorded an incomplete route. All 25 Python tool tests passed. The first
wrapper rehearsal failed in the guest driver’s command quoting before
launch. The corrected Windows launch is recorded in
`artifacts/phase-2/street-observer-1795158727391/launcher/result` and `launcher-verified.json`
under `artifacts/phase-2/street-observer-1795158727391`. Physical high-refresh
observation remains open.
