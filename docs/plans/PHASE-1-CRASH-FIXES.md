# UBE Phase 1: Crash Fixes (Agent Brief)

**Repository:** https://github.com/eOnoes/UBE, base commit `8f651b3`
**Goal:** a game built only on the public `engine` API can spawn, despawn and change rendered objects at runtime, show its HUD, open the inspector, and reload a scene in **both debug and release builds** without crashing. Bad input returns an error and the previous state stays usable.

The companion documents are the human-facing review (*UBE Engine Review*) and the Codex packet (`AUDIT-AND-UPGRADE-PLAN.txt`, `FINDINGS.json`). Finding IDs below (R01, N07, …) refer to those documents. This brief is self-contained: everything needed to do the work is here.

---

## 0. Rules for this phase

1. Work on a new local branch named `phase-1-crash-fixes`. Make **one commit per task** below, in order.
2. **Do not** push, open pull requests, edit `.github/workflows/`, or trigger CI unless the owner says so in writing.
3. After **every** task, run the full local check set (section 10) and fix anything it reports before moving on.
4. Never hide a crash with `catch_unwind`, `std::panic::set_hook` tricks, or by deleting the code path. Return an error, log it, and keep the previous state.
5. Don't delete or weaken existing tests. The only exceptions are tests that assert behavior this brief removes on purpose (the demo spinner and `SimulationError::NoModel`). Replace each of those with a test of the new behavior.
6. Don't use `unwrap()` / `expect()` / `assert!` in new non-test code on paths that game code or content can reach. Existing `expect`s on true internal invariants may stay.
7. Match the house style: `thiserror` error enums with path/context, `tracing` for logs, small modules, doc comments on public items, and evidence reported as PASS / FAIL / NOT RUN.
8. Public API changes are limited to the ones listed here. Each one goes in the changelog (Task 8).
9. Keep the scope tight. The following are **out of scope** for Phase 1 and must not be started: async asset loading, frame interpolation, step-up/autostep, eye height, the `GameAction`/`GameHud` cleanup (R12), DPI scaling of the HUD, transactional saves, and collider-edit state preservation (R07).

---

## Task 0. Regression harness first

Build the tests that prove the crashes before fixing them. Each one should fail (or crash) on the base commit.

### 0a. Pin the Python test dependency (R11, small part)
- Add `tools/requirements.txt` containing `Pillow>=12.1,<14`. The smoke scripts call `Image.get_flattened_data`, which was added in Pillow 12.1.
- In README, under the native checks section, document: `python -m venv .venv`, `.venv\Scripts\python -m pip install -r tools/requirements.txt`.
- Add `.venv/` to `.gitignore` if it isn't already there.

### 0b. Second valid model fixture
- Copy the audit packet file `probes/fixtures/tinted.glb` to `assets/models/BoxTexturedTinted.glb`. It is `BoxTextured.glb` with only `baseColorFactor` changed in the JSON chunk.
- Add a `BoxTexturedTinted.SOURCE.md` next to it. It should say the file is derived from the Khronos `BoxTextured` sample under **CC BY 4.0**, with the same attribution as `BoxTextured.SOURCE.md`, and that only the material factor was modified.

### 0c. New example `examples/mutation_check`
This is a public-API-only consumer (depend only on the `engine` crate, like `examples/gallery`). It's based on the audit probe `probes/src/bin/native_mutation.rs`, but it must **pass** once Phase 1 is done.

- Binary name: `engine-mutation-check`. Add it to the workspace members.
- CLI: `engine-mutation-check <mode>`, where mode is one of `spawn`, `swap-model`, `missing-model`, `churn` or `invalid-input`.
- Starting scene: one floor collider, plus **one** rendered `BoxTextured.glb` entity, so startup capacity is 1.
- Uses a `GamePlugin`. In `fixed_update`, it counts ticks and acts at tick 8:
  - `spawn`: spawn **64** new rendered entities using `assets/models/BoxTextured.glb` in a grid.
  - `swap-model`: change the original entity's model to `assets/models/BoxTexturedTinted.glb`.
  - `missing-model`: set the original entity's model to `assets/models/does-not-exist.glb`, then at tick 20 set it back to `BoxTextured.glb`.
  - `churn`: from tick 8 to tick 600, despawn and respawn 50 rendered entities each tick.
  - `invalid-input`: try to spawn with a zero quaternion, a NaN translation and a scale of `-1.0` through the new `try_spawn` (Task 4), and log each result. It must not panic.
- At each milestone, print one marker line to stderr in the form `MUTATION_CHECK mode=<mode> step=<name> ok`. Use the steps `triggered`, `rendered` (tick trigger+30), and `finished` (tick 600 for churn, trigger+60 otherwise).
- It needs a HUD (`GamePlugin::hud`) so the HUD path is exercised in debug builds.
- Run it with `.without_audio()`.

### 0d. New smoke script `tools/mutation_smoke.py`
- Model it on `tools/gallery_smoke.py` (launch, wait for the window, capture, close with `WM_CLOSE`, check the exit code).
- Arguments: `--executable` (default `target/release/engine-mutation-check.exe`) and `--mode`.
- PASS requires all of:
  - The process is still alive when the `finished` marker appears.
  - Exit code is 0 after `WM_CLOSE`.
  - No `panicked at` text in stderr.
  - For `spawn`, a capture after `rendered` shows more geometry coverage than a capture before `triggered`. Reuse `changed_ratio` from `input_smoke.py`.
  - For `missing-model`, the log contains one `warn`-level line that names the missing path, and the process survives.
- Add `--all` to run every mode one after another.

### 0e. Debug-profile smoke runs
Every native smoke script already accepts `--executable`. Phase 1 acceptance requires running the full set against **both** `target/release/*.exe` and `target/debug/*.exe` (R02 only fails in debug builds).

**Expected on the base commit:** `spawn` and `swap-model` crash with exit 101 in release, and every mode panics in debug on the first HUD frame (R02). Record this in the checkpoint as the "before" evidence.

---

## Task 1. Runtime models and growing render capacity (R01)

**Problem.** `engine_runtime/src/lib.rs:279` indexes `self.model_indices[item.model_path]`, which panics on a model that wasn't loaded at startup. `engine_render/src/pipeline.rs:184` has `assert!(model_matrices.len() <= self.object_capacity)`, which panics once the game spawns more rendered objects than existed at startup.

### Renderer changes (`crates/engine_render`)
1. `GeometryPipeline`: replace the fixed capacity with growth.
   - Add a pure, unit-tested helper:
     `fn grown_capacity(current: usize, needed: usize, stride: u64, max_bytes: u64) -> Option<usize>`.
     It returns `max(needed, current * 2)`, provided `capacity * stride <= max_bytes` **and** `capacity * stride <= u32::MAX as u64` (dynamic offsets are `u32`). Otherwise it returns `None`.
     `max_bytes` is `device.limits().max_buffer_size`.
   - Add `fn ensure_capacity(&mut self, device: &Device, needed: usize) -> bool`. When it grows, it recreates `camera_buffer` **and** `camera_bind_group`, because the bind group references the buffer. It returns false if the needed size is beyond the limits.
   - Remove the `assert!` from `update_camera`. The caller guarantees `len <= capacity`.
2. `Renderer::render`: before uploading, call `ensure_capacity(items.len())`. If that fails, draw only the first `capacity` items and emit a `warn!` **once** per growth failure, not every frame.
3. Add `pub fn add_model(&mut self, asset: &StaticModel) -> Result<usize, RenderError>`. It uploads through `TexturedModel::from_asset`, which now returns `Result` (see Task 5), and returns the new index.
4. `Renderer::new` keeps its signature. `object_capacity` becomes the *initial* capacity.

### Runtime changes (`crates/engine_runtime`)
1. Replace `model_indices: HashMap<String, usize>` and `object_capacity` with a small `ModelRegistry` in a new module, `model_registry.rs`:
   ```rust
   struct ModelRegistry {
       ready: HashMap<String, usize>,   // model path -> renderer model index
       failed: HashMap<String, String>, // model path -> error message (never retried this session)
   }
   ```
   - It exposes `resolve(&mut self, path, load: impl FnOnce(&str) -> Result<usize, String>) -> Option<usize>`.
     If the path is in `ready`, it returns the index. If it's in `failed`, it returns `None` and logs nothing. Otherwise it calls `load` once; on success it stores the index, and on failure it records the message and logs one `warn!` naming the path and the full error chain.
   - Unit-test it with a fake `load` closure. Cover: a success is cached; a failure is cached and `load` isn't called again; mixed paths work.
2. In `render_frame`, build the render items in a separate step **after** the simulation has advanced (this is the commit point):
   - For each extracted model, call `registry.resolve(path, |p| load_static_gltf(p) + renderer.add_model(..))`. Skip items that resolve to `None`.
   - Skip, with one `warn!` per entity per session, any item whose world matrix contains non-finite values. This is a second line of defense for R06.
   - The load is synchronous in Phase 1, and that's acceptable. Leave a `// Phase 3: replaced by AssetServer` comment.
3. Startup (`PlatformEvent::Resumed`): keep the existing behavior where a missing startup model is a fatal error. Content the game needs at boot should fail loudly. Runtime requests must not be fatal.
4. F9 reload: delete the "reload requires already uploaded models and at most N objects" guard. Instead, before replacing anything, resolve **every** model in the replacement scene through the registry. If any fails, reject the reload with a status message naming the model, and leave the live scene untouched.

### Acceptance
- `mutation_smoke.py --mode spawn`, `--mode swap-model` and `--mode missing-model` PASS in release (debug follows after Task 2).
- New unit tests for `grown_capacity` (growth, doubling, limit refusal, `u32` overflow refusal) and for `ModelRegistry` pass.

---

## Task 2. HUD and inspector rendering (R02 + N08)

**Problems.**
- (R02) `engine_render/src/debug_overlay.rs:30` iterates `output.textures_delta.set` by reference and never drains it. In epaint 0.37, `impl Drop for TexturesDelta` has `debug_assert!(self.is_empty(), "Dropped TexturesDelta with {} unapplied deltas…")`, so every debug build panics on its first HUD frame.
- (R02) `Renderer::render` returns early when minimized, Lost, Outdated, Timeout or Occluded, and drops the egui output. Font-atlas uploads in that output are lost for good.
- (N08) `debug.rs:30` and `game_hud.rs:10` each create their own `egui::Context`, and both draw through one `egui_wgpu::Renderer`. Both font atlases are `TextureId::Managed(0)`. Toggling the inspector (**F3**) makes one context overwrite the other's atlas. egui then only sends changes, so text can render garbled after toggling.

### Changes
1. **One egui context.** Add `crates/engine_runtime/src/ui.rs` with `struct UiContext { context: egui::Context }`. Its constructor holds the font setup (IBM Plex Mono as the first font for Proportional and Monospace), which is currently duplicated in `debug.rs` and `game_hud.rs`. Delete those duplicates.
2. Change `DebugInspector` and `GameHudPresenter` so they **only draw into a given context** and don't own one:
   - `DebugInspector::draw(&self, ctx: &egui::Context, scene: &Scene)`
   - `GameHudPresenter::draw(&self, ctx: &egui::Context, hud: &GameHud)`
   Keep their current visual output identical. The smoke scripts compare pixels.
3. The runtime builds the frame once: `ui.context.run_pass(raw_input, |ctx| if debug.visible() { debug.draw(ctx, scene) } else if let Some(p) = plugin { hud.draw(ctx, &p.hud()) })`. Keep `RawInput` the same as today (screen rect only). DPI and time are Phase 2.
   - When the inspector is hidden and there's no plugin, return `None` as today.
4. **Texture lifecycle in the renderer.** Split `DebugOverlay::render` into three steps and call them in this order inside `Renderer::render`:
   1. `upload_textures(&mut self, device, queue, delta: &mut TexturesDelta)` uses `delta.set.drain()` → `update_texture`. Call it **first**, before the `minimized` check and before `get_current_texture()`, so that skipped frames still upload atlas changes.
   2. `paint(...)` tessellates and paints the shapes. Call it only when a surface texture was acquired.
   3. `free_textures(&mut self, delta: &mut TexturesDelta)` uses `delta.free.drain()` → `free_texture`. Call it on **every** exit path of `render`, including early returns. A guard struct or a single exit point works well.
   - Get the delta with `let mut delta = std::mem::take(&mut output.textures_delta);` and hand the rest of `output` to `paint`.
   - After these calls the delta must be empty. Add `debug_assert!(delta.is_empty())` before it drops. Never call `delta.clear()` to discard real uploads.
5. Shapes from a skipped frame are simply dropped. That's correct for immediate mode, because the next frame redraws.

### Acceptance
- All `mutation_smoke.py` modes PASS against `target/debug/engine-mutation-check.exe`.
- `debug_smoke.py` and `gallery_smoke.py` PASS in **debug and release**.
- New check, added to `tools/debug_smoke.py` or as `tools/hud_toggle_smoke.py`: with the mutation-check HUD visible, capture the HUD text region. Then toggle F3 on and off three times, typing nothing, and capture again. The mean pixel difference of the HUD region must be below the threshold the existing scripts use for "identical". This catches the N08 atlas clobbering.
- Minimize and restore the window while the HUD shows, then check the HUD text is still correct (same comparison).

---

## Task 3. Take the demo out of the engine; reload keeps game behavior (R03 + N11)

**Problem.** `Simulation::from_scene(scene, None)` (`simulation.rs:52–79`) installs a demo closure that spins the first model's root and `assert!`s that the root exists. F9 reload (`lib.rs:372`) always passes `None`, so every game that reloads gets the spinner, and the game panics if that entity was removed. `SimulationError::NoModel` (`simulation.rs:56`) also stops scenes with no models from starting.

### Changes
1. `simulation.rs`:
   - `from_scene(scene, update: Option<SceneUpdate>)`: `None` now means **no scene updater**. Delete the demo closure, `ROOT_ANGULAR_SPEED`, `EXAMPLE_MODEL_PATH` and `SimulationError` (with its `RuntimeError::simulation` constructor; both are crate-private). `from_scene` becomes infallible and returns `Self`.
   - Add `pub fn replace_scene(&mut self, scene: Scene)`. It swaps in the scene, **keeps the existing updater**, and resets the fixed-step accumulator remainder.
   - Remove `impl Default for Simulation`. Rewrite the tests that used it with an explicit test updater (a closure that rotates a known entity), so they still check fixed-step determinism (`batched_and_split_time_produce_the_same_transform`, etc.).
   - Replace `rejects_a_scene_without_a_model` with `accepts_an_empty_scene`.
2. `engine_runtime/src/lib.rs`:
   - Startup: drop the "install a no-op updater when a plugin exists" workaround. Pass `config.take_scene_update()` straight through.
   - F9 reload: load → validate → resolve models (Task 1) → `simulation.replace_scene(scene)` → rebuild physics → call `plugin.on_scene_replaced(scene_mut)`. Every failure before `replace_scene` must leave the live scene untouched (this is already true for load errors; keep it so).
3. `GamePlugin` gets one new trait method with a default body, so existing games keep compiling:
   ```rust
   /// Called after the debug inspector (F9) replaces the scene. Entity handles from the
   /// previous scene are invalid after this call; rebuild any stored handles here.
   fn on_scene_replaced(&mut self, _scene: &mut Scene) {}
   ```
4. `examples/sandbox/src/main.rs` must keep today's visuals, because `render_smoke.py` and `reference_benchmark.py` depend on the spinning model. Move the demo into the sandbox as `.with_scene_update(orbit_demo())`:
   - Each step, find the first entity that has a model, and use its parent as the root (or the entity itself). If there isn't one, do nothing. **Never panic.**
   - Capture the root's initial transform the first time it's seen, and capture again if the root handle changes, for example after F9.
   - Keep the rotation speed at 0.6 rad/s around Y.
5. `examples/gallery`: replace its `assert!(scene.set_local_transform(..))` calls with `let _ =` or a `warn!`, so a reload can't make the example panic.

### Acceptance
- Unit tests: `from_scene(scene, None)` leaves every transform unchanged after N steps; an empty scene runs; `replace_scene` keeps the updater (use a counter closure that keeps incrementing across a replace); the existing determinism tests still pass.
- `render_smoke.py`, `debug_smoke.py` (which includes F5/F9) and `reference_benchmark.py` (3 intervals is enough) PASS in release.
- In `mutation_check`, after F9 the plugin's `on_scene_replaced` runs (log marker) and no entity starts spinning. Add this to `mutation_smoke.py` as `--mode reload`: press F3, F5, F9 in turn through `post_message` as `debug_smoke.py` does, then confirm the `on_scene_replaced` marker appears and the process survives.

---

## Task 4. Validate public scene mutations (R06 + N09)

**Problem.** `Scene::spawn` and `set_local_transform` accept zero quaternions, NaN and non-positive scale, and `world_matrix` then yields NaN, which poisons rendering and collision. `BoxCollider` derives `Deserialize`, so negative extents bypass `BoxCollider::new`. `Transform::with_scale` uses `assert!`, which panics.

### Changes (`crates/engine_scene`)
1. Move the transform rules out of `persistence.rs::validate_transform` and make them a public method, `Transform::validate(&self) -> Result<(), SceneDataError>`. Keep the existing rules: every value finite, scale finite and greater than 0, quaternion squared length greater than `f32::EPSILON`. Add these:
   - `pub const MAX_COORDINATE: f32 = 1.0e6;` with each translation component's `abs() <= MAX_COORDINATE`.
   - `pub const MAX_SCALE: f32 = 1.0e4;` with `scale <= MAX_SCALE`.
   - Persistence calls `Transform::validate`, so there is one source of truth.
2. New fallible APIs:
   - `Scene::try_spawn(&mut self, local: Transform) -> Result<Entity, SceneDataError>`
   - `Scene::try_set_local_transform(&mut self, entity, local) -> Result<(), SceneMutationError>`, where `SceneMutationError` is a new `thiserror` enum with `MissingEntity` and `Invalid(SceneDataError)`.
3. Existing APIs keep their signatures, but stop accepting poison:
   - `set_local_transform` returns `false` on invalid input and leaves the old transform in place. Document this.
   - `spawn` validates. On invalid input it spawns with `Transform::default()` and logs `tracing::warn!` with the rejected value. Its doc comment says to prefer `try_spawn`. Add `tracing` to `engine_scene`'s dependencies; it's already a workspace dependency.
   - `Transform::with_scale` no longer asserts. It stores the value, and the scene is the gate. Add `try_with_scale -> Result<Self, SceneDataError>` for callers who want early errors.
4. `BoxCollider` deserialization: add `#[serde(try_from = "BoxColliderData")]`, where `BoxColliderData { half_extents: [f32; 3] }` derives `Deserialize` and `TryFrom` calls `BoxCollider::new`. Keep `Serialize` output byte-identical so existing scene files still load. The scene JSON test fixtures act as the compatibility check.
5. Re-export `SceneMutationError`, `MAX_COORDINATE` and `MAX_SCALE` through `engine_runtime` and the public `engine` facade.

### Acceptance
- Unit tests in `engine_scene`: `try_spawn` returns `Err` for a zero quaternion, NaN or ∞ translation, a coordinate of 2e6, a scale of 0, -1, NaN or 1e5. `spawn` with each of those yields an identity transform. `set_local_transform` returns `false` and keeps the old value. A JSON collider with `-1.0` fails to deserialize with a clear error. A scene built **only through public calls**, including rejected invalid calls, always survives `save_scene` followed by `load_scene`.
- `public_scene_api.rs` in `crates/engine/tests` gets one test that uses `try_spawn` through the facade.
- `mutation_smoke.py --mode invalid-input` PASS in debug and release.

---

## Task 5. GPU errors and texture limits (N07)

**Problem.** The renderer installs no `on_uncaptured_error` handler, and wgpu 30's default handler `panic!`s on any validation error. Textures are created without checking `max_texture_dimension_2d` (8192 with default limits), so one oversized texture from an artist crashes the game. Device loss isn't observed at all.

### Changes (`crates/engine_render`)
1. In `Renderer::new`, after `request_device`:
   - Create a shared `Arc<Mutex<Option<String>>>` named `gpu_failure`.
   - `device.on_uncaptured_error(Arc::new(move |error| { tracing::error!(%error, "GPU validation error"); store the first message in gpu_failure }))`
   - `device.set_device_lost_callback(move |reason, message| { tracing::error!(?reason, %message, "GPU device lost"); store it in gpu_failure })`
   - At the top of `render`, if `gpu_failure` holds a message, return `Err(RenderError::Gpu(message))`. Add a `Gpu(String)` variant. The runtime already turns render errors into a clean exit with the message printed by the example's `main`. Recovery from device loss is a later phase.
2. Texture limits: `TexturedModel::from_asset` returns `Result<Self, RenderError>`. Before `create_texture`, check `width` and `height` against `device.limits().max_texture_dimension_2d`. On failure, return the new variant `RenderError::TextureTooLarge { mesh: String, width: u32, height: u32, limit: u32 }`. Put the check in a pure function, `fn check_texture_size(w, h, limit) -> Result<(), ...>`, and unit-test it.
   - At startup this error is fatal, with a clear message. At runtime (Task 1) it goes into `ModelRegistry.failed` and the game continues.
3. Leave `DeviceDescriptor` limits at their defaults for portability. Note in a comment that larger limits can come from `adapter.limits()` later.

### Acceptance
- Unit tests for `check_texture_size`.
- Optional native check, strongly recommended: add `tools/generate_oversized_glb.py`, using Pillow and the standard library only, which writes `artifacts/test/oversized.glb`: one textured triangle with an 8200×4 PNG base-color texture. Add a `mutation_check` mode `oversized-texture` that assigns it at tick 8. The game must log `TextureTooLarge` once and keep running. Don't commit the generated GLB; generate it inside the smoke script.

---

## Task 6. Backface culling (N04)

**Problem.** `pipeline.rs:122` uses `PrimitiveState::default()`, where `cull_mode` is `None`, so every back face is rasterized and shaded.

### Change
```rust
primitive: PrimitiveState {
    cull_mode: Some(wgpu::Face::Back),
    front_face: wgpu::FrontFace::Ccw, // glTF front faces are counter-clockwise
    ..Default::default()
},
```
Only the geometry pipeline changes. The egui pipeline belongs to `egui_wgpu` and isn't affected.

### Acceptance
- `render_smoke.py`, `gallery_smoke.py` and `camera_smoke.py` PASS. Geometry coverage must stay inside the existing bounds.
- Inspect one `render_smoke` capture by eye. The cube faces must look the same as before, with no missing faces. If faces are missing, the winding assumption is wrong for that asset. Stop and report rather than flipping the face order globally.

---

## Task 7. Input fixes (R09 subset)

**Problems.**
- `lib.rs:567–580`: pressing a mouse button turns mouse look and cursor capture on, but **releasing** it never turns them off. README says "Right mouse: hold for mouse look".
- Left click both captures the mouse and fires `GameAction::PrimaryUse`, even while the inspector is open.
- `engine_platform` drops winit's `repeat` flag, so a held key fires game actions, V camera cycling and inspector edits over and over.

### Changes
1. `engine_platform::KeyInput` gets `pub repeat: bool`, set from winit's `KeyEvent::repeat`. Update `map_key` users and tests.
2. Runtime:
   - **Right mouse:** press turns look on and captures the cursor; release turns look off and releases the cursor (`set_cursor_captured(false)`).
   - **Left mouse:** press dispatches `PrimaryUse` only. It no longer changes look or capture. Note this in the changelog as a behavior change.
   - While `debug.visible()`, don't dispatch any `GameAction`, from keys or mouse.
   - Ignore events with `repeat == true` for game actions, camera-mode cycling (V) and inspector commands. Movement keys keep working, because they use the held-key set.
   - Extract key-to-action mapping into a pure function, `fn game_action_for(input: KeyInput) -> Option<GameAction>`, that returns `None` for repeats, and unit-test it.
3. `CameraController`: add a unit test that mouse motion is ignored after `set_mouse_look(false)`. That behavior already exists; the test pins the release path.
4. README controls table: confirm "Right mouse | Hold for mouse look" is now true, and add "Left mouse | Primary use (game)".

### Acceptance
- `input_smoke.py`, `camera_smoke.py` and `movement_smoke.py` PASS in release and debug.
- Unit tests above pass.

---

## Task 8. Checkpoint, changelog and docs

1. Add `docs/phase-1-checkpoint.md` in the same style as the existing milestone checkpoints. It needs:
   - The base commit and the final local commit.
   - A table of every check in section 10, each marked PASS / FAIL / NOT RUN, for **both** profiles.
   - "Before" evidence from Task 0: which modes crashed on the base commit and with what exit code.
   - Known limitations carried into Phase 2: synchronous runtime model loads, no DPI scaling, R07, R08, R12.
2. Add `CHANGELOG.md` (or a section in the checkpoint) listing the public API and behavior changes:
   - **New:** `Scene::try_spawn`, `Scene::try_set_local_transform`, `SceneMutationError`, `Transform::validate`, `Transform::try_with_scale`, `MAX_COORDINATE`, `MAX_SCALE`, `GamePlugin::on_scene_replaced`.
   - **Changed:** `spawn` substitutes identity for invalid transforms; `set_local_transform` returns false on invalid input; `with_scale` no longer panics; the demo spinner moved to the sandbox example; empty scenes are allowed; models can be introduced at runtime; render capacity grows; left mouse no longer captures the cursor; repeated key events no longer trigger actions.
   - **Removed:** the engine-level demo updater.
3. Update `docs/creating-a-game.md` with a short section: "Spawning and changing models at runtime", "Validated scene edits (`try_*`)", and "Reacting to F9 reloads (`on_scene_replaced`)".

---

## 10. Checks to run after every task

From the repository root, on Windows with Rust 1.99.1 (pinned in `rust-toolchain.toml`):

```
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
cargo build --workspace --release --locked
```

Native checks need a desktop session. Use the venv from Task 0a, and run the scripts **one at a time**: they share the foreground window.

```
.venv\Scripts\python tools\render_smoke.py
.venv\Scripts\python tools\input_smoke.py
.venv\Scripts\python tools\camera_smoke.py
.venv\Scripts\python tools\movement_smoke.py
.venv\Scripts\python tools\collision_smoke.py
.venv\Scripts\python tools\audio_smoke.py
.venv\Scripts\python tools\debug_smoke.py
.venv\Scripts\python tools\gallery_smoke.py
.venv\Scripts\python tools\scene_smoke.py
.venv\Scripts\python tools\startup_failure_smoke.py
.venv\Scripts\python tools\mutation_smoke.py --all
```

Then repeat each one with `--executable target\debug\<name>.exe`. `reference_benchmark.py` only needs to run once at the end; 3 intervals is enough. Record whether a timeout was environmental (focus loss) or a real failure, and don't relabel a timeout as a pass.

If a native check can't run (no desktop, no audio device), mark it **NOT RUN** with the reason. Don't skip it silently.

---

## 11. Phase 1 is done when

- [ ] Every mode of `mutation_smoke.py --all` PASSES in debug **and** release. On the base commit, the same command crashed.
- [ ] All existing smoke scripts PASS in debug and release, and the five cargo checks pass.
- [ ] The inspector (F3) toggles and minimize/restore leave HUD text correct.
- [ ] F5/F9 reload keeps game behavior, nothing spins unless the game asks, and `on_scene_replaced` fires.
- [ ] Invalid transforms and colliders never reach the renderer or physics, and they return errors through `try_*`.
- [ ] An oversized texture or GPU validation error exits cleanly with a message, or (at runtime) logs and continues. It never ends in an unexplained panic.
- [ ] `docs/phase-1-checkpoint.md` and the changelog are written. Nothing has been pushed.

## 12. What comes next (don't start yet)

Phase 2 ("Feel") follows this brief: frame interpolation (N01), step-up on curbs and stairs (N02), eye height (N03), collider edits that preserve character state (R07), the input action map with gamepad, and at the same time the removal of survival-game actions and HUD fields from the engine (R12). That way the game repository's input code only breaks once.
