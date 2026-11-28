# UBE Engine: Complete Agent Plan

**Repository:** https://github.com/eOnoes/UBE (base commit `8f651b3`)
**Purpose:** take Unbiased Bob Engine from a solid prototype (nerd 0.1) to an engine that can ship a stylized 3D survival game: a streamed neighborhood, animated NPCs that navigate, physics props, lighting with shadows and a flashlight, positional audio, managed assets and reliable saves. Online co-op is a separate final track.

**Companion documents**
- *UBE Engine Review*, the human-facing findings report. IDs such as R01 and N05 refer to it.
- `PHASE-1-CRASH-FIXES.md`, the exact, file-level brief for Phase 1.
- The Codex audit packet (`AUDIT-AND-UPGRADE-PLAN.txt`, `FINDINGS.json`), the original audit. IDs G01–G12 refer to it.

---

## How to use this plan

1. **One phase at a time.** Finish a phase's exit gate before starting the next. The exception is the parallel tracks listed in the dependency map.
2. **Phase 1 is fully specified.** Follow `PHASE-1-CRASH-FIXES.md` exactly.
3. **Phases 2–9 are specified at design level.** The code will have changed by the time you reach them. **Step 0 of every phase** is therefore:
   - Re-read the code areas the phase touches.
   - Turn the phase section into a detailed brief with exact files, functions, API signatures, tests and smoke checks, in the same format as `PHASE-1-CRASH-FIXES.md`. Save it as `docs/plans/PHASE-N-<name>.md`.
   - List any owner decisions the phase needs that are still open.
   - **Stop and wait for owner approval** of that brief before writing code.
4. Within a phase, each numbered step is roughly one commit or one reviewable change. Run the full check set (below) after each one.
5. Every phase ends with a checkpoint document and an updated example game (see "Ending every phase").

---

## Rules for every phase

- Work on a local branch per phase (`phase-N-<name>`). **Don't push, open pull requests, edit `.github/workflows/`, or run CI** unless the owner says so in writing.
- Never hide a crash with `catch_unwind` or by removing the code path. Bad input returns a contextual error, and the previous state stays usable.
- No `unwrap`/`expect`/`assert!` on paths that game code or content can reach. A panic hook that **writes a crash log** is allowed (Phase 8); one that swallows panics is not.
- Don't delete or weaken existing tests. Replace a test only when the behavior it asserts is being removed on purpose, and replace it with a test of the new behavior.
- **Engine versus game ownership:**
  - The engine provides mechanisms: rendering, physics, queries, motors, navigation, animation playback, audio, assets, saves, input mapping.
  - The game owns rules: health, hunger, inventory, factions, AI decisions, loot, crafting, quests.
  - No survival-specific names in engine crates.
- Keep the public `engine` facade as the only crate games depend on. Don't expose raw `wgpu`, `rapier3d`, `winit` or `egui` types through it.
- Every public API change goes in `CHANGELOG.md`, with a migration note.
- **Dependencies:** prefer focused, maintained crates with MIT, Apache-2.0, BSD or Zlib licenses. No GPL or LGPL. No dependency on another engine (for example, nothing that pulls in Bevy). Record each new dependency, with its license, in the phase checkpoint, and regenerate `THIRD_PARTY_NOTICES.html` with the existing `about.toml` / cargo-about setup.
- Measure before optimizing in Phase 7. In earlier phases, use only the optimizations this plan names explicitly.
- Report every check as PASS / FAIL / NOT RUN, with a reason. Never relabel a timeout or a skipped check as a pass.

## Checks after every step

```
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
cargo build --workspace --release --locked
```

Native smoke scripts (`tools/*_smoke.py`, using the venv from Phase 1) run against **both** `target/debug` and `target/release` executables at the end of each phase, and after any step that touches the runtime, renderer, input or UI.

## Ending every phase

- `docs/phase-N-checkpoint.md` must include:
  - the base and final commit
  - every check, for both profiles
  - new dependencies and their licenses
  - measured numbers, if any, with the hardware, resolution, present mode and scene
  - known limitations carried forward
- `CHANGELOG.md` updated.
- `docs/creating-a-game.md` updated for any new game-facing feature.
- The example games (`examples/sandbox`, `examples/gallery`, and from Phase 5 on `examples/street`) demonstrate the phase's features through the public API only.

---

## Dependency map

```
P1 Stop the crashes
 └─ P2 Feel (interpolation, step-up, input map, config, R07)
     └─ P3 Assets (asset server, cook, materials, instancing, culling)
         └─ P4 World model & saves (components, hierarchy, IDs, prefabs, saves)
             └─ P5 Gameplay services (physics dynamics, queries, motors, navigation, camera)
                 ├─ P6a Looks (HDR, lights, shadows, AA)        ← may start after P3
                 ├─ P6b Animation (skinning, clips, blending)   ← needs P3 + P5 motors
                 └─ P7 Scale (profiling, LOD, streaming, soak)
                     └─ P8 Tools & shipping (inspector, replay driver, packaging)
                         └─ P9 Online co-op (separate track, owner decision D1)

Parallel tracks:
  Audio upgrade (P6c)         any time after P1
  Playtest/replay driver      first version any time after P2 (finished in P8)
```

## Owner decisions and the phases they block

| ID | Decision | Needed before | Recommendation |
|---|---|---|---|
| D1 | Single-player first, or co-op in the first public build? | P4 (ID design) | Single-player first. The P4 IDs and commands are designed to allow co-op later. |
| D2 | First-person only, or a visible third-person avatar? | P5 (camera) / P6b priority | Support both. If third-person is required at launch, move P6b ahead of P6a. |
| D3 | Art style, asset budgets, minimum PC | P6a, P7 | Stylized low-to-mid poly with strong lighting and fog. Minimum GPU around GTX 1060 / RX 580 class. |
| D4 | What must survive a save (placed structures, containers, corpses, faction state, clocks, seeds)? | P4 step 7 | Everything with a persistent ID, plus a game payload. Corpses are optional. |
| D5 | Controller support, rebinding, accessibility, packaging, license | P2 (input), P8 | Controller and rebinding in P2. The license must be decided before any public release. |
| D6 | Left click: primary use only, or also capture the mouse? | P1 task 7 | Primary use only. Hold right mouse to look, as the README says. |
| D7 | Component layer: hand-rolled, or the `hecs` crate? | P4 | Hand-rolled sparse sets. They're small, fit the existing generational `Entity`, and keep persistence under control. |
| D8 | Audio library: `kira`, or extend `rodio`? | P6c | Evaluate `kira` first, because it covers tweens, spatial sound, streaming and clocks. |
| D9 | Shading model: stylized Lambert/half-Lambert, or simplified PBR? | P6a | Simplified PBR (GGX) with a "stylized" ramp option, since the P3 materials already carry metallic and roughness. |

---

# Phase 1: Stop the crashes

**Spec:** `PHASE-1-CRASH-FIXES.md`. Follow it exactly.

**Summary:**
- Regression harness first (`examples/mutation_check`, `tools/mutation_smoke.py`, debug-profile smoke runs).
- Runtime models and growing render capacity (R01).
- One egui context with correct texture-delta handling (R02, N08).
- Demo spinner moved out of the engine, and reload keeps game behavior (R03, N11).
- Validated `try_*` scene mutations (R06, N09).
- GPU error handler and texture limits (N07).
- Backface culling (N04).
- Mouse-look release, key repeat, and no game actions while the inspector is open (part of R09).

**Exit gate:** a public-API game spawns, despawns and changes models across the old limits, shows its HUD, toggles the inspector (F3) and reloads (F5/F9) with no crash in debug or release.

---

# Phase 2: Feel

**Goal:** moving around feels smooth and right at any refresh rate, the controls are configurable, and the engine no longer contains game-specific input or HUD concepts.
**Prerequisites:** Phase 1 complete. Decision D5 (controller and rebinding) answered.

### Steps

**0. Re-baseline and write `docs/plans/PHASE-2-feel.md`, then stop for approval.**

**1. Frame interpolation (N01)**
- The simulation keeps a `previous` and a `current` render snapshot (world matrix per rendered entity, plus the player's position).
  - Before the **last** fixed step of a frame, copy current to previous.
  - At render, `alpha = remainder / step`. `FixedStep::advance` already returns `remainder`.
- Interpolate translation (lerp), rotation (slerp, shortest path) and scale (lerp). Entities with no previous state render at their current state.
- Add `Scene::mark_teleported(entity)` and an equivalent for the player (used by respawn). Marked entities skip interpolation for one frame, so teleports don't smear.
- The camera uses the interpolated player position. Look direction (yaw/pitch) stays per-frame from mouse input.
- Simulation authority doesn't change. Interpolation only affects what gets drawn.
- **Tests:**
  - unit tests for the interpolation math
  - alpha 0 and 1 reproduce the snapshots exactly
  - teleported entities never interpolate
- **Native:** record frame captures at 120 Hz while strafing. Consecutive frames must differ (no duplicated frames while moving). Add this to `movement_smoke.py`.

**2. Character controller configuration, step-up and slopes (N02)**
- Add a `CharacterConfig` (public, validated, passed through `AppConfig::with_character`). It holds:
  - capsule radius, and half-height per stance
  - walk speed, sprint multiplier, crouch and prone multipliers
  - jump speed, gravity, max fall speed
  - sprint energy drain and recovery
  - step height (default 0.3 m) and minimum step width (0.15 m)
  - max climb slope (45°) and min slide slope (30°)
  - snap-to-ground distance (0.3 m)
  - eye height per stance (step 3)
- Move today's constants (`engine_physics/src/lib.rs:11–16`, `camera_controller.rs:11–23`) into its `Default`.
- Configure rapier's `KinematicCharacterController`:
  - `autostep: Some(CharacterAutostep { max_height: Absolute(step_height), min_width: Absolute(step_min_width), include_dynamic_bodies: false })`
  - the slope angles
  - `snap_to_ground`
- **Tests** (physics unit tests):
  - walks up a 0.2 m step
  - is blocked by a 0.5 m step
  - climbs a 30° ramp
  - slides on a 60° ramp
  - stays grounded walking down stairs (no air-time on each step)
- **Native:** add a stairs-and-curb scene to `examples/gallery` or a new `examples/street_blockout`, plus a smoke check that the player can walk up the stairs.

**3. Eye height (N03)**
- Camera eye position = feet + `eye_height[stance]`, where feet = capsule center − center height. Defaults: standing 1.62 m, crouching 1.10 m, prone 0.45 m.
- Smooth eye-height changes on stance change with exponential approach, about 0.15 s.
- Third-person target and top-down follow use configurable offsets from the feet.
- **Tests:** eye height per stance; smoothing converges.

**4. Collider edits keep the character's state (R07)**
- `PhysicsWorld` stops being rebuilt from scratch. It keeps `Entity → ColliderHandle`.
- `Scene` records collider-relevant changes in a dirty set: `set_collider`, `set_local_transform` on an entity with a collider **or any ancestor of one**, `despawn`, and `set_parent`. Expose `Scene::take_physics_changes()`.
- Each fixed step, before the character moves, `PhysicsWorld::sync(&scene, changes)` inserts, removes and updates only the affected colliders and updates the broad phase.
- The character's state (stance, vertical velocity, grounded, pending requests) is never reset by a sync.
- If a sync leaves the character overlapping geometry, depenetrate:
  - try small upward offsets of up to 0.5 m
  - if that fails, try a minimal-translation push using contact normals
  - if both fail, keep the position and log one warning
- `GameFeedback.physics_changed` becomes a deprecated no-op, because syncing is now automatic. Document this.
- Respawn moves the character without rebuilding the world.
- **Tests:**
  - add or remove a collider next to a crouched, prone, jumping and falling character: stance, vertical velocity and grounded state are preserved
  - a collider spawned on top of the player gets depenetrated
  - syncing 1 changed collider in a 10,000-collider world touches 1 collider (count the handles touched)

**5. Input action map and contexts (R09, R12 input half)**
- New engine-owned input layer, in `engine_runtime::input` or a new `engine_input` crate:
  - `ActionId`: an interned name. Games define actions such as `"interact"` and `"fire"`.
  - Bindings: keyboard key, mouse button, mouse wheel, and gamepad button or axis (step 6). Several bindings per action are allowed.
  - Per-fixed-step state: `just_pressed`, `held`, `just_released`, and analog `value`. Edge events are **latched until the next fixed step consumes them**, so presses shorter than a step aren't lost.
  - Contexts: `Gameplay`, `Ui`, `Inspector`, plus game-defined contexts on a stack. Only the top context that consumes an action sees it.
  - The cursor-capture policy lives in the context: Gameplay can hold-to-look, a Menu context releases the cursor.
  - Mouse sensitivity and invert-Y go in config.
- `AppConfig::with_input_map(InputMap)`. The defaults reproduce today's movement controls (WASD, Space, Shift, Ctrl, Z, V, Escape). **Game actions get no default bindings.**
- Remove `GameAction` and its hardcoded keys (E/R/B/X/Tab/F/C/1–4) from the engine. `GamePlugin` receives an `&ActionState` in `fixed_update` (and in the new context API in P5) instead of `on_action(GameAction)`.
  - Keep `on_action` as a deprecated adapter for one phase if it's cheap. Otherwise make a clean break with a migration note.
- Rebinding at runtime: `InputMap::rebind(action, binding)`. Persisting bindings comes in P4/P8.
- **Tests:**
  - an edge press shorter than one step is seen exactly once
  - held keys don't repeat edge actions
  - context consumption (the inspector blocks gameplay)
  - rebinding works
  - focus loss clears held state
- **Native:** `input_smoke.py` still passes, plus a new check that a game-defined action fires once per press.

**6. Gamepad (N18)**
- Add the `gilrs` crate behind the input layer. Left stick → move, right stick → look (with a configurable dead zone and response curve), buttons → actions.
- Hot-plugging is supported. With no gamepad present nothing changes.
- **Tests:** dead-zone and curve math. A gamepad native test is NOT RUN unless a controller is attached; say so in the checkpoint.

**7. Generic HUD model (R12 HUD half, N12)**
- Replace `GameHud`'s survival fields (`hunger`, `ammo`, `resources`, `compass`, …) with a generic, declarative `HudModel`:
  - anchored panels of text lines
  - meters (label, 0–1 value, a color role from `Good`/`Warning`/`Critical`/`Neutral`/`Accent`)
  - a slot bar
  - a crosshair
  - a centered prompt
  - timed toasts
- The game maps its rules to these elements. The engine has no idea what hunger is.
- Pass display scaling and time into egui every frame:
  - `native_pixels_per_point` from the window scale factor, with `screen_rect` in points
  - `RawInput::time`
- Add `NativeWindow::scale_factor()` and a `ScaleFactorChanged` platform event.
- **Tests:** HUD layout unit test at 100% and 150% scale. **Native:** `debug_smoke.py` and the HUD toggle check still pass, plus a capture at 150% scale shows a correctly sized HUD.

**8. Window, render and camera settings (N17)**
- `WindowSettings`: initial size, windowed / borderless fullscreen / exclusive fullscreen, resizable, title.
- `RenderSettings`: present mode (AutoVsync / AutoNoVsync / Immediate if supported), clear color, and a field reserved for anti-aliasing in P6.
- `CameraConfig`: vertical FOV, near plane, far plane (default 500 m), third-person distance and offsets, top-down height.
- Everything is validated, and everything goes through `AppConfig`.
- **Tests:** validation; projection uses the configured values.

**9. Logging hygiene (N19)**
- Per-event and per-step logs (key releases, mouse buttons, footsteps, character position) move to `debug!`/`trace!`.
- Keep `info!` for lifecycle events.
- The smoke scripts that read those lines must set `RUST_LOG` appropriately. Update them.

**10. Migrate the external game repository (owner-run or separate agent task)**
- Write `docs/migration/phase-2.md`, showing how the old `GameAction`/`GameHud` code maps to actions and `HudModel`.

### Exit gate
- Walking a street with curbs and stairs at 120/144 Hz shows no judder, verified by the frame-difference smoke and by eye.
- The player steps up curbs and climbs stairs.
- Placing a crate next to a crouched player keeps them crouched.
- A game defines its own actions and HUD with no engine changes.
- Gamepad movement works when a controller is attached.

### Out of scope
Asset changes, new rendering features, navigation.

---

# Phase 3: Assets

**Goal:** assets are identified stably, loaded in the background, shared, validated, hot-reloadable in development and packed for release. Static glTF imports correctly (node graph and materials). The renderer draws thousands of objects with instancing and culling.
**Prerequisites:** Phase 2 complete. D9 (dependency license policy) confirmed.

### Steps

**0. Re-baseline and write `docs/plans/PHASE-3-assets.md`, then stop for approval.**

**1. Asset root and virtual paths (N13)**
- Resolve the asset root in this order:
  1. `AppConfig::with_asset_root`
  2. the environment variable `UBE_ASSET_ROOT`
  3. `<exe dir>/assets`
  4. `<cwd>/assets` (development fallback)

  Log the root that was chosen.
- Virtual paths are relative to the root, for example `models/box.glb`. A legacy `assets/…` prefix in scene files still resolves, with a one-time deprecation warning.
- The same applies to audio and fonts.
- **Tests:** resolution order. Path-traversal rejection is kept.

**2. Asset identity**
- `AssetId` is a 128-bit random ID stored in a sidecar `<file>.meta` (JSON) containing `{ "id", "importer", "settings" }`.
- Add `ube-asset new-meta` to create missing sidecars.
- The `AssetRegistry` maps ID ↔ path. In development it's built by scanning the root; in release it's read from the pack index (step 9).
- Scene files reference models by `AssetId`, with the path kept as a readable hint. Loading prefers the ID and falls back to the path.
- **Tests:**
  - renaming a file and its `.meta` keeps scene references working
  - a missing `.meta` gets a clear error that suggests `new-meta`

**3. AssetServer with background loading**
- Typed handles: `Handle<Mesh>`, `Handle<Texture>`, `Handle<Material>`, `Handle<Sound>`. They're cheap to clone, reference-counted, and comparable. `WeakHandle<T>` doesn't keep an asset alive.
- `AssetServer::load::<T>(id or path) -> Handle<T>` returns immediately. The state is `Pending`, `Ready` or `Failed(error)`.
- A loader pool (2–4 `std::thread`s, `crossbeam-channel`) reads and decodes into CPU-side assets. **The GPU is never touched off the main thread.**
- The main thread runs `commit(budget)` once per frame, before render extraction. It uploads ready CPU assets up to a byte budget (default 32 MB per frame, configurable) and a time budget (default 2 ms).
- Pending or failed assets render with built-in placeholders: a magenta and black checker texture, and a unit-cube mesh. A failure is logged once with its full context.
- Lifetime:
  - when the last strong handle drops, the asset moves to a "recently used" cache (default 256 MB)
  - least-recently-used assets are evicted from that cache
- Debug overlay counters: assets by state, CPU bytes, GPU bytes, uploads this frame.
- Phase 1's synchronous `ModelRegistry` is replaced. Runtime model changes now go through the server.
- **Tests:**
  - handle reference counting
  - eviction
  - state transitions
  - the commit budget is respected (fake uploader)
  - failure caching
  - placeholders are used while Pending
- **Native:** `mutation_smoke.py` still passes. `churn` mode shows bounded GPU bytes over 10 minutes.

**4. glTF scene-graph import (R04)**
- Traverse the glTF default scene (or scene 0), composing node transforms.
- There are two import modes, chosen in `.meta` settings:
  - **`bake`** (default for props) flattens every node's meshes into one model in the asset's root space.
  - **`hierarchy`** (for buildings with moving parts) produces a node tree that spawns as child entities, keeping node names. This lets the game find "door_left" and animate it.
- Instanced nodes (several nodes sharing one mesh) are kept as instances, not duplicated.
- Transform normals with the inverse-transpose. Reverse the winding when a node's determinant is negative (mirrored node).
- Reject what isn't supported, with clear messages: non-triangle primitives, and missing POSITION. Warn and ignore static-import skins and morph targets; they come in P6b.
- **Golden fixtures** in `assets/test/gltf/`:
  - nested translation, rotation and scale
  - two instances of one mesh
  - a mirrored node
  - multiple scenes
  - unused meshes
  - a missing image
  - an invalid accessor

  For each, the tests assert vertex bounds, instance counts and node names.

**5. Material model (R05, N14)**
- `Material` holds:
  - base color factor
  - optional base color texture (white fallback) and its `texCoord` set
  - sampler from glTF (wrap S/T, mag/min/mip filters)
  - `alphaMode`: Opaque / Mask(cutoff) / Blend
  - `doubleSided`
  - emissive factor and texture
  - metallic factor, roughness factor and their texture, normal texture and scale, occlusion texture

  The PBR fields are parsed and stored now and shaded in P6a.
- Textures are shared: one GPU texture per (asset, image index), referenced by many materials. Samplers are deduplicated by descriptor.
- Pipeline variants:
  - opaque with back-face culling
  - opaque double-sided
  - masked (alpha test with `discard`)
  - blended (depth write off, sorted back-to-front per object, drawn after opaque and masked)
- **Tests:** golden-image or pixel-probe tests for tinted, textureless, masked, blended and double-sided fixtures. Unsupported features produce a clear error.

**6. Mipmaps and texture formats**
- Mips are generated in the cook step (step 8), downsampling in **linear** space for sRGB textures.
- In development, when raw images are loaded uncooked, generate mips on the CPU at load time on the loader thread.
- Support BC7 for color, BC5 for normal maps and BC4 for single-channel textures when the device has `TEXTURE_COMPRESSION_BC`. DX12 hardware does. Fall back to RGBA8.
- Container: KTX2 or DDS, the agent's choice. Document it.
- Validate texture sizes against device limits (carried over from Phase 1).
- **Tests:** mip-chain dimensions; linear-space downsample on a known pattern; a BC-unsupported fallback path.

**7. Instanced, culled renderer (N05, R10)**
- Bind group 0 holds a per-frame camera uniform, written once per frame.
- A per-instance buffer (vertex buffer, `step_mode: Instance`) carries the model matrix (and the normal matrix from P4). It's a growable buffer that replaces Phase 1's uniform growth.
- Each frame, build a draw list:
  - collect visible instances
  - key them by (pipeline variant, material, mesh)
  - sort, then issue one `draw_indexed` with an instance range per batch
- Blended objects are sorted by distance.
- Reuse every per-frame `Vec` and buffer across frames: no per-frame heap allocation in steady state.
- Bounds and frustum culling: each mesh gets a local AABB at import. Transform it to world space, then test it against six frustum planes taken from the view-projection matrix. Cull before batching.
- Stats in the debug overlay: draw calls, instances, triangles, culled count.
- **Tests:** batching key and ordering; frustum math (inside, outside, straddling); allocation counting in a steady-state test frame.
- **Native:** a new `examples/stress` (fixed, generated scene: 100 / 1,000 / 5,000 props, scripted camera) prints draw calls and frame times. Record them in the checkpoint. The target is fewer than 200 draw calls at 5,000 instances of 20 distinct props.

**8. Cook and validate tool**
- Add a new binary crate, `tools/ube-asset`, with these subcommands:
  - **`cook`** turns source files into runtime formats, cached by content hash under `target/asset-cache/`:
    - meshes: optimized index and vertex order via `meshopt`, bounds, baked node transforms or hierarchy, material references
    - textures: mips and compression
    - audio: Ogg
  - **`check`** validates assets against rules and budgets and prints human-readable text plus `--json` output. Rules:
    - missing normals or UVs where a material needs them
    - non-triangle meshes
    - textures over the limit
    - non-power-of-two textures without mips
    - unapplied scale
    - degenerate triangles
    - triangle and texture budgets per category, defined in `assets/budgets.toml` (prop / building / character)
    - missing `.meta`
    - duplicate IDs
  - **`new-meta`**, as in step 2.
  - **`pack`**, step 9.
- At development runtime, an uncooked asset is cooked on first load on the loader thread, then cached.
- **Tests:** each rule has a failing fixture; cook output is deterministic (same input gives the same bytes).

**9. Release packing**
- `ube-asset pack` writes `assets.pak`: a header, an index (ID → offset, size, type, hash), and the blobs.
- Release builds read the pak through memory mapping. Development reads loose cooked files.
- **Tests:** round trip; corrupt index or blob detection through the hash; a missing asset in the pak gives a clear error.

**10. Hot reload (development builds only)**
- A `notify` file watcher on the asset root. When a source changes: re-cook, re-decode, and swap the GPU resource behind the same handle at the next commit.
- Failures keep the old version and log the error.
- **Native:** edit a texture while the gallery runs, and the change appears without a restart. Script it by copying files.

### Exit gate
- A modular building kit (walls, floors, door frame, windows, as GLB with nodes) imports with correct placement and instance counts.
- 5,000 props render at under 200 draw calls.
- A missing or broken asset shows a placeholder and the game continues.
- `ube-asset check` flags the bad fixtures.
- A texture edit hot-reloads.
- 10 minutes of churn keeps memory bounded.

### Out of scope
Lighting, shadows, normal-map shading (stored only), skinned meshes, streaming.

---

# Phase 4: World model and saves

**Goal:** the scene can hold any kind of data without editing engine internals, hierarchies behave correctly and fast, every saved thing has a stable identity, levels are built from prefabs, and saves survive crashes.
**Prerequisites:** Phase 3 complete. Decisions D1, D4 and D7 answered.

### Steps

**0. Re-baseline and write `docs/plans/PHASE-4-world.md`, then stop for approval.**

**1. Component layer (N15)**
- A `Component` trait: `'static + Send + Sync + Clone`, plus a stable `const TYPE_NAME: &'static str` for persistence.
- Storage per type is a sparse set: a dense `Vec<T>`, a dense `Vec<Entity>`, and a sparse index by entity slot, checked against the entity's generation.
- Scene methods:
  - `insert<T>`, `get<T>`, `get_mut<T>`, `remove<T>`, `has<T>`
  - `query<(A, B)>()` iterators for 1–4 components (read and write variants)
  - a borrowed-access API, so nodes are never cloned on read (fixes R10's `Scene::node` clone)
- A type-erased `ComponentRegistry` maps type name to serialize, deserialize, validate and inspect functions. Engine components are pre-registered. Games register their own through `AppConfig::register_component::<T>()`.
- Migrate `model` and `collider` from `Node` into components. `set_model`/`set_collider` stay as thin wrappers.
- Despawning removes all of an entity's components.
- **Tests:**
  - insert, get and remove
  - stale handles see nothing
  - queries match only entities that have every requested component
  - registry round trip
  - a game-defined component persists
  - 100,000 entities query in linear time (a counted benchmark, not timing-based)

**2. Hierarchy and transforms (N06, R10)**
- Child lists per node (a first-child/next-sibling chain or a small vector).
- `despawn_recursive(entity)`.
- `set_parent(child, parent, keep: KeepTransform::World | Local)`. `despawn` with children uses `KeepTransform::World` when detaching, so nothing jumps.
- A world-transform cache with dirty propagation, done iteratively (no recursion), recomputing only dirty subtrees once per fixed step and once before extraction. `world_matrix` becomes a cache lookup.
- A maximum hierarchy depth constant (default 64). Deeper parenting returns an error.
- **Tests:**
  - recursive despawn removes the whole subtree and leaves no orphans
  - detaching keeps the world position
  - dirty propagation updates descendants only
  - deep chains don't overflow the stack
  - despawn cost is O(subtree), checked with counters

**3. Non-uniform scale**
- `Transform.scale` becomes `[f32; 3]`. Scene format v2 accepts a number (v1) or an array.
- The renderer adds a per-instance normal matrix: the inverse-transpose of the upper 3×3, computed on the CPU.
- Physics takes per-axis collider scale from decomposition. If a world matrix is sheared (rotated parent with non-uniform scale), log a warning and use the closest box.
- Validation rules apply per axis.
- **Tests:** lighting normal under non-uniform scale; collider extents; v1 scene compatibility.

**4. Stable persistent IDs**
- A `PersistentId(u64)` component. Every saved entity has one, assigned at spawn from a world-local counter, and the counter is saved. Prefab-instance children get IDs derived from the instance ID plus their node path.
- `Scene::find_persistent(id) -> Option<Entity>`.
- `EntityRef`: a component-field type that holds a runtime `Entity`, **serializes as a `PersistentId`**, and resolves on load. A reference to a missing ID becomes `None` with a warning.
- Design IDs and command ordering so they could be replicated later (D1).
- **Tests:**
  - IDs survive save and load, spawn and despawn, and three sessions
  - `EntityRef` round trip
  - references to deleted entities resolve to `None`

**5. Prefabs**
- `.prefab.json`, with its own `AssetId`: a template entity tree holding components and asset references, for example the building kit's door with its hinge child, collider and a game component.
- `Scene::instantiate(prefab: Handle<Prefab>, transform) -> Result<Entity, …>`.
- Per-instance overrides (component field changes, added or removed children) are stored as a diff.
- Scene files store a prefab instance as `{ prefab id, transform, persistent id, overrides }`, not as expanded children. It's expanded on load.
- Prefab hot reload (in development) re-expands instances and keeps their overrides.
- **Tests:**
  - instantiate, override, save and load: the overrides are kept
  - editing a prefab updates instances that don't override that field
  - a missing prefab gives a placeholder and an error

**6. Scene format v2 and migrations**
- Version 2 holds: components by type name, persistent IDs, prefab instances, asset IDs, non-uniform scale.
- The loader migrates v1 → v2 in memory. v1 files in `assets/scenes/` and the test fixtures still load.
- Add a migration framework (`fn migrate(from_version, value) -> Result<value>`) for future versions.
- **Tests:** v1 fixtures load; v2 round trip; an unknown future version gives a clear error.

**7. Save games (R08, G04)**
- The user-data directory is `%APPDATA%\<studio>\<game>\` (from `AppConfig::with_identity(studio, game)`), using the `directories` crate or the Windows known-folder API. It holds `saves/`, `settings.toml` and `logs/`.
- A `SaveGame` file has:
  - a header: format version, game ID, game version, timestamp, playtime, payload length, checksum (xxhash or crc32)
  - a v2 scene document
  - a game payload
- Add `GamePlugin::save_state(&self) -> Result<serde_json::Value, String>` and `load_state(&mut self, value, &Scene) -> Result<(), String>`. Both run after the scene loads, so `EntityRef`s resolve.
- **Atomic write protocol (Windows):**
  1. Serialize everything in memory and validate by re-parsing.
  2. Write `<slot>.tmp` in the same folder.
  3. `File::sync_all()`.
  4. Rotate `<slot>.bak2` ← `<slot>.bak1` ← `<slot>`.
  5. `std::fs::rename(tmp, slot)`. On Windows this replaces the target in one operation on the same NTFS volume. Don't rely on this across volumes or on network drives.
- **Load:** try `<slot>`, then `.bak1`, then `.bak2`, verifying the checksum and length. Report which one loaded.
- **Load order:** stage → validate scene and payload together → commit. A failure leaves the current session untouched.
- All file I/O goes through a small `SaveFs` trait so tests can inject failures.
- **Tests:**
  - failure injection at every protocol step (disk full, permission denied, truncated write, corrupt checksum)
  - unsupported version
  - payload migration
- **Native:** `tools/save_torture.py` runs a child process that saves in a loop and is killed at random times, 50 times. After each kill, a valid save must load.

**8. Settings persistence**
- Input bindings, window and render settings and sensitivity load from and save to `settings.toml` in the user-data directory, using the same atomic write.

### Exit gate
- A game-defined component (for example, a container's contents) persists.
- Despawning a building removes it cleanly.
- References between entities survive save and load across sessions.
- A district built from prefabs saves and loads with overrides.
- The kill-during-save torture test always recovers a valid save.
- Old v1 scenes still load.

### Out of scope
Networking, streaming (P7), editor UI for prefabs (P8).

---

# Phase 5: Gameplay services

**Goal:** games get real physics (props, doors, triggers), physics queries, any number of characters, navigation for NPCs and a third-person camera that doesn't clip, all through a clean game-facing API.
**Prerequisites:** Phase 4 complete. D2 answered.

### Steps

**0. Re-baseline and write `docs/plans/PHASE-5-gameplay.md`, then stop for approval.**

**1. Game context API (R12)**
- Replace the `(scene, PlayerSnapshot) -> GameFeedback` hook signatures with `fn fixed_update(&mut self, ctx: &mut GameContext)` and `fn on_event(&mut self, ctx: &mut GameContext, event: &GameEvent)`. `GameContext` gives access to:
  - `scene` (read and write, validated)
  - `input` (`ActionState`)
  - `physics` (queries and commands)
  - `assets` (load handles)
  - `audio` (play, stop, emitters)
  - `actors` (player and NPC motors)
  - `nav`
  - `clock` (fixed-step tick, simulation time, real time, paused flag)
  - `commands` (deferred spawn, despawn and prefab instantiation, applied at a defined commit point after `fixed_update`)
  - `hud` (set `HudModel`)
- Keep the old trait methods as a deprecated adapter for one phase. Document the phase ordering: input → `fixed_update` → commands commit → physics step → motors → events delivered next step.
- **Tests:** ordering test; deferred commands applied exactly once; commands inside event handlers.

**2. Collision layers and filtering**
- `CollisionLayers { member: LayerMask, collides_with: LayerMask }`. Engine layers are World, Player, Npc, Prop, Trigger, Projectile and Debris. Games can define up to 16 more by name in config.
- Every collider has layers. Every query takes a filter (layer mask, excluded entities, include or exclude sensors).

**3. Dynamic physics (N16)**
- Step a full rapier pipeline at the fixed step (`PhysicsPipeline`, `IslandManager`, joints, CCD).
- Components:
  - `RigidBody { kind: Static | Dynamic | KinematicPosition, mass/density, linear and angular damping, gravity scale, ccd }`
  - `Collider { shape: Box | Sphere | Capsule | ConvexHull(Handle<Mesh>) | TriMesh(Handle<Mesh>), layers, sensor, friction, restitution }`. The P3 cook step precomputes convex hulls and trimesh data.
- Sync:
  - scene → physics for static and kinematic bodies (the P2 dirty set)
  - physics → scene for dynamic bodies after each step (world transforms written back as local transforms under the parent)
  - P2 interpolation applies to dynamic bodies
- Joints: a `HingeJoint` for doors, with limits and an optional motor, plus a fixed joint.
- Commands through `ctx.physics`: apply impulse or force, set velocity, teleport (marks teleported), sleep and wake.
- **Tests:**
  - a box falls and rests on the floor
  - a stack of 10 boxes settles
  - a door hinge stays within its limits
  - a fast projectile with CCD doesn't tunnel through a 5 cm wall
  - physics → scene sync is correct under a parent
  - the same inputs give the same result on the same machine (same build, same step)

**4. Queries and events**
- `raycast(origin, dir, max_dist, filter) -> Option<RayHit { entity, point, normal, distance }>` and `raycast_all`.
- `shape_cast(shape, from, to, filter)` for spheres and capsules.
- `overlap(shape, pose, filter) -> Vec<Entity>`.
- Events, delivered to `on_event` at the next step: `CollisionStarted`/`Ended { a, b }`, `TriggerEntered`/`Exited { trigger, other }`, with an optional contact force threshold.
- **Tests:** each query against a known layout; filters; trigger enter and exit happen exactly once each.

**5. Character motors for every actor**
- Generalize the player controller into a `CharacterMotor` component (from P2's `CharacterConfig`). Every motor moves each fixed step using its `desired_velocity`, jump and stance requests.
- The player is a motor driven by input. NPCs are motors driven by game code or `NavAgent`.
- Motors collide with each other (Player and Npc layers) and can push dynamic props (configurable).
- `ctx.actors.player()` returns the player's motor handle. `PlayerSnapshot` is retired.
- **Tests:** 50 motors moving in one scene don't overlap; an NPC motor climbs stairs like the player; player behavior is unchanged (all P2 tests still pass).

**6. Navigation (G02)**
- `NavProvider` trait: `build(world) -> NavData`, `find_path(from, to, agent) -> Result<Path, NavError>`, `update_region(aabb)`, `is_walkable(point)`. This keeps the door open for swapping in a Recast-based provider later.
- **First implementation: a layered 2.5D grid.**
  - Cell size 0.25–0.5 m.
  - Built by casting rays down per cell against static, walkable geometry.
  - Several walkable layers per cell, so interiors and multiple floors work.
  - Agent radius inflation, height clearance, and step height and max slope taken from `CharacterConfig`.
  - Connect neighboring cells if the height difference is at most the step height and there is clearance.
- A* with an octile heuristic, then path smoothing by string-pulling with line-of-sight checks against the grid.
- Dynamic obstacles: a `NavObstacle` component (doors, barricades) blocks or unblocks cells and invalidates paths that cross the changed region. Agents re-path.
- A `NavAgent` component: target, speed, arrival radius, repath interval. It steers its `CharacterMotor` along the path with simple separation from other agents.
- Grid build runs off the main thread and commits like an asset.
- Debug overlay: draw the walkable grid and paths.
- **Tests:**
  - path around a wall
  - path up stairs to a second floor
  - no path into a sealed room (clear error)
  - closing a door invalidates the path and the agent re-routes
  - 50 agents path in one frame within a counted node budget

**7. Third-person camera collision (G03)**
- Sphere-cast from the target (the player's head) toward the desired camera position. Place the camera at the hit distance minus a margin (default 0.2 m).
- Smoothing: pull in fast, recover slowly (configurable).
- Clamp to the near-plane margin, so the camera never sees inside walls.
- When the camera gets closer than a threshold, set `ctx.camera.player_fade` (0–1) so the game can fade or hide the avatar.
- **Tests:** camera in a narrow corridor never ends up behind a wall (sampled grid of positions); recovery speed.

**8. Example game `examples/street` (public API only)**
- A blockout street block built from prefabs: curbs, stairs, a two-room interior with a hinged door, pushable crates, a trigger zone and a lootable container (a game component that persists).
- One NPC with a `NavAgent` that follows the player through the door and re-paths when the door closes. The NPC's behavior is game code.
- Interaction: a ray from the camera, the HUD prompt "Interact", and an action that opens the door or loots.
- Save and load in the middle of the scenario, then confirm the state.

### Exit gate
- In `examples/street`: push a crate, open the door, the NPC follows the player through it and re-paths when it closes, the trigger zone fires once, the third-person camera never clips in the corridor, and saving or loading mid-scenario restores everything.
- All of it is done through the public API, with no engine-internal access.

### Out of scope
Animation (P6b), lighting (P6a), combat rules and AI behavior (both game-owned).

---

# Phase 6a: Looks (lighting, shadows, anti-aliasing)

**Goal:** a dusk street and a dark interior look atmospheric and readable, with a flashlight, stable shadows and clean edges.
**Prerequisites:** Phase 3 complete (it can run alongside P4/P5). D3 and D9 answered.

### Steps

**0. Re-baseline and write `docs/plans/PHASE-6A-looks.md`, then stop for approval.**

1. **Color pipeline.**
   - Render the scene to an HDR target (`Rgba16Float`).
   - Run a tone-map pass (ACES fitted or AgX; pick one and document it) into the sRGB swapchain.
   - Exposure goes in `RenderSettings`, manual at first. The HUD draws after tone mapping.
   - Verify: base-color textures are sRGB, normal, metallic-roughness and occlusion textures are linear, and vertex colors (if any) are linear.
   - **Test:** a pixel probe of a mid-grey card under known light matches the expected value.

2. **Lighting data.**
   - A per-frame `LightingUniform` holds: sun direction, color and intensity; hemisphere ambient (sky and ground colors); fog (color, density, height falloff).
   - A storage buffer of up to 64 point and spot lights (position, range, color, intensity, spot angles).
   - Components: `DirectionalLight`, `PointLight`, `SpotLight`. A spot light parented to the camera gives the flashlight.
   - Start with forward shading that loops over lights with a range check. Measure; move to clustered forward only if P7 shows a need.

3. **Shading model (D9).**
   - Simplified PBR (GGX specular, Lambert diffuse, metallic and roughness from P3 materials) with an optional stylized ramp.
   - Normal mapping with tangents generated in the cook step (MikkTSpace via the `mikktspace` crate).
   - Emissive output.
   - Masked and blended variants reuse the same lighting.

4. **Sun shadows.**
   - Start with a single 2048² shadow map fitted to the near camera range, 3×3 PCF, and configurable depth and normal bias.
   - Then cascaded shadow maps (3 cascades, stable texel snapping to prevent shimmer).
   - Shadow casters are culled against the light frustum.

5. **Flashlight shadow.**
   - One shadow-casting spot light (1024²). Other point and spot lights don't cast shadows in this phase.

6. **Sky and fog.**
   - A gradient sky with a sun disc. Fog uses the sky color at the horizon.
   - Time of day comes from game-set sun parameters. The engine doesn't run a day/night clock; that's game-owned.

7. **Anti-aliasing.**
   - MSAA 4× on the HDR target with resolve, if supported for `Rgba16Float` on the device; otherwise an FXAA post-pass.
   - Selectable in `RenderSettings`.

8. **Look-development scene.**
   - `examples/lookdev`: a dusk street, a dark interior, a flashlight, and material test spheres (rough to smooth, metal and non-metal, masked fence, blended glass).

**Exit gate:**
- The dusk street and the dark interior are readable with the flashlight.
- No visible shadow acne or shimmer while walking.
- No bloom wash-out (bloom stays off).
- Material spheres match the expected reference captures.
- The draw-call and frame-time impact is recorded on the stress scene.

**Out of scope:** global illumination, screen-space reflections, volumetrics, bloom (later and optional), decals (later).

---

# Phase 6b: Animation

**Goal:** animated characters (zombies, survivors) with blended locomotion, driven by their motors.
**Prerequisites:** P3 (assets) and P5 (motors). Move ahead of P6a if D2 makes a third-person avatar mandatory.

### Steps

**0. Re-baseline and write `docs/plans/PHASE-6B-animation.md`, then stop for approval.**

1. **Import.**
   - Skins: joints, inverse bind matrices, and skinned vertex attributes (JOINTS_0 and WEIGHTS_0, up to 4 influences). Validate that weights sum to about 1 and that joint indices are in range.
   - Animations: translation, rotation and scale channels with step, linear and cubic-spline interpolation.
   - Result: `Skeleton` and `AnimationClip` assets.
   - Clips are cooked to a compact sampled form with a configurable sample rate.

2. **Playback.**
   - An `Animator` component that can:
     - play a clip (looping or one-shot) at a set speed
     - crossfade between clips over a blend time
     - run a 1D blend space (for example idle → walk → run by speed)
     - use per-bone layer masks (upper-body action over lower-body locomotion)
   - Sampling runs on the CPU at the fixed step, with interpolation at render time.
   - The game decides which clip plays. The engine only plays it.

3. **GPU skinning.**
   - Joint matrices go in a storage buffer per skinned instance (up to 128 joints), used by a skinned vertex-shader variant.
   - Instances that share a mesh but have different poses each get their own joint-buffer slice.

4. **Attachments.**
   - An `AttachToJoint { entity, joint name, offset }` component for weapons and props in hands.

5. **Root motion.** Off by default: the motor is authoritative. An option extracts root motion into the motor's desired velocity, as an owner decision.

6. **Animation events.** Markers in clips (footstep, hit frame) are delivered as `GameEvent::AnimationEvent`.

7. **Example.** The P5 NPC uses a rigged CC-BY or CC0 character with idle, walk, run, attack and death clips. It blends by motor speed, plays footsteps from animation events, and two instances don't share animation state.

**Exit gate:** the NPC navigates the street, its locomotion blends smoothly, its feet don't slide badly (measured foot drift is reasonable at walk speed), and attack and death play on game command, all in both profiles.

---

# Phase 6c: Audio (parallel track, any time after Phase 1)

**Goal:** reliable, positional, mixable audio with streamed music.
**Prerequisites:** Phase 1. D8 answered.

### Steps

**0. Re-baseline, evaluate `kira` against extending `rodio` (D8), and write `docs/plans/PHASE-6C-audio.md`, then stop for approval.**

1. **Device policy.** If no output device exists or it fails, fall back to a silent "null" backend and log once. Never fail startup over audio unless the config says audio is required. Handle device changes (headset unplugged) by reopening the default device.
2. **Formats.** WAV and Ogg Vorbis. Short sounds are decoded in memory; music and long ambience are **streamed**.
3. **Voices.** Play returns a `VoiceHandle` with stop (with optional fade), volume, pitch, loop and pause.
4. **Voice limits.** A global cap (default 64 voices) with priority and oldest-first stealing, plus per-sound cooldown and a maximum number of instances.
5. **Buses.** Master, Music, Sfx, Ambient, Ui and Voice, with volumes persisted in settings (P4). Ducking: Music ducks under Voice.
6. **Spatial audio.**
   - An `AudioEmitter` component holds a sound, volume, min and max distance, a rolloff curve and a spatial flag.
   - The listener follows the camera.
   - Distance attenuation and stereo panning. Occlusion is optional and can use a P5 raycast.
7. **Assets.** Sounds go through the P3 asset server (handles, cooking to Ogg, pak).
8. **Tests.** Offline: render the mixer output to a buffer and assert attenuation, panning, bus volumes and the voice cap. Native: the device lifecycle test plugs and unplugs where possible, otherwise NOT RUN with a reason. Audible quality needs a human listening check, recorded as such.

**Exit gate:** footsteps and impacts are positional, music streams, there's no startup failure without a device, volumes persist, and the voice cap holds under a spam test.

---

# Phase 7: Scale and performance

**Goal:** a full neighborhood (two districts) runs within the frame budget, streams in and out, and stays stable over a long session.
**Prerequisites:** P5 and P6a. D3 (minimum hardware) answered.

### Steps

**0. Re-baseline and write `docs/plans/PHASE-7-scale.md`, then stop for approval.**

1. **Profiling.**
   - `tracing` spans for every frame phase: input, `fixed_update`, commands, physics, motors, nav, animation, transforms, extract, cull, upload, render passes, present.
   - An optional `profiling` feature with `tracing-tracy`.
   - GPU timestamps per pass (wgpu `TIMESTAMP_QUERY`, if supported).
   - Frame-time histogram (p50, p95, p99, max) in the debug overlay and in benchmark output.

2. **Benchmark harness.**
   - Extend `examples/stress`: fixed seeds; 100 / 1,000 / 5,000 / 20,000 props; 0 / 10 / 50 / 100 NPC agents; a scripted camera path; uncapped present mode; a warmup period; JSON output.
   - `tools/benchmark.py` runs the matrix and writes `artifacts/bench/<date>.json` with hardware info. Loading spikes are reported separately.

3. **Optimize what the measurements show.** Candidates, each kept only if it measurably helps:
   - spatial grid or BVH for culling
   - parallel transform propagation, culling and animation sampling (`rayon`)
   - LOD (cook step via `meshopt` simplify; distance or screen-size selection with hysteresis)
   - shadow-caster LOD
   - material and texture atlasing for small props
   - occlusion culling, last and only if needed

4. **World streaming (G05).**
   - The world is split into cells, for example 64 m × 64 m. Each cell is a scene document of prefab instances.
   - A `WorldStreamer` loads cells within a radius of the player and unloads them beyond radius plus hysteresis. Loading happens on background threads, with commits within the frame budget: assets via P3, colliders via the P2 sync, nav grid regions via P5.
   - Per-cell save state (looted containers, placed structures) uses persistent IDs (P4). Unloaded cells keep their changes in the save.
   - Origin rebasing is deferred. Document the precision limit: about 5 km from the origin at 32-bit floats.

5. **Memory budgets.** Configurable CPU, GPU and audio budgets, with warnings when exceeded and counters in the overlay.

6. **Soak test.** A 15-minute scripted traversal of two districts, logging memory, GPU bytes, asset counts and frame times every 10 s. Growth must flatten.

**Exit gate** (Codex U5 gate, on the reference PC at 1280×720; repeat at 1920×1080 and on the D3 minimum PC):
- p95 ≤ 16.7 ms and p99 ≤ 33.3 ms on the representative neighborhood with 50 agents
- no unbounded memory growth over 15 minutes
- district transitions have no hitch above 50 ms (loading spikes are reported separately)

---

# Phase 8: Tools, testing and shipping

**Goal:** building levels is fast, QFN can verify gameplay automatically, and the game installs and runs on a clean PC.
**Prerequisites:** P7. The first replay-driver version can start any time after P2.

### Steps

**0. Re-baseline and write `docs/plans/PHASE-8-tools.md`, then stop for approval.**

1. **Inspector upgrades (G08).**
   - Mouse picking (physics raycast, or a GPU ID buffer).
   - Translate and rotate gizmos.
   - Component editing through the P4 registry.
   - A prefab palette for placing instances.
   - Multi-select.
   - **Undo/redo** as a command stack over validated scene commands.
   - Safe save and reload (atomic, P4).
   - Editing cell files when streaming is on.

2. **Deterministic playtest driver (G12).**
   - `--record <file>` captures input actions per fixed step. `--replay <file>` plays them back.
   - Fixed seeds; the same build on the same machine gives the same result.
   - Scripted assertions through a small test API: "player within radius of point by tick N", "entity X has component Y", "no error logs", plus screenshot checkpoints.
   - Results go to machine-readable JSON for QFN.
   - An offscreen or hidden-window mode where possible, so unattended runs don't steal focus.

3. **Crash logging.**
   - A panic hook writes `logs/crash-<time>.txt` with a backtrace, the build version and the last 200 log lines, then exits as normal.
   - Rolling log files in the user-data directory.

4. **Settings menu support.** Engine-side UI for resolution, fullscreen, vsync, sensitivity, invert-Y, key and controller rebinding, and volumes, persisted through P4.

5. **Packaging.**
   - `tools/package.py` writes `dist/<Game>/`: the release exe, `assets.pak`, `THIRD_PARTY_NOTICES.html` (regenerated), a license file and a version file.
   - Optional: a zip or an installer.
   - No writes to the install folder; everything goes to the user-data directory.

6. **Clean-machine check.** A documented checklist run on a fresh Windows VM or spare PC:
   - first launch
   - no GPU or audio device (expect a graceful message)
   - save and load
   - settings persistence
   - uninstall leaves only user data

**Exit gate:** a new district is built in the inspector with undo and redo, a replay test of the 15–20 minute survival loop passes unattended with behavior assertions, and a packaged build passes the clean-machine checklist.

---

# Phase 9: Online co-op (separate track)

**Start only after the owner answers D1 and after P5 at minimum.** The P4 persistent IDs, the P5 deferred commands and the fixed step are the foundations for this.

**0. Architecture brief, then owner approval.** Decide and document:
- authority: a host-authoritative listen server for 2–4 players (recommended to start) or a dedicated server
- transport: QUIC or reliable-UDP crates, evaluated against the license policy
- session flow: host, join by code or IP, late join, reconnect
- the security model: the server validates every command

**Then, in order:**
1. Replication of entities that have `PersistentId` plus components marked `Replicated`: snapshots with delta compression, and interest management by streaming cell.
2. A player input-command stream sent to the server, which simulates it at the fixed step.
3. Client prediction for the local player's motor, with reconciliation on server correction.
4. Interpolation of remote entities, reusing P2 interpolation with a buffer delay.
5. Server-validated interactions (doors, loot, spawns) through the P5 command layer.
6. A simulated network-conditions layer (latency, jitter, loss) for tests, plus soak tests.

**Exit gate (Codex U10):**
- Two clients and a host see consistent movement, a spawned NPC and one world interaction under 100 ms latency and 2% loss.
- Late join and reconnect follow the documented rules.
- No claim of deterministic lockstep physics is made.

---

## Explicitly deferred (not planned until a real game need appears)

- Photoreal global illumination, ray tracing, virtualized geometry.
- A general-purpose editor at Unreal or Godot level, visual scripting, a material graph editor.
- Arbitrary mod scripting.
- Destruction, vehicles, a weather simulation, large hordes beyond the P7 budget.
- Non-Windows platforms and consoles.
- Origin rebasing for worlds larger than about 5 km.

These aren't rejected. Each one gets its own phase brief when a game needs it and the measurements support it.
