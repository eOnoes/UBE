# Phase 2: movement, cameras and configurable game input

Status: locally verified software milestone through slices 1–9. Final evidence: 155 Rust tests/six gates, 46 native checks, four street cases and phase-2-audit.json. Optional controller/real-monitor hardware and owner acceptance remain unrecorded; see phase-2-checkpoint.md. Full-build authorization is already provided by Eddie; reference-plan approval pauses do not create new owner requirements.

## Observable result

A public-facade application walks a small street with curbs/stairs, smoothly follows the player with either camera, keeps character state while colliders change, and defines/rebinds its own actions and HUD without editing engine crates. Third-person is the priority, with first-person retained. Character mesh/animation and camera obstruction are tracked dependencies in P5/P6b; this phase must not imply they already exist.

## Historical pre-Phase-2 baseline and reconciliations

These bullets describe the original starting point; current outcomes are in the slice resolutions and final checkpoint.

- Simulation::advance_with currently calls gameplay and the optional scene callback at 60 Hz. model_transforms extracts only the current world matrix. Render presentation does not interpolate.
- CameraController owns a position currently used as the physical capsule center despite its historical eye-position name. Fix that distinction explicitly; never add eye height twice. Rebuild camera presentation from feet plus the stance eye offset.
- PhysicsWorld::from_scene builds static boxes and a standing capsule. finish_game_feedback and inspector/reload paths rebuild it, losing actor state. Replace ordinary collider edits with incremental synchronization. Full scene replacement has its own defined reset/remap boundary.
- Input has a fixed Key enum, GameAction routing and game-specific GameHud. Preserve native input regression coverage while migrating consumers through the engine facade.
- The shared UiContext exists, but uses pixel dimensions directly; time and native display scaling must be added.
- All native tools share a desktop and must run sequentially, including controller and camera checks.
- D5 default: implement rebindable keyboard/mouse and optional gamepad support as recommended by the supplied plan. No controller-attached acceptance is claimed without hardware. Existing MIT engine license remains; no paid dependency or public deployment.
- Do not copy the brief's ambiguous snapshot rule literally: rotate previous/current immediately before each actual fixed step, so after multiple catch-up steps the pair represents the final two consecutive simulation states. Frames with zero steps retain that pair.
- Teleport suppression must cover descendant world transforms and the entire rendered interval until a new ordinary step; clearing a flag on a single 120 Hz frame would smear the next zero-step frame. Reload clears both snapshot histories, including reused handles.

## Reviewable implementation slices

### 1. Presentation interpolation

Files: engine_scene/src/lib.rs, engine_runtime/src/simulation.rs, a new engine_runtime/src/interpolation.rs, engine_runtime/src/camera_controller.rs, engine_runtime/src/lib.rs, engine_runtime/Cargo.toml only if the existing workspace glam dependency is used, public facade exports as needed, tools/movement_smoke.py.

Scene::mark_teleported(Entity) -> bool records a discontinuity; Simulation consumes it at the step boundary and invalidates the affected entity/descendant history. Scene identity remains generational. Previous/current world snapshots belong to Simulation, not serialized SceneDocument. Preserve current model_transforms for asset discovery and provide interpolated render extraction separately. Decompose valid world transforms into translation/rotation/scale; lerp translation/scale and shortest-path slerp rotation; fall back to current matrix for missing, nonfinite or degenerate history. No panic on derived transform failure. Alpha is bounded remainder / SIMULATION_STEP. Camera presentation interpolates the last two physical positions while mouse look stays per-frame. Respawn resets both player positions.

Tests: exact endpoints, halfway motion, shortest rotation, catch-up steps, zero-step frames, spawn/despawn, reused handles on reload, marked ancestor teleport and respawn; authoritative Scene and PlayerSnapshot remain unchanged by rendering. Native moving-image sequence must distinguish geometry motion from HUD/animation and report capture cadence; normal screenshots alone do not prove 120 Hz continuity.

### 2. Validated character configuration and curb/stair course

New engine_physics/src/character_config.rs, exported through engine_runtime and engine; wire AppConfig::with_character(CharacterConfig). Validate before opening the window via the existing RuntimeError path. Fields cover radius/stance half-heights, movement/sprint/jump/gravity/fall bounds, stamina rates, autostep height/min width, climb/slide slopes, snap distance and stance eye heights. Validate finite values, physical ranges, stance ordering and slopes; permit explicitly disabled step/snap settings.

Configure Rapier's pinned CharacterAutostep and CharacterLength API after inspecting local source. Unit course: 0.2 m curb pass, 0.5 m wall block, 30-degree ramp climb, 60-degree ramp slide and descending stairs remain grounded. Add an engine-only street_blockout example or gallery variant and native curb movement check through the public facade.

### 3. Eye height and camera presentation

Use explicit capsule-center and feet coordinates, with configurable standing/crouch/prone eye heights (1.62/1.10/0.45 m defaults). Exponential stance smoothing has an approximately 0.15-second time constant and uses elapsed presentation time, not an assumed refresh rate. Third-person and top-down offsets use feet. Test convergence, steady heights and equal elapsed time at different render rates. Retain camera cycling and mouse-release regressions.

### 4. Actor-preserving collision synchronization

Scene records physics-relevant dirty entities on collider, ancestor-transform, hierarchy and despawn mutations. Add take_physics_changes with a coalesced change-set type; efficiently include affected descendants. PhysicsWorld owns Entity-to-ColliderHandle and sync(scene, changes) updates the broad phase before each character step. Sync does not reset stance, vertical velocity or queued requests. Expose sync statistics for tests. Invalid composed colliders retain Phase 1 rejection behavior.

Respawn changes actor pose/velocity deliberately without rebuilding static geometry. Define overlap resolution: bounded upward probes then contact-normal displacement, with iteration/distance limits and one contextual warning if unresolved. Deprecate GameFeedback.physics_changed as a compatibility no-op after automatic synchronization is integrated. Test standing/crouched/prone/jumping/falling states, spawned overlap, ancestor edits/despawn and one changed handle in 10,000 colliders. F9 replacement remains a scene lifecycle event and is tested separately.

### 5. Generic actions and contexts

New input module: ActionId, InputBinding, InputMap, ActionState, InputContext and CursorPolicy, with engine-owned key/button IDs. AppConfig::with_input_map; runtime rebind supports multiple bindings. Track held contributors per action so releasing one of two bindings does not falsely release the action. Latch press/release edges until consumed by an actual fixed step, including a complete tap between steps. Ignore OS repeats; focus loss clears held state and handles cancellation. Context stack routes to the top consuming context; inspector/menu must not leak held actions on exit. Mouse sensitivity/invert-Y are configurable.

Preserve old on_action as a clearly deprecated adapter during consumer migration if practical. Introduce an action-aware fixed-update hook that has a default adapter to the existing fixed_update, avoiding silently running both hooks. No game-action bindings in the generic default map. Update mutation_check to explicitly bind its interact/primary actions and extend action_smoke for tap, context and rebinding behavior. Document the eventual removal boundary.

### 6. Optional gamepad backend

Evaluate gilrs primary docs/local pinned source and license before adding it; confirm Windows dependencies and notices. Translate hotplug/button/axis events into the same input layer. Validate dead zone/response curve; disconnect clears contributors. Pure math and synthetic-device tests run locally. Actual gamepad movement and hotplug are NOT RUN unless a controller is attached; absence must never break launch.

### 7. Generic HUD and display scaling

Replace survival-specific presentation with HudModel panels, labeled meters/color roles, slot bar, crosshair, prompt and timed toasts. Keep survival data out of engine crates; examples supply generic diagnostics. Add NativeWindow::scale_factor and ScaleFactorChanged; UiContext RawInput uses point dimensions, native_pixels_per_point and monotonic time. Do not double-apply scaling between egui and egui_wgpu. Test 100/150% layout and native captures; preserve shared atlas and minimize/restore tests. Update migration docs and examples together.

### 8. Window/render/camera settings

Expose validated WindowSettings, RenderSettings and CameraConfig through AppConfig, without leaking platform/backend types. Initial size/title/resizable/window modes; requested vs actual present mode with supported fallback; clear color; FOV/near/far (500 m default), third-person offsets/distance and top-down height. Wire all values to the real window, surface configuration and projection. Tests reject invalid values and prove projection/settings reach the backend. An uncapped mode is a measurement tool, not a default power draw increase.

### 9. Logging and migration

Move per-event/step diagnostics to debug/trace; native harnesses request the needed RUST_LOG and examples install EnvFilter. Lifecycle stays info. Add docs/migration/phase-2.md and update creating-a-game/CHANGELOG. External game code is outside this repository: provide a reviewable migration and public-facade example; do not silently modify another repository.

## Verification and completion

After each slice: fmt, all-target check, strict Clippy, tests, debug/release build; use locked/offline where dependencies are already cached. Run relevant native regressions in both profiles after runtime changes. End with the complete serialized native matrix, street/curb checks, moving capture evidence, 100/150% HUD, action/context/rebind cases and optional controller result. Save docs/phase-2-checkpoint.md with implementation commit, evidence paths, dependency/license changes, measured conditions and explicit PASS/FAIL/NOT RUN. Commit locally on phase-2-feel. No workflow edits, pushes, Actions, purchases or deployment. The full goal continues beyond this milestone.


## Slice 2 implementation notes from the current code

- Pinned Rapier is 0.36.1; CharacterAutostep uses CharacterLength::Absolute for max_height/min_width and include_dynamic_bodies false. KinematicCharacterController defaults currently have autostep None; configure the actual controller rather than only storing settings.
- Add validated CharacterConfig/CharacterConfigError in engine_physics and export them through engine_runtime/engine. AppConfig::with_character stores settings; validate in run before opening the native window, using RuntimeError's existing boxed source pattern. Do not panic during public builder calls. Preserve default PhysicsWorld::from_scene for internal compatibility and add a fallible configured constructor; internal default construction should avoid expect on public input.
- Replace physics capsule/gravity/fall constants and CameraController movement/sprint/jump/energy constants with this one config. Capsule half-heights differ by stance. Validate finite values, positive radius and physical extents, monotonic stance heights, nonnegative enabled rates/distances, gravity direction and angle ranges. Defaults must validate. Add tests for NaN/infinity/zero and valid custom settings reaching actual movement/physics, not just builder getters.
- All four runtime construction sites matter: initial scene, inspector edit, game-feedback physics/respawn and scene reload. A configured game must not revert to default movement geometry after any of them. Automatic sync replaces rebuilds in the later R07 slice.
- Street course acceptance must prove low curb pass, high obstacle block, shallow ramp climb, steep ramp slide and stair descent ground contact. Use real fixed-step trajectories, not a test of the configured fields. Add an audio-free public-facade blockout example plus sequential debug/release native curb movement acceptance. Keep geometry and controls generic; survival rules stay in the game.


## Slice 5 re-baseline notes after R07

- input_actions::game_action_for still maps E/R/B/X/Tab/F/C/1–4 directly to GameAction. Native mouse primary use is still an immediate GameAction path. Replace these defaults; consumers must bind game actions explicitly. Engine defaults retain movement, jump, sprint, stance, camera cycling and cursor/back policy.
- CameraController still stores raw Key values for held movement and bool pending stance/jump requests. Move movement to engine-owned named actions, with per-binding contributors so releasing one binding does not clear another held binding. Keep pointer look per presentation frame; cursor policy must react immediately even when no fixed step runs.
- GamePlugin has fixed_update(scene, duration, player), immediate on_action and mandatory hud. Add an action-aware hook with a default delegation to the old fixed_update, and call exactly one fixed-step hook. A compatibility action adapter must be explicitly opted into; it must not silently reinstall game-specific default bindings. Write docs/migration/phase-2.md and migrate all examples through the facade.
- The platform's engine-owned Key enum is a small subset; extend it and add wheel events as needed without leaking winit types. Binding validation and action naming must report contextual errors. Action edges survive a complete down/up tap between steps and are consumed once even during catch-up. Context transitions/focus loss must clear or cancel held contributors and prevent ghost actions when the inspector closes.
- Native physics_sync_smoke currently depends on explicit E interaction and left primary use; its fixture must bind those game actions under the new layer. Keep its posture/queued-jump/fall/reload/pedestal assertions, the 120 Hz motion regression and the 40-case matrix. Actual gamepad integration follows as slice 6; no attached-controller acceptance is claimed yet.


## Slice 5 resolution

Chose the clean migration: GameAction/on_action removed, all game actions explicitly bound. fixed_update_with_actions defaults to fixed_update exactly once. InputMap/context commands, fixed-step latching, contributor-safe rebinding, pointer settings, wheel routing and synthetic per-device gamepad sources are implemented/verified. See migration/phase-2.md and phase-2-checkpoint.md. Earlier re-baseline notes describe the pre-migration state, not current code.


## Slice 6 resolution

Windows controller software path is implemented and locally verified (136 Rust tests, six gates, combined 40 native cases and four street cases PASS). Physical hardware acceptance NOT RUN: zero connected devices. WGI adapter/conditioning/settings/defaults and exact evidence/limitations are recorded in phase-2-checkpoint.md slice 6 and artifacts/phase-2/gamepad/acceptance.json. No additional framework dependency; strict Windows notices refreshed. Slice 7 generic HUD/display scaling is next; full P2 remains incomplete.


## Slice 7 resolution

Generic HudModel data/presenter, timed notices, native DPI/point/time plumbing and validated accessibility UI scale are implemented. Local acceptance: 145 tests / six gates, combined 42 native cases and four street cases PASS. New scaling script is permanent in native matrix; actual cross-monitor and physical controller checks NOT RUN. Initial failure/driver corrections and exact combined evidence are in phase-2-checkpoint.md slice 7 and artifacts/phase-2/hud/acceptance.json. Window/render/camera settings are next; logging/full P2 audit still required.


## Slice 8 resolution

Startup window/render/camera settings are implemented and locally verified: 155 tests/six gates, complete 44 native cases (30 settings subcases) and four street cases PASS. Public status/fallback, actual native attributes and GPU framing/clip/color are evidenced in artifacts/phase-2/settings/acceptance.json and phase-2-checkpoint.md slice 8. Default far plane is 500 m. Next: logging/EnvFilter, explicit diagnostic test environments, default-quiet native acceptance and full P2 audit. Phase 2 remains incomplete.


## Slice 9 and phase closure

Logging/EnvFilter, explicit test child environments and default/invalid/diagnostic native acceptance are complete locally. Current final 155 tests/six gates, 46 native cases/four street cases and full nine-slice audit meet the software finish line. Optional attached-controller, real-monitor transition and external game build are NOT RUN; owner acceptance unrecorded. P3–P8 and the full engine goal remain incomplete. Next is the complete P3 asset re-baseline/plan under existing full-build authorization.
