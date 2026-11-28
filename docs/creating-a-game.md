# Creating a game with UBE

UBE is intended to be consumed as a Rust dependency from an independent game repository. Do not copy the engine sources into the game and do not place the game inside the UBE workspace.

## 1. Create a separate game

On Windows, create a Rust binary package named `supply-room` alongside your engine checkout. The following example uses Eddie’s current `UBE-gait` checkout. Run these commands from their common parent in PowerShell.

```powershell
cargo new --bin supply-room
Set-Location supply-room
New-Item -ItemType Directory -Path assets/models, assets/fonts
Copy-Item ../UBE-gait/assets/budgets.toml assets/
Copy-Item ../UBE-gait/assets/models/BoxTextured.glb assets/models/SupplyCrate.glb
Copy-Item ../UBE-gait/assets/models/BoxTextured.glb.meta assets/models/SupplyCrate.glb.meta
Copy-Item ../UBE-gait/assets/models/BoxTextured.SOURCE.md assets/models/SupplyCrate.SOURCE.md
Copy-Item ../UBE-gait/assets/fonts/IBMPlexMono-Regular.ttf* assets/fonts/
Copy-Item ../UBE-gait/assets/fonts/OFL.txt assets/fonts/
```

The starter uses the included Cesium box and IBM Plex Mono. Keep their notices with redistributed copies. Use a distinct asset identity when adding another independently editable copy of a model to the same game.

## 2. Depend on the public engine

Add these lines under the existing `[dependencies]` heading in the game’s `Cargo.toml`. Adjust the path if your engine checkout has another name.

```toml
engine = { path = "../UBE-gait/crates/engine" }
tracing-subscriber = { version = "0.3", features = ["fmt", "env-filter"] }
```

Record the engine commit with your game's verification results. For a Git dependency, select a reviewed commit already published to the repository and pin it with Cargo's `rev` field.

## 3. Build the scene and game rules

Create `src/lib.rs` with the following contents. The model path starts at the asset root. A checked collider supports the player. The game handles E and supplies the inventory HUD.

```rust
use engine::{
    AppConfig, BoxCollider, CameraMode, GameFeedback, GamePlugin, GameplayContext, HudModel,
    HudPanel, InputBinding, InputKey, InputMap, ModelReference, Scene, Transform,
};

#[derive(Default)]
struct SupplyRoom {
    supplies: u32,
}

impl GamePlugin for SupplyRoom {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        if ctx.actions().in_context("gameplay").just_pressed("room.collect") {
            self.supplies += 1;
            println!("Collected supply {}", self.supplies);
        }
        Some(GameFeedback::default())
    }

    fn hud(&self) -> HudModel {
        HudModel {
            panels: vec![HudPanel {
                title: "Supply Room".into(),
                lines: vec![format!("Supplies: {}   [E] Collect", self.supplies)],
                ..Default::default()
            }],
            ..Default::default()
        }
    }
}

pub fn config() -> Result<AppConfig, String> {
    let mut scene = Scene::new();
    let prop = scene.try_spawn(Transform::default().with_translation([0.0, 1.0, -1.5]))
        .map_err(|e| e.to_string())?;
    let model = ModelReference::new("models/SupplyCrate.glb").map_err(|e| e.to_string())?;
    if !scene.set_model(prop, Some(model)) {
        return Err("Could not attach supply crate model".into());
    }
    let floor = scene.try_spawn(Transform::default().with_translation([0.0, -0.1, 0.0]))
        .map_err(|e| e.to_string())?;
    let collider = BoxCollider::new([12.0, 0.1, 12.0]).map_err(|e| e.to_string())?;
    scene.try_set_collider(floor, Some(collider)).map_err(|e| e.to_string())?;
    let mut input = InputMap::default();
    input.bind("room.collect", InputBinding::Key(InputKey::E)).map_err(|e| format!("{e:?}"))?;
    Ok(AppConfig::new("Supply Room")
        .with_identity("ube-examples", "supply-room").map_err(|e| e.to_string())?
        .with_ui_font("fonts/IBMPlexMono-Regular.ttf")
        .with_scene(scene)
        .with_game_plugin(SupplyRoom::default())
        .with_input_map(input)
        .with_camera_mode(CameraMode::FirstPerson)
        .without_audio())
}
```

## 4. Launch the game

Replace `src/main.rs` with this entry point. Use a distinct studio/game identity for your own project so preferences and logs have their own location.

```rust
fn main() -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_env_filter("engine_render=info,engine_runtime=info")
        .with_ansi(false)
        .init();
    engine::run(supply_room::config()?).map_err(|e| e.to_string())
}
```

Run `cargo run --release` from the game directory. A window opens with a textured crate and the Supply Room HUD. Each press of E adds one supply. Add a distance or camera-ray check when adapting this input example for a pickup in your game. During development the runtime can discover the working directory's `assets` folder. In the portable distribution it discovers `assets.pak` beside the executable.

## 5. Package from the game's own repository

Provide the game's license file at `LICENSE` (or give the packager `--license`). Use the Windows x64 MSVC toolchain and the packaging prerequisites in the game-builder guide. Keep the game's Cargo.lock. With dependencies already available locally, run this from `supply-room`:

```powershell
python ../UBE-gait/tools/package.py --manifest Cargo.toml --name "Supply Room"
```

The packager reads the game’s assets and produces `dist/Supply Room/Supply Room.exe`, `assets.pak`, version metadata and notices. Distribute the entire directory. A custom component schema used by authored scenes or prefabs requires a game-aware pack/check tool through `--asset-tool`. The example keeps its inventory in memory. For cross-session persistence, use the transactional save and restore path demonstrated by Depot Row.

## Character movement

UBE owns the reusable character controller and exposes its current state through `PlayerSnapshot`:

- **Space** jumps when the standing character is grounded.
- **Left Ctrl** toggles crouching and standing; from prone it enters crouching.
- **Z** toggles prone and standing.
- **Left Shift** sprints while held with movement input. Sprinting consumes energy and only works while standing; energy recovers when sprinting stops.
- Standing is rejected when the larger capsule would intersect a low ceiling.

Use `snapshot.stance`, `snapshot.sprint_energy`, `snapshot.sprinting`, and `snapshot.grounded` for game rules, animation state, and HUD presentation. To display energy, supply a `HudMeter` with your own label, value and maximum; the engine has no built-in survival meters. Tool swings, weapon recoil, game-specific sounds, and other presentation remain game-owned.

## Ownership boundary

UBE provides the native window, physical input mapping, rendering, cameras, character movement, collision world, fixed-step scheduling, scene services, HUD presentation, and audio output.

The game provides models and audio, world layout, weapons, AI, quests, resources, progression, HUD contents, and full gameplay-state persistence. Engine debug scene save/load is not a substitute for a game's own save system.


## Runtime mutation and debug reload (Phase 1)

GamePlugin fixed updates may introduce new model paths and grow rendered instance counts. Runtime model resolution is synchronous in this phase, caches successes/failures per session, and emits a contextual warning for failed runtime requests while skipping the unavailable item. Required missing startup models remain fatal. Capacity growth is checked against GPU buffer and dynamic-offset limits.

Implement the optional on_scene_replaced(&mut self, scene: &mut Scene) hook to rebuild game-owned entity handles after F9. Old scene handles must no longer be used. The engine preserves the configured scene-update callback; callbacks that retain handles must query/remap them safely. Reload validates referenced models before replacing the live scene. This debug scene operation is not a full game-save transaction.

Demonstration animation is now supplied explicitly by the sandbox through with_scene_update. An application without a callback receives no implicit rotation. Empty scenes are supported. Texture dimensions and upload validation are checked before accepting an asset. Pending/Failed models show a checker; missing/invalid sound clips remain silent and warn once per failed entry. Structural/config/font failures stop with context. Audio output is Optional by default and recovers in the background; explicit Required preserves an initial device-open failure.

Prefer Scene::try_spawn and Scene::try_set_local_transform when handling generated or external transforms. Both report contextual errors without partial edits. Transform::try_with_scale and try_with_scale_xyz perform the same validation. scale is [f32;3]; with_scale(value) sets equal axes, while with_scale_xyz([x,y,z]) sets them independently. Every axis must be finite and positive. Legacy spawn remains compatible by substituting identity on bad input; use the fallible APIs to avoid that fallback. Local coordinate/scale sanity bounds do not imply usable large-world precision at those limits.

`try_spawn` also reports persistent-ID/slot exhaustion and collision errors. The compatibility `spawn` logs an allocation error and returns `Entity::INVALID` when it cannot create an entity. That handle is never live or saved. Use the fallible API for gameplay/tool creation that must handle failure.

## Presentation timing (Phase 2 progress)

Gameplay and scene callbacks still run at fixed 60 Hz. Rendering blends the two most recent poses and player positions using the remaining fractional step, adding up to one simulation step of presentation latency without changing collision/gameplay authority. Mouse look stays per-frame.

After a discontinuous entity move, call Scene::mark_teleported(entity). Current descendants also snap; newly spawned objects have no unrelated history. This transient marker is not saved. Respawn feedback and full scene replacement reset their presentation history. Ordinary out-of-step inspector/action edits display immediately. A callback that teleports every tick must mark every discontinuity; ordinary movement must not mark itself.


## Character settings (Phase 2 progress)

```rust
use engine::{AppConfig, CharacterConfig};
let character = CharacterConfig {
    walk_speed: 2.5,
    jump_speed: 5.0,
    step_height: 0.3,
    snap_distance: 0.3,
    ..CharacterConfig::default()
};
character.validate()?;
let app = AppConfig::new("My application").with_character(character);
engine::run(app)?;
```

The builder does not panic on bad settings. run checks them before opening a native window and reports CharacterConfigError as its error source. Defaults retain the previous capsule/movement dimensions and enable a 0.3 m automatic step, 0.15 m required landing width, 45-degree climb limit, 30-degree slide threshold and 0.3 m ground snap. Set step_height or snap_distance to zero to disable that feature. Configured settings survive initial creation, inspector edits and scene reload. Larger capsules start with the same feet location rather than penetrating the floor. Automatic collision synchronization retains actor state; see the synchronization section below.

Units: metres, seconds, metres/second, negative gravity, and degrees for slope fields. All fields must be finite. Radius is 0.001–10 m; stance half-heights 0–100 m and standing >= crouching >= prone. Speeds are 0–1000 m/s; movement multipliers 0–100; gravity -1000 to -0.001 m/s²; energy capacity/drain/recovery 0–1,000,000. Step height cannot exceed total standing capsule height; enabled stepping requires positive step_min_width (at most 100 m). Ground snap is 0–100 m. Climb angle is 0–89.9 degrees, slide threshold 0–90 degrees. Eye heights are ordered by stance and must fit their corresponding full capsule height. These sanity limits do not promise useful motor behavior or precision at the extremes. Eye-height presentation now uses these offsets; see the feet/eye section below.

PlayerSnapshot.position still means capsule center. Game-facing sprint energy uses the configured capacity; map it to the old HUD's percentage scale if choosing a capacity other than 100. Nonfinite/out-of-bounds respawn feedback is warned and ignored. Full gameplay-state saves and dynamic collider synchronization remain later work.

`cargo run --release --bin engine-street-blockout` opens a third-person test course. Its README explains the public-API consumer and enabled/disabled native acceptance checks. The generated scene and visible mesh share dimensions; regenerate them together with the project Python environment and tools/generate_street_blockout.py.


## Feet and eye height (Phase 2 progress)

PlayerSnapshot.position remains the authoritative capsule center. Use CharacterConfig::capsule_center_height(snapshot.stance) to derive feet height, and CharacterConfig::eye_height(snapshot.stance) for the target first-person eye offset. Default eye offsets above feet are 1.62 m standing, 1.10 m crouched and 0.45 m prone.

First-person presentation approaches the stance's eye offset exponentially with a 0.15-second time constant; it uses presentation elapsed time and behaves consistently at different refresh rates. Physics and gameplay still use the fixed-step capsule center. Previous and current stance are retained when interpolating feet, so reducing capsule height does not create a false vertical camera bump. Respawn resets stance and eye-height history.

Third-person targets feet + 1.25 m by default, preserving the old standing view, and top-down follows feet + 14 m. Their configurable offsets arrive with CameraConfig later in Phase 2. Camera collision and visible animated characters remain later milestones. Collider changes now synchronize without reinitializing the actor; eye-height presentation and physical actor state remain separate.


## Automatic collision synchronization (Phase 2 progress)

Use Scene::set_collider, transform setters, set_parent and despawn normally. The scene records a coalesced dirty batch, including collider descendants of a changed ancestor. The runtime updates only affected Rapier handles before character movement, and also flushes changes after game callbacks and inspector edits. The old GameFeedback::physics_changed field is a deprecated compatibility no-op: remove it from game code. Changing geometry no longer requires a manual rebuild request.

Ordinary sync retains posture, vertical velocity, grounded state and pending input. Physics then reacts normally to the new geometry on subsequent movement steps; removing the floor can still make a character fall. Full debug reload replaces scene collision geometry but retains the independent character state. Game handles still need reacquiring in on_scene_replaced. Scene::take_physics_changes and the PhysicsChanges type support runtime integration; games using engine::run should not drain those batches themselves.

If new geometry overlaps the character, the runtime tries upward offsets up to 0.5 m, then at most eight contact-normal pushes within a total 2 m displacement. A successful correction updates camera history without resetting stance/input. An unresolved overlap retains the original position and logs a warning once for that unresolved condition. These are bounded recovery attempts, not a guarantee that any arbitrary enclosing geometry can be escaped. Explicit respawn resets the actor's pose/stance/velocity/energy while keeping the static collision world. Invalid respawn coordinates remain rejected.


## Configurable actions and contexts (Phase 2 progress)

InputMap::default binds only engine movement/camera controls. InputMap::empty starts with no bindings. bind adds a contributor; rebind replaces an action's gameplay bindings; bind_in and rebind_in target registered contexts. Names are 1–128 ASCII letters/digits or . _ - /. ActionId keys are shared within each map. InputKey and InputMouseButton are engine-owned types, not winit types. Wheel directions and synthetic gamepad button/axis sources share the action layer; the physical gamepad backend is still the next slice.

ActionState exposes just_pressed, held, just_released and value. Press/release edges latch until an actual fixed step consumes them, including a complete tap between steps; catch-up steps consume edges only once. Multiple physical contributors keep an action held until all release. Analog contributors use the largest absolute value, preserving partial movement strength; wheel input is a capped transient impulse. Focus loss cancels pending presses and held sources.

Use in_context("gameplay") for game-world actions. Register a custom InputContext, bind its actions, then request InputCommand::PushContext / PopContext through GameFeedback::input_commands. Blocking contexts stop lower input; nonblocking contexts can delegate unconsumed actions. Consuming contexts claim their actions and physical sources; nonconsuming contexts can observe. Newly exposed bindings do not manufacture presses from already held inputs. Engine inspector is a protected blocking overlay and owns its bindings; F3 controls it, while its existing edit/save/reload keys retain priority while open.

CursorPolicy::Release releases the pointer. Gameplay's HoldToLook policy captures while its engine.look action is held; the default binding is right mouse. Escape's engine.back action cancels held engine controls and releases capture. Games must explicitly bind left-click primary use. PointerSettings configures finite 0–1 radians/pixel sensitivity and invert_y through InputMap::with_pointer_settings; invalid settings fail before a window opens.

Runtime rebinding and context changes use GameFeedback::input_commands. Invalid commands are logged and leave the previous map usable. Binding persistence remains future save/settings work. See migration/phase-2.md for the clean migration from the old immediate GameAction API.


## Windows controllers

The Windows runtime initializes gilrs 0.11.2 with the WGI backend after creating its window. Missing controllers are normal; initialization failure warns and leaves keyboard/mouse available. Other operating systems currently use no physical-controller backend. Controller library types do not enter the game API.

Default bindings: left stick moves, right stick looks, South jumps, left-stick click sprints, East toggles crouch, D-pad down toggles prone, D-pad up cycles camera, Select cancels engine controls. Game-specific interaction, firing and menu rules must be bound explicitly with `engine::input::{GamepadButton, GamepadAxis, AxisDirection}` and `InputBinding`. `InputMap::empty()` has no default bindings. Triggers expose linear 0..1 axes and digital buttons with 0.75 press / 0.65 release hysteresis. Engine stick Y is negative upward; the adapter converts gilrs' positive-up convention.

```rust
use engine::{GamepadSettings, InputMap};
let map = InputMap::default().with_gamepad_settings(GamepadSettings {
    dead_zone: 0.2, response_exponent: 1.5,
    look_radians_per_second: 2.5, enabled: true,
});
```

Settings validate before opening a window: finite dead zone 0..=0.95, exponent 0.25..=4, look speed 0..=20 radians/second. Both sticks use radial conditioning: remove dead zone, rescale to full travel, apply exponent, cap diagonal magnitude to one. Pointer invert-Y also affects controller look; mouse sensitivity does not. Right-stick look reads routed gameplay values per presentation frame without consuming jump/button edges; the elapsed interval is capped at 100 ms on stalls.

Focus loss removes controller contributors. Newly connected or refocused devices wait until the adapter observes neutral sticks, released buttons and triggers at most 0.05 at the end of a poll. Held sources suppressed by menu/inspector changes also require release before reactivation. Disconnect removes only that device's contributors. These rules are covered by synthetic adapter tests; real-controller hot-plug, initial-held connection, sleep/resume and device-specific mappings still require physical acceptance. Rumble is disabled in this slice.


## Generic HUD and display scale

`GamePlugin::hud()` returns `HudModel` and defaults to an empty overlay. The engine draws game-owned `HudPanel` titles/lines/meters, `HudSlot` labels/details/selection, a prompt, optional crosshair and timed `HudToast` notices. `HudColorRole` selects Neutral, Accent, Positive, Warning or Danger colors without exposing egui. Meter values clamp to their supplied maximum; nonfinite values or invalid ranges render empty with `--` text. Put survival rules, scores and notice text in your application.

A toast ID starts its monotonic timer when first observed. Keep the ID in the model after it expires to avoid replay; remove/re-add it or issue a new ID for another notice. Duplicate IDs use the first occurrence. Timers advance while the inspector hides the HUD and while presentation stalls. Changing the text or duration of a present ID does not restart its timer. Zero-duration notices are hidden.

```rust
use engine::{HudModel,HudPanel,HudMeter,HudToast,HudColorRole};
let hud=HudModel {
    panels:vec![HudPanel {title:"Power station".into(),meters:vec![HudMeter {
        label:"Charge".into(),value:62.0,maximum:100.0,role:HudColorRole::Accent
    }],..Default::default()}],
    toasts:vec![HudToast {id:1,text:"Checkpoint saved".into(),
        duration:std::time::Duration::from_secs(3),role:HudColorRole::Positive}],
    ..Default::default()
};
```

Panels arrange in two columns when at least 480 logical points are available, otherwise stack. Layout is bounded: at most eight panels (six lines/four meters each), sixteen visible slots, eight tracked notices/three displayed, and 512 characters per text item. Slot capacity also adapts to height; its visible window follows the first selected slot, with arrows indicating hidden neighbors. Long text ellipsizes; oversized panels show an overflow marker. Very small viewports use a compact first-panel title. An application needing more information should split it into game-defined screens/contexts; this overlay is informational and has no widget input.

The native window supplies display scale on every UI frame and emits scale-change events. RawInput has point dimensions, native pixels-per-point and monotonic time. The same shared egui context/atlas draws HUD and inspector; egui-wgpu applies FullOutput pixels-per-point once. `AppConfig::with_ui_scale(1.5)` adds an accessibility multiplier on top of native DPI; finite values 0.5..=3 validate before window creation. This is independent of world/camera scale. Actual cross-monitor transitions still need hardware acceptance; automated captures use the UI multiplier and record the native DPI separately.


## Window, presentation and camera startup settings

`AppConfig::new(title)` supplies the native title independently of `WindowSettings`. Window size is the requested client size in logical pixels; the OS applies native DPI and may constrain the actual window. Windowed, maximized and borderless-fullscreen modes are available; the latter uses the current monitor. Resizing the window is enabled by default. Settings are startup values; this API does not change display modes or provide live graphics menus.

```rust
use engine::{AppConfig,WindowSettings,WindowMode,RenderSettings,PresentPreference,CameraConfig};
let config=AppConfig::new("My game")
    .with_window_settings(WindowSettings {
        width:1280,height:720,resizable:true,mode:WindowMode::Windowed,
    })
    .with_render_settings(RenderSettings {
        present_mode:PresentPreference::Vsync,
        clear_color:[0.05,0.15,0.30,1.0], // linear RGBA
    })
    .with_camera_config(CameraConfig {
        vertical_fov_degrees:60.0,near_plane:0.1,far_plane:500.0,
        third_person_distance:4.5,third_person_target_offset:[0.5,1.25,0.0],
        top_down_height:14.0,
    });
```

Window dimensions must be 1..=8192 logical pixels. The renderer also checks actual physical surface dimensions against its device limit at startup/resize, returning a contextual error before allocation if exceeded. Clear components must be finite in 0..=1. Vertical FOV is 1..=170 degrees; clip planes require 0.001 <= near < far <= 100000. Third-person distance is 0.05..=10000, top-down height 0.1..=10000 and target-offset components within +/-10000; all finite. These upper limits guard malformed configuration, not world precision or performance guarantees. All public startup settings are rejected before opening a native window if invalid.

Camera offsets are measured from character feet in player-yaw-local right/up/forward axes. Third-person distance follows the view direction; top-down height is above feet. First-person eye settings remain in CharacterConfig. The configured projection reaches all camera modes and interpolated presentation, and is retained across character respawn/collider corrections. The default far plane is now 500 m.

Vsync preserves the previous automatic policy: prefer supported FifoRelaxed, then Fifo. Uncapped prefers Immediate, then Mailbox, then Fifo; Mailbox prefers Mailbox, then Fifo. Only surface-supported modes are configured. `PresentationStatus` reports requested intent, actual engine-owned mode and whether the intent required fallback (Uncapped falling to Fifo, or Mailbox unavailable). Vsync's two supported choices satisfy the same intent. `GamePlugin::on_presentation_ready(status)` is an optional startup callback for game diagnostics/settings UI; renderer startup logs also record this status. No backend enum leaks into the public facade. Uncapped rendering is opt-in and may raise local GPU power use; it is useful for measurement, not the default.


## Logging and local diagnostics

The engine emits tracing events and leaves subscriber ownership to the application. All bundled applications install EnvFilter, using RUST_LOG when valid and info when unset/invalid. Normal startup, shutdown, renderer/window configuration, scene save/load and warnings remain visible. Position, stance, jump, sprint, footsteps, editor events, surface resize and periodic frame statistics are debug diagnostics; raw keyboard/mouse events are trace. Fixture-only repeating player samples are also opt-in. Turning on diagnostics does not change simulation or rendering behavior.

For a local diagnostic run in PowerShell:

```powershell
$env:RUST_LOG = 'info,engine_runtime=trace,engine_platform=debug,engine_render=debug'
cargo run -p engine-sandbox --release --locked --offline
```

Native verification scripts call tools/native_env.py for each child; this sets a targeted diagnostic filter and retains environment/fixture overrides without changing the parent's environment. UBE_TEST_RUST_LOG can intentionally override that test filter; tests that require diagnostic records may fail with a quieter override. The reference benchmark explicitly opts into frame-stat logs too. The logging smoke test deliberately runs unset, invalid and diagnostic RUST_LOG cases independently. Ordinary runs do not need test environment settings.


## Asset root and portable paths (P3 slice 1)

`AppConfig::with_asset_root(path)` overrides `UBE_ASSET_ROOT`, then `<executable directory>/assets`, then `<working directory>/assets`. Relative explicit/environment roots are relative to the launch working directory. Explicit/environment choices must name existing directories and never silently fall through when invalid. The chosen canonical directory/source is logged. A missing automatic development root is retained as an unavailable choice until assets are requested: an application-provided empty/procedural scene with audio disabled can still launch with the embedded default font.

Use root-relative virtual names such as `models/box.glb`, `audio/step.wav` and `fonts/ui.ttf`. Legacy `assets/` prefixes still work with one warning per selected root, shared across models, sounds and fonts. Virtual primary paths reject absolute/drive/UNC/scheme/control characters and parent traversal; canonical files must remain within the root, including Windows junction resolution. glTF relative external buffers/images are checked before loading, with percent-decoded UTF-8 and legal sibling-directory navigation inside root; file/network schemes and escapes are rejected. Data URIs remain embedded data. This is resolution validation for game resources, not an operating-system isolation boundary against concurrent filesystem mutation.

```rust
use engine::AppConfig;
let config=AppConfig::new("My game")
    .with_asset_root("game-data")
    .with_scene_asset("scenes/level.scene.json")
    .with_footstep_sound_path("audio/step.wav")
    .with_ui_font("fonts/ui.ttf");
```

The default startup scene is `scenes/orbit.scene.json` in the selected root and the default step clip is `audio/footstep.wav`. `with_scene_asset` selects a root-relative level. `with_scene_path` remains an explicit filesystem document (relative to cwd or absolute) for authoring tools; F5/F9 workspace paths are filesystem paths as before. Model references inside any scene still use the selected asset root. Sound clip paths configured through AppConfig are virtual asset paths; low-level AudioClip/asset importer APIs remain explicit filesystem services.

The default UI font is read from `fonts/IBMPlexMono-Regular.ttf` when present, otherwise the embedded font bootstraps the UI. An explicitly selected font must exist and parse as supported font data; malformed or over-16-MiB input fails before window creation. Font reads are bounded. Root selection and UI font validation apply to startup, while the same root also resolves first-use runtime models and F9 replacement models. The static importer now parses once, validates external URIs and then uses gltf's public buffer/image import stages; malformed percent-decoded UTF-8 is an error rather than the upstream import helper's unwrap panic.

At the initial P3 root milestone, model reads/uploads were synchronous, cache keys were path-based and asset failures used the old startup/dynamic behavior. Later sections describe the current asynchronous service. Typed handles, placeholders, sharing/eviction, graph/material support, mips/compression, instancing/culling, cooking/packing and hot reload remain required later P3 slices. In particular, a material-only base-color-factor variant is not yet a reliable visual probe; current root tests use an actual geometry variant. No material support is implied by this root slice.

## Stable asset references (P3 identity slice)

Create sidecars before authoring: `cargo run -p ube-asset --release --locked --offline -- new-meta --root assets`. Keep each file and its `.meta` together in version control and during renames. Existing IDs/settings are preserved; duplicate copied IDs and malformed metadata fail with paths. The default runtime still accepts legacy path-only assets without metadata for migration. The strict `AssetRegistry::scan` catches missing sidecars explicitly. Runtime scans at startup/F9; the live watcher and release pack-index reader are later work.

Scene format v2 stores optional `model_id` and the readable `model` hint. V1 files remain readable. Known IDs win over hints, so renaming file plus sidecar preserves scene references. F5 enriches saved path-only references when metadata is registered, and preserves explicit IDs. For programmatic scenes, `ModelReference::new("models/box.glb")?.with_id(id)` carries an existing AssetId. To change the asset, replace its ID as well as its hint. Rust SceneEntity literals now also need model_id. Plain save_scene does no registry scan; it saves the references supplied by the game. Full migration details are in migration/phase-3.md.

## Asset-loading work in progress

The public AssetServer now supplies typed strong/weak leases, worker decoding and owner-thread resumable upload/lifetime coordination. StaticModel::placeholder is an asset-free checker cube. A real incremental renderer adapter is being verified in the internal engine-asset-stream example. The normal application runtime now routes static models through the service, retaining shared leases per scene entity and drawing the embedded checker while Pending/Failed. Service/upload settings, inspector counters and GamePlugin::on_asset_stats are available. Model, texture, material and audio workers are implemented; long churn and current windowed acceptance remain pending. See migration/phase-3.md for API contracts and measured boundaries.

The headless `ube-asset decode-probe --root assets models/BoxTextured.glb` diagnostic checks actual file decode on a worker and reports CPU lifetime/byte-accounting behavior. It is explicitly not a GPU benchmark. GPU byte counters describe requested logical resources, not physical VRAM. Time budgets are cooperative and report nonpreemptible overruns; the byte allowance is enforced for submitted payload data.

Normal model loads return immediately through the internal scene lease map; keep owning models on entities and remove/despawn them to release leases. Set inactive cache to zero when explicitly testing immediate release; the default retains recently used data within 256 MiB. Configure service/upload behavior with AppConfig::with_asset_server_config and with_asset_commit_budget. Defaults submit up to 32 MiB per frame with a cooperative 2 ms target; elapsed overruns are observable in CommitReport. A missing/bad model stays visible as a checker instead of closing the game. Structural scene/config/font/output-device startup errors remain contextual fatal errors; missing or bad clips fail as recoverable silence.

F9 reads/validates a candidate scene and registry in the background and switches only after candidate models and materials are Ready and their poses/UV compatibility validate. Failed candidates preserve the live scene and player. A repaired Failed asset gets an explicit retry; already-Ready content is not automatically reimported by scene reload (asset hot reload is later work). Optional GamePlugin::on_asset_stats receives post-commit state/resource counters before hud(). The debug inspector shows those counters too. AssetStats excludes fixed renderer/font/audio resources and physical driver overhead. Durable world-save behavior remains P4; existing F5 writes an authoring scene clone.


## Asynchronous sound effects (Phase 3 progress)

Register root-relative clips with with_sound_effect(name, path) and return their names in GameFeedback.sound_effects. Footsteps use the configured step clip through the same worker service. Startup no longer waits for sound decoding; requests while Pending or Failed are skipped, rather than queued to play later. Missing/corrupt clips leave the app responsive. Device ownership/open/recovery runs on a separate service worker; Optional output failure continues silently, while Required initial failure stops startup.

Implement the optional GamePlugin::on_audio_stats(AudioStats) to observe clip-binding readiness, skipped requests and actual output-path sample/voice counters. Binding counts include aliases separately; retained CPU bytes in on_asset_stats count the shared asset once. The default controlled-voice cap is64, with priority/oldest stealing and per-asset instance/cooldown admission. Each active voice pins the PCM version it started with; owner maintenance releases its asset lease after completion/cancellation. Counters show PCM pulled by the mixer source before final driver/master-volume output; they do not prove the user heard a sound. The inspector exposes these values too. Bootstrap fonts remain synchronous, and content watcher reload remains later P3 work; WAV/Ogg cooking and loading are available. See migration/phase-3.md for detailed semantics.


## glTF scenes and model hierarchy (Phase 3 progress)

For mesh surfaces, UBE accepts glTF triangle lists, triangle strips and triangle fans in .gltf and .glb files, with or without an index accessor. Export authored normals for asset validation. For a runtime import without normals, UBE generates flat normals per triangle and keeps the corresponding skin weights. The importer counts the expanded triangle data against decode limits. Convert line and point primitives to surfaces in your authoring tool if they need to render as solid geometry.

Model loading now follows the file's default scene (or scene 0), including nested transforms, nonuniform scale/shear and mirrored parts. Repeated mesh references share primitive resources. Unused mesh/image/buffer data is skipped. The static path reports unsupported skin/morph/animation data rather than silently discarding it; animated characters remain a later milestone.

The facade exports StaticModel, ModelGraph, ModelNode and the static load helpers. For asset authoring, inspect model.graph.nodes(), choose an unambiguous name with node_named, and edit a local affine matrix with set_named_local or set_local. Descendants recompose atomically. Call model.baked() only when intentionally requesting duplicated transformed geometry; the normal loaded representation preserves sharing and hierarchy. Independent live instances use the ModelPose/Scene::try_set_model_pose APIs described below. Scene Transform supports positive per-axis scale, while imported model-internal matrices retain exact affine/mirrored values. See migration/phase-3.md and migration/phase-4.md for source changes and explicit limits.


## Frame draw memory and telemetry (Phase 3 progress)

Use AppConfig::with_frame_draw_limits(FrameDrawLimits { staging_bytes, uniform_bytes }) to bound the accounted draw-record and uniform arenas. Defaults are 16 MiB / 64 MiB, further limited by GPU alignment/size. Invalid settings fail contextually; when a scene exceeds the usable record count the renderer draws a leading prefix and warns once per pressure episode. This protects staging before graph expansion and does not cap all scene, decoder or driver memory. The later batching/culling implementation remains required.

GamePlugin::on_render_stats(FrameDrawStats) receives post-render counts, retained arena bytes and growth/pressure state. Test presented before treating a skipped surface attempt as a displayed frame. The HUD built for the current frame can use the prior completed callback's values. CPU record/uniform arrays retain and reuse capacity; zero warm growth refers to those arrays, not all engine/driver allocations. See migration/phase-3.md for limits and semantics.


## Move a model part independently

Override `fixed_update_with_context` to use `context.assets().try_set_node_local(scene, entity, "Door", local_columns)?`. Read the original node local matrix with `with_model`; the edit replaces that local matrix for this entity. Another entity using the same model keeps its own pose while sharing geometry/images. Use the checked asset view for game edits so missing/ambiguous parts and invalid matrices reject before mutation. Clear with `try_set_model_pose(scene, entity, ModelPose::new())`. `node_world` supplies explicit attachment coordinates; visual poses do not alter colliders. This is static hierarchy posing, not skeletal animation.

F5 writes Scene v4 with optional pose and material intent; v1/v2 still load without poses, and v3 poses remain readable. F9 rejects invalid candidate poses and preserves the live scene. Cache limits, fallback semantics and source migrations are documented in migration/phase-3.md.


## Surface materials

Imported glTF surfaces now retain their tint, optional image, emissive settings, sampler, transparency/cutout and double-sided state. Textureless surfaces no longer require UVs. UV0 and UV1 are supported; referenced missing/other UV sets reject. A procedural `TexturedMesh` uses `material: Arc<MaterialData>` and each `ModelVertex` initializes `tex_coord` and `tex_coord_1`. Use `MaterialData::textured(image.into())` for the former base-color-image path. Material data is immutable; independent handles, low-level overrides and per-entity Scene material references are available. Windowed acceptance of the new Scene path remains pending an idle desktop. Metallic/roughness/normal/occlusion data is preserved for the PBR lighting stage, not yet shaded. See migration/phase-3.md for exact rendering, sharing and memory boundaries.


Standalone material files use version-1 `.material.json` with root-relative texture references (optional IDs plus path hints). Load TextureAsset/MaterialAsset through AssetServer and keep their strong handles; independent models reuse shared data/GPU resources. Low-level renderer users set RenderItem.material_override after checked material_binding_for_model; a released/incompatible token displays the checker material. Procedural TexturedMesh literals also initialize uv_sets to indicate authored UV channels. See migration/phase-3.md for the schema, byte accounting, limits and current high-level integration and verification boundaries.


To change an object's whole surface independently, call `scene.try_set_material(entity, Some(MaterialReference::new("materials/paint.material.json")?))?` from your game update. The model remains shared with other objects. Clear with `None` to restore embedded surfaces; remove the model to clear both. Replacing the model retains your material intent and rechecks UV support. One override covers all primitives of that object, not named material slots.

Loading is asynchronous. Read `context.assets().material_state(entity)` and `with_material` on the committed snapshot, or use `validate_material(scene, entity)` to require that the current references are committed and compatible. Pending, failed or missing-UV overrides show the checker; failures keep the app running. Implement `on_material_stats` to observe binding counts separately from unique asset-memory totals. F5 stores path plus known ID; F9 rejects incompatible candidates before replacing the live scene. An ID takes priority over its hint, so changing only the hint does not change a known asset. Visual material edits leave collision unchanged. This new normal-runtime flow has CPU/build verification; its prepared visual acceptance is still NOT RUN while the desktop is in use.


Model loading now checks compressed source, selected buffers, geometry counts and image headers before large output allocations. The service's decoded-byte allowance (default 512 MiB) independently limits model input, selected buffer input and selected geometry/image output; final retained accounting still applies. PNG/JPEG images are limited to 16,384 per side and 64 MiB encoded input. A small compressed file with enormous declared dimensions fails recoverably instead of expanding first. Split large source files or tune the existing service allowance deliberately. These bounds do not cap all temporary/parser/driver memory or certify minimum-PC performance. See migration/phase-3.md for precise scope and format compatibility.


Worker-decoded textures now include mipmaps for distant surfaces. The loader generates the smaller levels in the background, filters sRGB color in linear light and retains separate linear-data levels. Uploads remain incremental and account for every level. No-mip samplers still select level zero. For a procedural TextureData literal, add `mips: Vec::new()`; call `.generate_mips(pixel_limit)?` on a worker when you want a full chain. CPU memory includes both lower variants; GPU memory includes the selected chain. Opaque/emissive color remains independent of alpha. Compression and material-specific edge/normal filtering are later pipeline work. Headless GPU readback passed in both builds, while full windowed visual acceptance remains pending an idle PC. See migration/phase-3.md for exact contracts and limits.


You can now cook a PNG/JPEG to DDS with `ube-asset cook-texture --root assets --format bc7 --output cooked/wall.dds textures/wall.png`, then inspect/decode it with `ube-asset check-texture --root cooked wall.dds`. BC5 preserves two linear channels and BC4 one; RGBA8 is also supported. Existing files need explicit --force. Reference the DDS from a TextureAsset or standalone material texture path to load it asynchronously. The renderer requests/checks BC support and uploads eligible complete aligned BC blocks directly, with decoded RGBA fallback when the device policy/format/space cannot use those blocks. Telemetry separates nominal, planned and actual logical bytes; this is not a physical VRAM or minimum-PC claim. Normal-map Z semantics belong to later material work. See migration/phase-3.md for supported files, bounds, notices and verification limits.


## Automatic asset cooking in development

Use `cargo run -p engine-sandbox --features engine/development-cook` for a developer build with the existing native model/image/audio cookers. Debug AppConfig then defaults to target/asset-cache; normal feature-off builds and release AppConfig defaults keep automatic cooking disabled. This explicit feature keeps shipping runtime graphs free of native cook libraries. To select a cache in either profile, use `AppConfig::new("My game").with_development_cook_cache(Some("target/asset-cache".into()))`; pass None to disable it. Replacing the entire AssetServerConfig also replaces this policy. Low-level AssetServerConfig defaults to development_cook_cache=None; set that field explicitly for custom server consumers. Enabling a cache without the feature fails configuration validation. Relative cache paths are anchored once when the server is constructed.

Keep referencing the original source paths/IDs from scenes and sound bindings. Normal model, texture, material and audio loaders capture source/dependency/sidecar bytes, cook on background workers, then consume a verified cache object. Cold requests produce the object; new-server warm requests verify current inputs and skip the producer. Run new-meta for sources before starting; invalid/missing/stale metadata, settings, source data and cache publication failures are errors, with no silent raw/stale fallback. Filesystem source changes require a fresh registry/server or the existing explicit reload path until the watcher is implemented. Warm development loads still require source files; source-free release packing is separate.

Models use optimized .ubem payloads, standalone materials .ubemat, images DDS and audio Ogg. Existing exported .ubem/.ubemat bypass cooking; compatible complete DDS/Ogg pass through their producer unchanged. Source identity and normal typed sharing/leases/failure handling remain in place. AssetStats.cooking/AssetServer::development_cook_stats expose saturating cumulative requests/hits/builds/repairs/race-reuses/producers/failures; snapshots are not transactional across workers. Custom loaders can call LoadContext::cooked_bytes with CookAssetKind while retaining their source identity.

This mode does not write source sidecars, watch source changes or pack release assets. It reuses the existing producers, including their format/quality/budget limits; material/model embedded image handling is unchanged. Source/working/native memory and time are not a hard process cap, disk pruning/quotas remain pending, and cancellation is cooperative around capture/cooking/publication rather than interrupting native codec calls. Current windowed/scene/UV/filter/target-PC/owner acceptance remains separately pending; headless resource tests do not establish those results.


## Shipping an asset bundle

Run `ube-asset pack --root assets --output assets.pak --json`, then `ube-asset check-pack --json assets.pak`. The source root needs valid metadata and budgets.toml. Keep original model/material/sound references and IDs; the bundle index maps them to cooked bytes. Put assets.pak beside the executable, or select it with `AppConfig::with_asset_root("path/to/assets.pak")`/UBE_ASSET_ROOT. Explicit loose roots remain available for authoring. Missing or damaged packed resources fail through normal asset handling; the engine does not search loose files for them.

Normal root-aware model, texture, material and sound loading works without the source folder. Scoped scene loading uses load_scene_from_asset_root; fonts use the same packed root. Existing workspace scene editing/reload stays explicit filesystem I/O. Custom readers can use AssetRoot::read_view/read_limited; packed resources have no loose filesystem path. The current prefab payload is a validated scene document, while prefab authoring/instantiation remains later tooling.

The immutable Windows mapping uses a private temporary backing copy, so plan for one-pack-size startup I/O and temporary disk per independent open. Cloned roots/views share it. pack_mapped_bytes reports the mapped virtual/file size, independently of managed decoded CPU bytes; it is not physical RAM/VRAM usage. Large-pack/minimum-PC measurements and full windowed acceptance are still pending. Keep the existing third-party/model/font notices with a final distribution; the asset bundle is one part of shipping.

## Refreshing one loaded resource

For an explicitly changed loose asset, call `server.reload(&handle)` and continue the normal owner-thread `commit` loop. The handle stays Ready with its previous resource while the replacement decodes/cooks and uploads. Query `server.reload_state(&handle)` for Pending, Applied or Failed; a failed replacement keeps the working version. Aliases retain the same public key. Update the registry first if metadata or registered paths changed. Packed assets are immutable. See the migration notes for custom uploaders, staging limits and memory accounting.

For automatic editing feedback, build with `engine/development-watch`. AppConfig enables watching for loose roots in debug builds with this feature; release builds default to disabled. Existing model/material/texture/audio handles refresh through the same staged path, including recorded image/buffer dependencies. Bad edits retain the working resource and recover on a later corrected edit. `with_development_watch(None)` disables watching while retaining cooking; `with_development_cook_cache(None)` disables both. Direct AssetServer users must explicitly configure both watching and a cook cache. Watch statistics and service errors are available on the server. Scene F9/workspace reload stays separate. The current verification uses actual Windows events and headless GPU readback; visible gallery/game acceptance is still pending.

## Controlling development cache growth

Cook caches now default to 4 GiB, 4096 entries and 30 idle days. Adjust `CookCachePolicy` through `AppConfig::with_development_cook_policy` or the asset-server configuration. Old disk objects can be removed while loaded resources continue using their owned CPU/GPU data. Keep game references on original source IDs/virtual paths and use explicit exports for stable files; temporary cache-object paths are not permanent asset references.

Inspect with `ube-asset cache-info --cache target/asset-cache --json`. Reclaim older data with `ube-asset cache-prune --cache target/asset-cache --cache-max-bytes 4294967296 --cache-max-entries 4096 --json`. Add `--cache-max-idle-secs 0` to prune all recognizable idle objects, or `none` to disable age cleanup. The same quota flags work on cook and pack. Unrelated files stay intact; busy/unrecognized/reparse entries are reported and may prevent quota recovery. Limits cover managed logical cache data, with temporary publication copies and filesystem overhead separate. See migration notes for exact locking, bounds and failure behavior.


## Preparing mesh collision

Model cooking defaults to automatic triangle/hull data. In a model sidecar, set settings.cook.collision to auto, none, trimesh, convex_hull or both. Explicit requested shapes fail the cook if unavailable; auto reports why a shape could not be made while preserving rendering. Check the cook command's collision_status array. Planar surfaces can have triangle collision without a solid convex hull.

Inside an asset model callback, call model.collision_mesh(primitive_index), then triangle_mesh() or convex_hull() to access cooked position/triangle slices. Data is primitive-local unless the model was baked. Validate once and retain the resulting physics shape; the getter checks for stale public mesh edits. Source/v1 exports need recooking for collision. This milestone prepares geometry for P5: loading a model does not yet attach a physical mesh collider to a scene entity. Existing character/primitive collision behavior is unchanged.


## Preparing tangent-space normal maps

Cooking now preserves authored tangents and creates missing MikkTSpace frames for both available UV sets, including mirrored seams. A normal-textured source needs usable UVs for its requested basis; invalid/missing bases fail clearly. Cook JSON reports tangent_frames_uv0/uv1. Custom ModelVertex literals can use ..Default::default() for unavailable frames, or provide validated tangent/tangent_1 values with signed handedness. Existing v1/v2 exports still load, with unavailable tangent frames until recooked. The renderer uses these frames for RGB and BC5 normal maps. On older exports without stored frames, it derives the basis from the triangle and its UVs. Re-cook for smooth MikkTSpace shading across mirrored seams.

### Vertex paint from glTF and GLB

The importer reads `COLOR_0` as linear RGB or RGBA. It accepts float channels and
normalized unsigned 8-bit or 16-bit channels. The shader multiplies vertex RGB
by the material's base color and texture. RGB inputs supply an alpha of 1.
Painted alpha participates in material masking and blending, including cutout
shadows and editor picking. Choose a masked or blended material to use opacity.

Procedural `ModelVertex` values default to opaque white. Runtime vertices occupy
88 bytes. The cooker writes geometry v6 and character v7 when the mesh needs
paint. Unpainted assets keep their previous on-disk format.



## Larger prop scenes

Repeated references to a ready model now share instanced draws when their mesh, material and pipeline state match. Models outside the camera frustum are skipped using conservative bounds; mirrored/nonuniform/posed instances retain their own transforms and normal matrices. Transparent objects keep their depth order. F3 shows actual draws, visible instances, triangles and culled count. FrameDrawStats.staged_draws counts visible primitive instances, while draw_calls counts submissions. Existing frame memory limits remain active.

Use examples/stress for repeatable background checks: cargo run -p engine-stress --release -- --headless --props 5000 --frames 65 --warmup 20 --compare --output artifacts/stress.json. This fixed generated grid tests the shared render path; it is not the planned city/game art or a target-hardware performance certificate. Normal-map lighting and resource churn acceptance remain later work.


### Modular building example

Run `cargo run -p engine-modular-kit --release` for a two-shell kit walkthrough. `-- --root PATH` selects either a loose directory or source-free pack. It uses only engine's public facade for scene loading, mapped E action, named door poses and collider-hinge updates. `engine::load_scene_from_asset_root(&root, path)` exposes the runtime's existing validated loader for either root type; filesystem load_scene remains available. Rebind stored entity handles in on_scene_replaced. See examples/modular_kit/README.md for dimensions, generation/identity policy, controls and remaining upper-floor/lighting/animation limitations. The diagnostic capture feature is optional tooling and is not enabled by the walkthrough.


### Optional or required audio output

Audio is optional by default. A missing device lets the application continue with silent output while the service retries. To require it at startup:

```rust
use engine::{AppConfig, AudioOutputPolicy, AudioOutputSettings};
let config = AppConfig::new("My game").with_audio_output(AudioOutputSettings {
    policy: AudioOutputPolicy::Required,
    ..Default::default()
});
```

Disabled opens no device-service thread. without_audio clears default footsteps/effects and disables output. Adding a sound binding afterward preserves the older reenable-Optional behavior; an explicitly configured Disabled policy stays disabled. The default retry interval is2 seconds (validated100ms..60s). Required waits for its first device result; Optional starts the worker in the background. Driver calls can block and cannot be preempted, including during shutdown; there is no hard latency certificate. Device recovery follows stream faults and observed default-route changes. Old transient sounds cancel and release their voice leases on the next reap; fresh sound requests can play after recovery. Ready-clip requests during silent/starting output advance on a silent wall clock. Recovery cancels those transients before attaching the new device; nothing queues for surprise replay. Explicit Disabled or an unavailable service rejects requests and increments AudioStats.skipped_no_output. Spatial emitters and buses are now available below; streamed music and saved volumes remain later P6c work.

GamePlugin::on_audio_stats reports the device state (Disabled/Starting/Silent/Active), output format, open/failure/loss/route counters and cumulative playback consumption. F3 shows a subset. Settings validation returns the engine-owned AudioOutputSettingsError; no backend configuration types are needed by the game. Existing sound decoding and scope/asset identity rules remain unchanged.


### Controllable short sounds

Keep `GameFeedback.sound_effects` for default one-shot effects. For control, return a `SoundRequest` in `sound_requests`; its caller-chosen request_id is returned exactly once to `GamePlugin::on_voice_started` with `Result<VoiceHandle, VoiceError>`. Store the successful handle in your game. `set_gain` accepts0..4, `set_pitch` accepts0.25..4, and `set_paused`/`set_looping` update that voice. `stop(Duration)` requests a linear stop fade up to60 seconds; zero stops at the next mixer block. Finished/stopping handles reject subsequent changes. A stolen/recovered voice's old handle cannot affect a replacement.

```rust
use engine::{AppConfig, GameFeedback, SoundPolicy, SoundRequest, VoiceSettings};
use std::time::Duration;
let config = AppConfig::new("My game")
    .with_sound_effect("impact", "audio/impact.wav")
    .with_sound_policy("impact", SoundPolicy {
        cooldown: Duration::from_millis(40), max_instances: 4,
    });
let feedback = GameFeedback {
    sound_requests: vec![SoundRequest {
        request_id: 7, sound: "impact".into(),
        settings: VoiceSettings { gain: 0.7, priority: 10, ..Default::default() },
    }],
    ..Default::default()
};
```

`AudioOutputSettings.voice_limits` defaults to64 voices,1024 sound-history groups and a conservative256MiB retained-source budget; allowed ranges are1..256 voices,1..4096 groups and1byte..2GiB. The byte budget counts each voice's entire shared PCM plus voice/control metadata, so aliases overcount memory rather than escaping the budget. It excludes the asset cache, transport/driver buffers and application-owned handle copies. Retirement retains at most another voice-cap of sources and frees them outside PCM rendering. Admission rejects memory/history/policy failures without stealing a valid voice; otherwise a full pool steals the lowest eligible priority, then oldest voice. Per-sound defaults are no cooldown and8 instances. Cooldown/instance limits apply before global stealing. Clip aliases share one admission group and must configure identical policies, including footsteps through `with_footstep_sound_policy`.

`AudioStats.voices` reports controlled-voice admission, steals, rejection, clocks and retained-source bounds. Aggregate `playback` also includes legacy low-level sources. Controlled consumed samples count stereo48kHz contributions before final clipping, including paused/muted zero samples; silent clock advances produce no mixed/nonzero output counts. Legacy low-level sources retain original input-sample accounting. These observations precede hardware output and do not prove audible delivery. The persistent mixer uses bounded128-frame blocks and a mutex, not a lock-free or hard-real-time guarantee; handles may take one block plus transport buffering to affect audible samples. Gain/pitch are immediate block-observed controls; stop fade is linear. Stereo/mono conversion uses the first two channels or duplicates mono; surround/HRTF and high-quality resampling are not claimed.

`OfflineVoiceMixer` uses the same production voice engine to render caller-owned stereo48kHz buffers without opening a device. `advance_silent(frames)` advances deterministic clocks/lifetimes without producing PCM. This supports automated scene/audio checks; physical device/listening acceptance remains separate. Short sounds remain entirely decoded assets. Streaming, saved volume settings and physical/listening acceptance remain required for full P6c.


### Buses, camera listener and attached sound emitters

`VoiceSettings.bus` defaults to `AudioBus::Sfx`; other voice destinations are Music/Ambient/Ui/Voice. Master controls managed game-voice output and cannot be a voice destination. `AudioOutputSettings.mix` supplies initial `AudioMixSettings`; levels are finite0..1 and multiply with the per-voice gain. `with_level(bus, level)` returns a validated settings copy. Return a complete settings value in `GameFeedback.audio_mix` to change it at the fixed-step boundary; `GamePlugin::on_audio_mix_result` reports success/failure exactly once per submitted update. Invalid settings leave the working mix intact. `AudioStats.mix` reports settings, listener and current music-duck gain; F3 shows a subset. Settings are currently in memory; P4-backed volume persistence is still required.

Default ducking reduces Music to0.35 while a Voice-bus source is live, unpaused, unmuted and in audible range. Logical active voices hold the duck even across zero-valued source samples. Attack/release are linear80ms/300ms by default; configurable gain0..1, attack0..5s and release0..10s. A zero duration changes immediately on the next mixer frame. Pause, zero voice/bus/master gain, leaving spatial range, completion and stopping release the duck. Other buses keep their levels. Timing changes retarget an active envelope from its current gain. Silent output advances these clocks/lifetimes too; a batch is divided at voice end/fade boundaries, with at most voice-cap+1 rounds if concurrent edits change those boundaries. Concurrent control writes are observations at mixer boundaries, not timestamped scheduling.

Set `VoiceSettings.spatial = Some(SpatialSettings { position, min_distance, max_distance, rolloff })` for a fixed world source, and change it later with `VoiceHandle::set_spatial`; None preserves stereo/non-spatial output. Positional sources downmix their first two channels to mono, then use equal-power stereo panning relative to the camera's rendered position/forward/up. At center the two channel gains are1/sqrt(2); directly left/right gives all energy to that channel. The normal listener follows the same interpolated camera used to render first/third/top-down views. Existing movement footsteps now use their world position.

Distances require0<min<max<=1e6 and finite per-axis world positions within+/-1e6. Gain is1 inside min and0 at/beyond max. Linear rolloff is `(max-distance)/(max-min)`. InverseSquare uses `((min/distance)^2-(min/max)^2)/(1-(min/max)^2)` between the limits, reaching zero continuously at max. These are stereo distance/pan controls; occlusion, reverb, Doppler, surround and HRTF are not implemented. Listener basis/position and spatial updates validate atomically, preserving the previous valid value on failure. Spatial control snapshots are coherent per128-frame mixer block; render callbacks perform no decoding, file or device operations.

Use `GameFeedback.emitter_requests` for a source tied to a scene entity:

```rust
use engine::{EmitterRequest, GameFeedback, SoundRequest, SpatialSettings, VoiceSettings};
fn attach_hum(entity: engine::Entity) -> GameFeedback {
    GameFeedback {
        emitter_requests: vec![EmitterRequest {
            entity, local_offset: [0.0, 1.0, 0.0],
            sound: SoundRequest {
                request_id: 22, sound: "machine_hum".into(),
                settings: VoiceSettings {
                    looping: true, spatial: Some(SpatialSettings::default()),
                    ..Default::default()
                },
            },
        }],
        ..Default::default()
    }
}
```

The clip name must already be registered. Results use the same `on_voice_started` callback and voice pool/cooldown/instance/memory limits as ordinary sound requests. Local offsets follow entity and ancestor translation/rotation/scale. While attached, the engine updates the source position and preserves the handle's current distance/rolloff/spatial choice. None makes it non-spatial while retaining entity lifetime. Despawn/generation change, invalid derived position or scene replacement stops the attached voice; a reused slot never resumes it. Unattached music/UI/one-shots keep their normal lifetimes. Emitter requests dispatch before ordinary sound requests within a feedback batch. These are runtime attachments; persistent emitter components/prefab authoring reconcile with P4 rather than inventing a second save format. Full streamed-music/moving-emitter example and physical/listening acceptance remain open.

A scene or prefab can store its own sound name, gain, distance range, rolloff and spatial flag. Register the name with `AppConfig::with_sound_effect` or `with_streaming_sound`. The game chooses when to start the sound. For example, attach a registered vent loop to a rooftop fan, then request it when the fan receives power.

```rust
use engine::{AudioBus, AudioEmitter, EmitterRequest};

scene.try_set_audio_emitter(fan, Some(AudioEmitter {
    gain: 0.45,
    max_distance: 18.0,
    ..AudioEmitter::new("vent")
}))?;
if let Some(mut request) = EmitterRequest::from_scene(scene, fan, request_id) {
    request.sound.settings.looping = true;
    request.sound.settings.bus = AudioBus::Ambient;
    feedback.emitter_requests.push(request);
}
```

For prefab JSON, place the following record in a node's `data.components` array. The gain range is 0 through 4. Distances must satisfy `0 < min_distance < max_distance <= 1_000_000`. Rolloff accepts `linear` and `inverse_square`. With `spatial` set to false the sound still follows the entity's lifetime. The descriptor survives scene saves and prefab overrides. Each playback request reads its current values. Use the returned voice handle for changes to a sound already playing.

```json
{"type_name":"engine.audio_emitter.v1","value":{"sound":"vent","gain":0.45,"min_distance":1.0,"max_distance":18.0,"rolloff":"linear","spatial":true}}
```



Bus/duck/spatial controls apply to the managed runtime voice path. The compatibility low-level AudioSystem/play_tracked APIs submit raw transport sources and bypass that policy; normal AppConfig/GameFeedback sound requests use managed voices. Mixed/nonzero diagnostics describe source contributions before the music-duck multiplier and final clipping, rather than a hardware loudness meter.


## Streamed music and ambience

Register `AppConfig::with_streaming_sound("city", "audio/city.ogg")` (WAV also works). `with_streaming_sound_settings(name, path, AudioStreamSettings)` customizes the per-play decoder/ring/input limits; `VoiceSettings.looping` controls playback looping. Names must be nonempty and unique across clip and stream bindings. `without_audio()` clears both; explicit Disabled stays disabled if bindings are added afterward. Use the existing `SoundRequest` or `EmitterRequest`, select Music/Ambient and looping/gain/spatial settings in `VoiceSettings`, and retain the result from `on_voice_started`. Stream handles support the same controls plus `seek(Duration)` and transport `stream_stats()`.

Prepared StreamAsset resources load on AssetServer workers through the scoped root and share canonical typed handles/IDs. Loose WAV/Ogg files open and stay pinned; streaming bypasses automatic development cooking to avoid a full-clip preprocessing decode. Explicitly cooked Ogg resources work from loose roots or immutable Audio pack blobs. Pack views report the entire retained immutable mapping, including unrelated blobs, rather than just the sound length. Each prepared resource conservatively counts its entire backing against the asset retention budget; each stream reservation includes it too. These separate conservative budgets may count shared mappings more than once. Large packages can reject even for a tiny sound; configure budgets deliberately or split packages. This is not a measured full-process heap bound.

Active decoder sources retain their original pinned input through file replacement and asset reload. New voices use the published replacement; a failed reload keeps the last valid resource. Canonical handle leases survive removed bindings until the voice ends; decoder reservations survive until deferred worker cleanup completes. Pack snapshots never fall back to neighboring loose files. Alias policies must match within a typed stream asset and share its limits; clip and stream decoding are distinct typed asset registrations. RuntimeUploader commits stream resources without GPU upload.

The automated scoped proof exercises actual AppConfig/GameFeedback callbacks and production offline mixer PCM from short/long WAV/Ogg in loose and source-free packed roots in both profiles. Device-service recovery has separate synthetic-device PCM evidence. A native window, actual hardware/listening, the complete moving-emitter/music example, persisted settings and integrated performance certification remain pending.


## Audio Lab example

Run `cargo run -p engine-sandbox --release -- --audio-lab` from the repository when the desktop is available. It opens a normal game window with Optional audio output and uses only the public engine facade. WASD/hold-right-mouse/V retain normal movement/look/camera behavior. The orbiting textured cube is a spatial looping chirp beacon; grounded movement produces positional footsteps. Original90-second Ogg music streams on Music rather than decoding a full clip.

| Key | Action |
| --- | --- |
| P | Pause/resume streamed music |
| M | Mute/unmute Music bus |
| K | Seek music to45seconds |
| G | Fade out/restart the moving beacon |
| F | Positional Voice-bus pulse at the cube, briefly ducking Music |
| X | Request64 quiet low-priority pulses against16voice slots; music/beacon have higher priority |

The HUD reports output status, controls, admission counts and errors. The app waits for ready bindings, correlates start results and retries ended/unavailable music/beacon requests at most twice per second. This restart is an explicit demonstration policy; the engine does not replay old device-lost transients automatically. Scene replacement stops the old beacon and creates a new attachment; unattached music continues normally. Footsteps/pulse aliases intentionally use matching per-asset policies. Original asset provenance/regeneration is in assets/audio/README-audio-lab.md.

Automated example tests drive the real input map, streamed pause/seek/resume, movement/pending requests and scene replacement without opening a device/window. Scoped runtime proofs now run through RuntimeUploader with a backend that rejects unexpected GPU work. `tools/audio_resource_smoke.py FIXTURE_DIR OUT` adds explicitly paced10-second64-voice/4-stream native measurements for long WAV/Ogg and the original demo music in debug/release. It records per-block processing quantiles/deadline misses, positive-controlled caller-thread heap operations, queue/underflow/lifecycle and sampled process memory. The default diagnostic measures the production scoped asset/request/offline-mixer owner span, including automatic owner-thread cleanup; stop-time owner deallocations are expected and separately reported. Add `--callback` to measure the actual production Rodio mixer callback through synthetic device ownership, asserting zero steady/stop callback allocation and deallocation. Both use a paced128-frame48kHz schedule; neither opens an OS audio driver. Each source must consume at least480000native frames, so ordinary clips cannot mask stalled streams. A shared test-only positive control proves the allocation probe detects heap operations. Timings/RSS are host observations, not universal memory/real-time bounds or minimum-PC certification. Interactive visuals, real device lifecycle/listening and persisted volumes remain outstanding.


## First CPU movement playtests

The public `engine::playtest` module provides PlaytestScenario, ReplayInput/RecordedActions, position/grounded/stance assertions, record_playtest/replay_playtest and protected JSON result writing. This first G12 stage runs the existing fixed player/controller/physics functions shared with the live runtime. It does not create a window/device, run game plugins, load assets or render. Model-backed scenes reject explicitly until resource-ready replay integration is added.

Build `engine-sandbox`, then use its non-windowed mode from the repository:

```text
target/release/engine-sandbox.exe --playtest fixture artifacts/my-playtest/scenarios
target/release/engine-sandbox.exe --playtest record artifacts/my-playtest/scenarios/default.json artifacts/my-playtest/default.jsonl artifacts/my-playtest/record.json
target/release/engine-sandbox.exe --playtest replay artifacts/my-playtest/scenarios/default.json artifacts/my-playtest/default.jsonl artifacts/my-playtest/replay.json
```

Create `artifacts/my-playtest` first; the fixture directory, trace and report paths must be new. A failing assertion still produces a completed trace and JSON with passed=false, plus an unsuccessful process exit. Corrupt, incompatible or incomplete traces produce a bounded JSON error and unsuccessful exit. Existing files are never overwritten. A failed recording may leave an incomplete trace for diagnosis; replay rejects it.

Scenarios contain a validated box-collider scene document, complete character/camera settings, starting capsule centre, camera mode, explicit seed, per-tick action snapshots/look and exact-tick assertions. In Rust, use `ReplayInput::capture(&input.consume(), [yaw,pitch])` to capture the actual routed ActionState, including contexts/order, fractional analog values and taps that press/release in one tick. Semantically default positive-zero actions are omitted; retained values/edges restore losslessly. Seed is recorded metadata here; this driver does not yet execute a game's RNG or plugin.

Ticks are1-based post-update observations at16,666,667ns; position/radius uses the capsule centre, not feet/eye position. The two generated examples exercise collision, jumping, crouch/stand and camera-mode inputs using default/custom character settings. Arrival regions reflect real kinematic collision/skin behavior; they are not an assertion of idealized nominal velocity integration. Player snapshots include pose, stance, sprint and grounded state. Replay reports the first exact numerical snapshot divergence and marks unexecuted assertions failed.

Version1 JSONL has header/tick/footer records, contiguous tick IDs, SHA256 over header/ticks in its footer, and a full-file trace_sha256 in the report. Fingerprints bind the actual executable and canonical full scenario; build identity is stricter than a package version. Rebuilds/profiles can require new recordings. The complete trace is bounded/validated before simulation starts:64MiB files,256KiB lines,1..108000ticks,16contexts,256actions/context/1024actions/tick, validated names and finite bounded values,256assertions. Same-build/same-machine repeatability only; checksums detect corruption and do not authenticate an author.

These commands are explicitly --playtest record/replay to distinguish the CPU movement tool from the controlled native sessions below. P4 entity/component assertions, error-log assertions, windowed acceptance and the final15–20minute survival-loop/packaged acceptance remain required; full P8 is not complete.

### Captured assets and seeded simulation hooks

Before starting a reproducible game session, capture its asset input view and retain the typed capture in AppConfig:

```rust,no_run
use engine::{AppConfig, AssetRoot, AssetSnapshotLimits};

fn session_config() -> Result<AppConfig, Box<dyn std::error::Error>> {
    let root = AssetRoot::discover(Some(std::path::Path::new("assets")))?;
    let captured = root.pin_for_replay(AssetSnapshotLimits::default())?;
    println!("asset input SHA256: {}", captured.fingerprint());
    Ok(AppConfig::new("My game")
        .with_captured_assets(captured)
        .with_simulation_seed(42))
}
```

Capture and final-owner cleanup perform blocking filesystem work; run capture at startup or on a worker and release final owners away from time-critical callbacks. On Windows, loose capture copies every regular file, including metadata and external model dependencies, into an owned temporary directory. Read-sharing guards protect copied bytes; original files remain editable. Cloned roots, configuration, asset servers and workers retain that private view until the final owner drops. A packed capture retains the already-open immutable backing rather than reopening its source path. Use with_captured_assets, not with_asset_root(captured.root().path()), so ownership and the frozen namespace survive. A later with_asset_root explicitly clears the capture selection.

Default capture limits are4096 entries and2GiB; loose entries include the root and directories, while packed entries count files and byte usage counts the complete backing. Custom limits accept1..65536 entries and1byte..64GiB; loose directory depth is at most64. Capture rejects reparse entries, unsupported file types, non-UTF8 or noncanonical portable paths, and exceeded limits. Loose capture currently requires Windows. Capture is not an atomic transaction against concurrent source edits: its fingerprint identifies the bytes actually copied. It does not isolate a hostile process with access to the temporary directory. Hashing uses sorted file names/lengths/bytes for loose roots and the actual complete immutable mapping for packs; equivalent files at different physical loose-root locations match. Empty directory layout does not contribute to the loose content fingerprint. Captured roots reject metadata creation and asset reload, disable development watching and exclude subsequently added private files/dependencies from resolution. Normal roots retain their existing behavior.

Within GamePlugin::fixed_update_with_context, context.simulation_tick() exposes a SimulationTick with seed(), number() and sample(stream_id). The configured seed defaults to0. Tick numbers start at1, advance once per executed fixed step, and reset on scene replacement. Rendering-only frames and time discarded by the catch-up cap do not advance the counter. sample returns a versioned u64 keyed by seed/tick/stable game-owned stream ID; asking twice for the same stream in one tick returns the same value, independent of query order. Use distinct stable IDs for distinct decisions. It does not capture arbitrary plugin state or control other RNGs, and is not a cryptographic API. Record SimulationTick::ALGORITHM_VERSION with game replay metadata.

context.assets().scene_ready(scene) returns Ok(false) while current model/material/pose bindings are pending or stale, Ok(true) when they are ready, and Err for a known load or pose/material validation failure. Entities without models need no model resources. Audio bindings have separate on_audio_stats reporting. This query does not automatically pause the simulation clock. The controlled native session below adds file routing, automatic resource gating and explicit game observations. The prerequisite-only offscreen proof exercises worker/GPU loading and seeded context samples; full native-window/game acceptance remains distinct.

### Controlled native record/replay

Use engine::playtest::live::LiveSessionConfig with AppConfig::with_playtest_session. These are diagnostic sessions with physical audio explicitly disabled; the sandbox flags select that policy. Normal application runs retain their audio and per-frame callbacks; both modes now share fixed-tick gameplay and feedback finalization.

```text
target/release/engine-sandbox.exe --record artifacts/my-session/live.jsonl artifacts/my-session/record.json 600
target/release/engine-sandbox.exe --replay artifacts/my-session/live.jsonl artifacts/my-session/replay.json
```

Create the parent output directory first. An optional scene path follows the tick count for --record, or the report path for --replay. Paths must be new for reports and recording output; replay input is read-only. The sandbox still supplies its ordinary scene updater. The CPU --playtest commands remain available separately and continue to reject model-backed CPU scenarios.

For your own application, select LiveSessionConfig::record(trace, report, ticks) or ::replay(trace, report), optionally .with_asset_limits(limits), then supply it to AppConfig. Explicitly disable physical output using without_audio, or configure Disabled output while retaining resource bindings. Sessions automatically capture the selected asset root using those limits, bind the actual executable SHA256, captured content, character/camera settings, seed, fixed timestep and sample algorithm version, and validate the complete replay file before creating the native window. An initial player/scene/game observation must match before the first tick; replay restores recorded initial yaw/pitch so input during loading cannot change that initial view. Rebuilds or asset/settings changes require a new recording.

Games with a GamePlugin must opt in with a pure, stable playtest_state method. Return Some canonical versioned text containing the game-owned state that should be checked, or a digest of a larger canonical state. The maximum is16KiB of UTF8; default None rejects live sessions with plugins. This is observation and comparison, not automatic game-state restoration or serialization of hidden RNG state. All game-owned initialization and RNGs must still be reproducible. SceneUpdate closures are observed through resulting scene fields, but their hidden state is not automatically exposed.

At each fixed boundary, a session waits for current scene model/material/pose bindings and configured audio asset bindings, preserving tick number while waiting. Rendering/worker commits continue; failed bindings or30seconds of observed pending readiness fail the session. Once ready, it consumes routed actions/look, runs actual player physics and the resource-aware game hook, applies scene update and per-tick physics/respawn feedback, then compares the complete player observation, a fingerprint of scene-document fields/poses plus transient entity generations, and the explicit game snapshot. Dynamic model requests can pause the remainder of a catch-up batch until committed. Completion/divergence stops before another tick runs. Ordinary and recorded gameplay share one fixed-step dispatcher: valid respawn feedback finishes after scene update/collision sync and before another tick runs. Consecutive respawns apply in order. Zero-tick frames still synchronize external collision edits without running gameplay. Invalid respawns leave the actor usable; normal runs warn, while controlled sessions fail explicitly.

Physical gameplay input is ignored during replay; record uses normal routed live input. Native playtest sessions exclude inspector edits/reload and per-frame asset/audio/model-pose/material/render/presentation statistics callbacks, which would otherwise make game mutations depend on render cadence or device timing. The fixed game hook and its deterministic feedback/admission callbacks remain. HUD access must be read-only. A normal run without a session retains its callbacks. Physical device/audio playback and frame presentation timing are outside the recorded observation contract.

Live version1 JSONL uses separate live_header/live_tick/live_end records. It bounds files to64MiB, lines to256KiB and recordings to1..108000 ticks; existing action/look/player validation applies. Scene hashing is streamed with a64MiB serialization budget and65536-entity limit. The footer checks header/tick bytes and the JSON report fingerprints the entire trace including the footer. Files use create_new and are never overwritten; partial/early-close/startup/error recordings remain diagnostic and reject replay. JSON reports identify success, completed ticks, build/assets/settings/trace fingerprints, or the first exact player/scene/game divergence and a bounded failure detail. There is no checksum authentication or cross-build/platform determinism claim. Diagnostic trace serialization/writes/final sync and full scene observation perform CPU/blocking I/O work; this mode does not certify real-time frame deadlines or a universal heap bound.

tools/live_session_smoke.py OUT runs the native startup and shared gameplay-step functions in ten separate native-test processes across debug/release, including an ordinary run per profile using the same ready captured assets/input sequence. Actual physics, seeded game state, post-update scene changes, dynamic model requests, respawn and captured worker/GPU resources are used; ordinary gameplay and two replay cadences per profile must match recorded state and offscreen pixels, and injected game-state divergence must stop at tick37. This is offscreen integration evidence. Exact-tick scene screenshots are described below; native window/input acceptance, stable P4 component assertions, error-log assertions and the15–20minute survival-loop/packaged acceptance remain required for full G12/P8.

### Exact-tick screenshots and image assertions

Native sessions can now capture selected simulation ticks through the current game camera. Build requests with engine::playtest::screenshots::ScreenshotRequest::new(tick, new_png_path, width, height), optionally .compare_to(reference_png, ImageTolerance { max_channel_error, max_differing_pixels }), then pass them to LiveSessionConfig::with_screenshots. Tolerance defaults to exact RGBA equality. The default session without requests retains its existing behavior.

The sandbox accepts a final --screenshots PLAN_JSON argument. For example, after creating artifacts/my-session, save a plan with a fresh output path:

```json
[
  { "tick": 120, "width": 640, "height": 360, "output": "artifacts/my-session/tick-120.png" }
]
```

```text
target/release/engine-sandbox.exe --record artifacts/my-session/live.jsonl artifacts/my-session/record.json 600 --screenshots artifacts/my-session/record-shots.json
target/release/engine-sandbox.exe --replay artifacts/my-session/live.jsonl artifacts/my-session/replay.json --screenshots artifacts/my-session/replay-shots.json
```

The replay plan must use new output paths and may compare against the recorded PNG:

```json
[
  { "tick": 120, "width": 640, "height": 360,
    "output": "artifacts/my-session/replay-120.png",
    "reference": { "path": "artifacts/my-session/tick-120.png",
      "tolerance": { "max_channel_error": 0, "max_differing_pixels": 0 } } }
]
```

All plan paths are relative to the process working directory. Parent directories must exist. Plans/references are validated and PNG files reserved with create_new before the native event loop; previous images are never overwritten. Reference PNG bytes are decoded/copied once, so edits after startup cannot change the expected pixels. Current limits are32 unique in-range ticks,1..2048 pixels per dimension,64KiB plan JSON,32MiB PNG input/output and64MiB aggregate reference RGBA. Wrong dimensions, unsupported/malformed PNGs, exceeded bounds or output collisions reject. Codec limits are configured before decoder construction; the limits describe admitted data rather than a universal heap/time guarantee.

Capture happens after the requested tick's player/game/scene update and physics/respawn. It stops a catch-up batch, freezes the authoritative camera and waits for that scene's current model/material/pose resources. No next tick runs while capture is pending. The camera uses current position, look, camera mode/framing and stance eye-height target; presentation interpolation and eye-height smoothing are excluded. Native Renderer and the offscreen proof share production geometry draw/readback, with BGRA normalized to RGBA and color-space metadata reported. These are scene images; HUD/inspector and desktop/window composition are excluded. GPU readback/PNG work blocks diagnostic execution and its time is excluded from the native gameplay clock; normal presentation is unchanged.

LiveReport.screenshots lists each request's status, passed flag, dimensions/tick/output, PNG/RGBA/reference hashes, camera position/target, sRGB flag, draw/triangle counts and optional comparison metrics. A differing pixel has at least one RGBA channel above max_channel_error; passed means differing pixel count is within max_differing_pixels. Reports retain candidate PNGs and error metrics on mismatch. Later unreached requests remain explicit failures with reserved empty diagnostic files; they do not disappear. Incomplete captures fail overall even if movement ticks finished. Reference/image hashes detect byte changes, not authenticity, and comparisons do not normalize perceptual color profiles or guarantee cross-device equality.

tools/screenshot_session_smoke.py OUT runs separate record/replay/repeat/wrong-image processes in debug/release. It checks ticks12/15/60/90, including dynamic model requests and a crouched first-person view;24 successful exact-camera PNGs must match across replay cadences. Two deliberately wrong references must fail at tick12 while game-state replay still matches. Visibility and known red material pixels exercise real geometry and BGRA channel handling. Native window/input/device acceptance, stable P4 assertions, error-log assertions and the full15–20minute survival-loop/packaged acceptance remain separate requirements for G12/P8.

### Public headless game sessions

Enable `engine = { path = "../../crates/engine", features = ["playtest-headless"] }` in your game's manifest. The public `engine::playtest::headless` runner uses the same fixed-step gameplay/feedback, scene loader, resource readiness and screenshot code as controlled native sessions. It runs actual plugins, physics, scene updates, asynchronous model/material/pose resources and a real offscreen GPU. It creates no window or OS input/controller/audio-output service, and never initializes HUD/inspector/font rendering. A compatible local DX12 GPU/driver is required, even when no screenshots are requested.

```rust,ignore
use engine::playtest::{headless::{self, HeadlessScript}, live::LiveSessionConfig};
let script = HeadlessScript::load("checks/record-script.json")?;
let session = LiveSessionConfig::record("checks/run.jsonl", "checks/result.json", script.inputs.len());
// config includes your scene, game plugin, resource bindings and optional screenshots.
let report = headless::run(config.without_audio().with_playtest_session(session), script)?;
if !report.passed { /* report.error / first_divergence / screenshots explain failure */ }
```

HeadlessScript version1 contains start (initial capsule centre), initial_look (absolute yaw/pitch), optional seed/camera_mode overrides, and inputs:Vec<ReplayInput>. Use HeadlessScript::new(start, inputs), ReplayInput::capture and save_new to create validated scripts. load accepts at most64MiB and rejects unknown fields/versions, invalid coordinates/look/action snapshots and more than108000 inputs. Recording requires exactly one input per requested tick. Replay may use an empty input list; supplied inputs are validated but ignored in favor of the trace. Initial position/settings still must match the trace, and its recorded initial look is restored. Optional seed/camera_mode overrides apply before identity capture. Empty scenes and scene-only update callbacks are valid; configured game plugins must explicitly provide canonical playtest_state as with native sessions.

For the sandbox, build and generate a fresh diagnostic fixture:

```text
cargo build -p engine-sandbox --release --features playtest-headless --offline --locked
# Create artifacts/headless first. The fixture subdirectory and every output must be new.
target/release/engine-sandbox.exe --headless fixture artifacts/headless/fixture
```

Set UBE_ASSET_ROOT to the absolute path of artifacts/headless/fixture/assets for subsequent commands:

```text
target/release/engine-sandbox.exe --headless record artifacts/headless/fixture/record-script.json artifacts/headless/live.jsonl artifacts/headless/record.json artifacts/headless/fixture/scene.json --fixture-game normal
target/release/engine-sandbox.exe --headless replay artifacts/headless/fixture/replay-script.json artifacts/headless/live.jsonl artifacts/headless/replay.json artifacts/headless/fixture/scene.json --fixture-game normal
```

The optional --screenshots PLAN_JSON uses the exact-tick plans described above. The optional --fixture-game normal|diverge explicitly selects the diagnostic example plugin; diverge changes game state at37 to prove replay failure. It is not installed in ordinary applications. A disabled-feature sandbox rejects --headless before platform startup. Fixture creation reads the repository's bundled BoxTextured model and requires its source assets to be available; it is not a general asset generator. Your own app supplies its own AppConfig/GamePlugin/script through the public API.

LiveReport now identifies execution (headless/native), window_created and physical_device_opened. Headless success and prepared execution failures return a finalized LiveReport; callers must check passed. Preparation or report-write errors return RuntimeError and attempt a protected minimal JSON failure report when a session report path is known. CLI failures exit unsuccessfully. No existing report, trace or PNG is overwritten, and incomplete recordings remain diagnostic. run_with_options accepts HeadlessOptions::max_wall_time between1ms and1hour (default300s); loops also enforce existing30s resource readiness waits. Budgets are observed between operations, not hard preemption of native driver calls, file IO, plugin code or worker shutdown. Explicitly disabled physical audio may retain named audio resource bindings; audio-device playback and per-frame statistics/presentation callbacks stay outside the observation contract.

Asset roots are captured with existing bounds/ownership; normal startup and final-owner cleanup may block. Replay/PNG equality remains same-build/same-machine evidence. tools/headless_game_smoke.py OUT runs actual public sandbox processes in debug/release, checking seeded game state, dynamic assets, respawn, both cameras, exact PNGs, deliberately divergent game/image results, protected outputs, malformed assets/scripts/trace/settings and CLI errors. This is public game/asset/GPU integration evidence. Native focus/input/device acceptance, stable P4 entity/component and bounded error-log assertions, and the15–20minute survival-loop/packaged acceptance remain outstanding.

### No-error-log assertions

`LiveSessionConfig::with_log_assertions(LogCapture)` enables an additional assertion for native or headless controlled sessions. Install the public capture layer once in your application's logging registry, alongside a separately filtered formatter, before preparing a session. The engine never replaces an existing global subscriber. For example:

```rust,ignore
use engine::playtest::{logs::LogCapture, live::LiveSessionConfig};
use tracing_subscriber::prelude::*;
let capture = LogCapture::new();
tracing_subscriber::registry()
    .with(capture.layer())
    .with(tracing_subscriber::fmt::layer()
        .with_filter(tracing_subscriber::EnvFilter::new("off")))
    .try_init()?;
let session = LiveSessionConfig::record("checks/run.jsonl", "checks/result.json", 600)
    .with_log_assertions(capture);
// Supply session to your existing native AppConfig or public headless runner.
```

The formatter's quiet filter above does not hide events from the capture layer. Put presentation filters on the formatter, not around the whole registry. Before execution, the collector requires exactly one layer, rejects an overlapping session and probes the active ERROR span path; missing, inactive or globally disabled capture fails preparation rather than reporting no errors. The probe is a span rather than a fake error event. Custom formatters that explicitly print span lifecycle events may display it.

Sandbox native --record/--replay and public --headless record/replay accept `--assert-no-errors`. For example, append it to the headless fixture commands above. The sandbox installs the capture layer and applies RUST_LOG only to formatting; RUST_LOG=off still catches errors. Warnings do not fail this assertion. Existing sessions without the option keep log_assertion:null and retain their prior outcome policy. Diagnostic --fixture-game modes log-error, worker-error, log-flood, log-warning and late-error deliberately exercise the check; normal/diverge retain their earlier behavior.

LiveReport.log_assertion contains passed, collector_healthy, error_events, dropped_events and retained events with target, structured fields, truncated and formatting_complete. The collector counts every delivered ERROR event with a saturating u64, retains the first32 events, caps each fields string at2048 UTF8 bytes and target at256, and preserves valid character boundaries. Floods stop retaining/formatting excess events but still fail. User Debug/Display executes outside the collector mutex; a pending formatter is explicitly reported incomplete and its late completion cannot modify another session's data. Poisoned state or loss/duplication of the installed layer prevents success. These are diagnostic retained-data bounds, not a universal heap/CPU or real-time guarantee for arbitrary producer formatting.

Capture begins inside Session::prepare after asset-root capture/build fingerprinting, before trace/resource execution, and ends before final report serialization. An ERROR during gameplay preserves that completed observation, then stops before another fixed tick; an error during readiness can stop before the next tick. An error after the last tick but before finalization still fails. Error-log failure identifies log_assertion and leaves first_divergence empty when player/scene/game state matched. Failed recordings may lack a footer and reject replay; output protection and report-write failure behavior remain. Native startup errors still fail independently. Post-finalization/destructor logs are outside this assertion window.

The assertion covers ERROR events delivered to that unfiltered layer, including same-process workers using the installed global subscriber (or an explicitly propagated scoped dispatch). It does not collect stderr/plain prints, other processes, producer-disabled logs, alternate/thread-local subscribers or tracing events suppressed by its reentry guard. Custom upstream filtering must preserve the observation contract; the startup probe does not certify every possible target filter. No cross-build determinism, physical-device or complete G12 claim follows from a clean log report.

tools/log_session_smoke.py OUT runs actual public sandbox commands in debug/release with RUST_LOG=off. It compares normal/strict recording bytes and PNGs, catches game/worker/flood/final-tick errors while gameplay replay matches, allows warnings, verifies opt-in behavior, rejects partial recordings/duplicate flags and preserves protected reports. Native parser guards run before window startup; physical native logging/window/input acceptance remains pending fresh idle availability. Stable P4 entity/component assertions and the15–20minute survival-loop/packaged acceptance remain required.

### Native window focus

Queued physical keyboard/button/wheel/raw-motion events are ignored while the native game window is unfocused, before inspector shortcuts or gameplay controls run. This includes F5/F9, so a late background save/reload shortcut cannot act after focus loss. The runtime starts native input inactive, seeds focus from its window and uses explicit focus events afterward. Existing focus-loss clearing/controller disarming remain; fresh focused input and window lifecycle events continue normally. Cursor capture also requires focus. Fixed simulation and deliberately routed programmatic/headless replay actions continue without native focus; no automatic pause is introduced. Native verification must acquire/retain real foreground ownership. The focus gate protects input behavior; it does not repair desktop-control connectivity or establish P3 visible acceptance.

### Typed runtime-only game data

Implement `Component` for cloneable, thread-safe game data with a stable unique `TYPE_NAME`. Attach it to a live entity using `scene.insert_runtime_component(entity, value)`; accessors borrow values, and despawn removes every attached runtime component. A stale generation cannot inspect or overwrite a reused slot. Names are validated and two different Rust types cannot claim the same name in a scene.

`runtime_for_each`, `runtime_for_each2`, `runtime_for_each3` and `runtime_for_each4` visit borrowed intersections. Their `_mut` counterparts pass distinct mutable values to a callback and return an error for repeated types before calling it. Read joins allow repeated shared types. A callback cannot retain mutable references beyond its visit. Query order follows dense storage and can change after removals; it is not a stable simulation ordering contract. Sort by the application's chosen identity when deterministic order matters. `QueryStats` reports actual candidate entities, component probes and matches; candidate count is the smallest participating dense set, independent of total scene size.

These APIs explicitly select **runtime-only** storage: scene serialization omits it. Use it for temporary caches or transient gameplay state. Attaching a custom value does not implicitly configure engine rendering/physics. Existing model/material/pose/collider convenience APIs retain those semantics. Cloning a scene clones each component through its own `Clone` implementation; shared interior state can remain shared, so cloning alone is not transactional rollback. Registered persistent components, stable entity references, prefab expansion and transactional game saves are still under implementation in P4; do not use runtime-only storage as a persistence mechanism.

### Registered component codecs

`ComponentRegistry` owns stable type names, explicit `Persistent`/`RuntimeOnly` policies, validation callbacks and inspection fields independently of a particular UI. Use `register_serde` for serde-enabled component types or `register_persistent` with a game-owned `ComponentCodec`. `register_runtime` provides validation/inspection without a persistent codec. Registering a Rust type twice or giving two types the same name returns an error before changing the registry.

`capture_entity` explicitly captures only registered persistent values in stable type-name order. `prepare_records` decodes and validates the complete replacement, rejecting unknown names, repeated records, runtime-only records and malformed values. Its returned `PreparedComponents::apply` checks the live entity generation and all target type/name conflicts before removing or inserting anything. It replaces this registry's persistent component set and preserves registered/unregistered runtime-only values. Missing persistent records therefore remove old values; this API is a replacement, not a field patch. The prepared object retains its registry snapshot even if the caller later adds registrations elsewhere.

The record mechanism accepts at most1024 types/records,256 inspection fields per type, JSON depth64,65536 JSON nodes and1MiB encoded JSON per component; each entity snapshot is capped at16MiB including conservative record/name overhead. Codec/validator error reasons retain at most2048 UTF8 bytes. Rejected JSON is disposed iteratively, including values remaining after an earlier record failed; rejecting a too-deep tree must not recurse through its destructor. These checks operate on supplied in-memory values, so callers must separately bound file reads/parsing. Game codecs and validators own semantic validity, including finite numeric values and field/schema migration policy. Arbitrary user callback/Clone/Drop side effects or panics cannot be rolled back by this mechanism.

Scene format5 now integrates these records into ordinary scene IO. Create `Scene::with_component_registry(Arc::new(registry))`, then attach declared values with `insert_component`; `component`, `component_mut`, `remove_component`, `has_component` and `for_each_component`/`for_each_component2..4` provide typed access. The older runtime-prefixed access/query names remain in-memory compatibility APIs; persistence comes from the scene's declared schema. `insert_runtime_component` rejects a type declared persistent, preventing accidental policy changes. Prepared persistent replacements also require a matching target schema before mutation.

`scene.to_document()` now returns `Result<SceneDocument, SceneDataError>`. Handle its error before saving, observing, or hashing the result; serializing the Result wrapper would create the wrong JSON shape. `save_scene` validates/encodes before writing. Use `load_scene_with_registry` or `Scene::from_document_with_registry`; a default empty schema rejects unknown custom records. Versions1–4 remain readable and new exports use5. Scenes are limited to16MiB. Successful writes still use the existing scene-document writer; the atomic save-game envelope/backups/process-kill certificate remain upcoming P4 work.

`AppConfig::with_component_registry` supplies schemas for scene paths and asset roots. `with_scene` adopts that scene's schema, so the last of these two builder calls selects the initial schema. Alternatively, override `GamePlugin::register_components`; it runs once before loading/identity capture. Choose one registration path for each type; duplicate registration returns an error. Existing data is validated before a supplied scene can bind a replacement schema, and populated transient types cannot silently become persistent. Background F9 reload uses the live scene's schema and keeps the prior world if decoding or resource staging fails. Game codecs need no serde dependency when they use `ComponentCodec`/`ComponentValue` directly.

Stable cross-session entity IDs/references, prefab overrides, per-axis hierarchy work and full game/session save transactions remain in progress. Standalone asset tools without the game's schema reject unknown custom component records. Game-aware checks and packaging use the opt-in APIs below.

### Checking and packaging a game's component schema

Enable `engine/asset-tools` in a game-owned authoring/build tool. `engine::asset_tools` exposes `check_assets_with_registry(root, paths, budgets_path, schema)`, `build_pack_with_registry(root, assets, cache, policy, schema, output)` and `check_pack_with_registry(packed_root, schema)`. Supply the same `Arc<ComponentRegistry>` used by your game, populated before calling these APIs. This feature opts into offline asset tooling; normal engine builds do not enable it.

Scene validation checks bounded document loading, component decoding/validation, successful snapshot encoding and registered model/material reference kinds. A selected-scene check validates those references' identities and kinds; select their source assets too when checking their actual mesh/texture content. Packaging checks every registered asset and bundle checking decodes every entry. Game component payloads can contain their own references; validating those remains the game codec/validator's responsibility.

The packer preserves original scene bytes, including custom payloads. It does not silently strip unknown types or rewrite documents with codec output. Unknown/duplicate/invalid records and failed encoders reject the build. The stream API can leave partial output after failure: publish only a successful result, using a temporary file and your tool's atomic publication step. The standalone CLI continues to use the engine-only schema and reject game types it cannot interpret. Full prefab formats and save transactions remain separate P4 work.

### Persistent identity and saved links

Use `scene.persistent_id(entity)` to obtain a `PersistentId`, `scene.find_persistent(id)` to find its current live handle, and `scene.entity_ref(entity)` to create a saved link. `EntityRef` can be a field in your registered serde component or encoded through a custom codec. Its wire value is a decimal string; `resolved(&scene)` reads a link, while `resolve(&mut self, &scene)` also refreshes its optional runtime cache. `resolve_checked` provides an explicit bounded missing-target error. A deleted ordinary target stays missing when its slot is reused. Missing-target policy belongs to the game.

Identity is world-local and stable across normal saves/reloads. New snapshots retain the allocation counter, including empty worlds. The file's numeric `id`/`parent` are only local hierarchy labels; use the string `persistent_id` for saved links. Do not convert IDs/counters to JavaScript Number. Legacy files migrate deterministically, and invalid/partial/colliding metadata rejects. Runtime handles remain generational and are never the serialized EntityRef value. Cloned scenes own independent indexes/counters while preserving the same persistent intent.

Prefab-child hashing uses explicit immutable ASCII key paths and a separate high-bit namespace. Keep friendly display names separate from those keys. Actual prefab instantiation/overrides/reload and transactional save games remain in progress.

### Cached transform access

Use `set_parent_with_mode(child, parent, KeepTransform::Local)` to retain local placement, or `KeepTransform::World` to preserve world placement while changing parents. The existing `set_parent` keeps local placement. `despawn_with_mode(entity, KeepTransform::World)` stages all direct-child detaches before deleting their parent; a failed conversion preserves the tree. `despawn_recursive(entity)` deletes the complete branch and its typed data, returning a removal count. It remains usable when a world transform is extreme or cannot be decomposed.

`children(entity)` borrows its child list and `hierarchy_depth(entity)` reports depth from root0. A branch can have at most64 ancestors, including descendants moved with it. Cycles, stale parents and excessive depth reject before publication. Keep-world conversions must be representable as validated nonuniform TRS within numerical tolerance; a sheared local conversion returns an error. Rotated uneven hierarchies can still produce sheared world geometry when retaining local transforms; static box colliders follow their actual transformed corners. Scene5 saves XYZ arrays and legacy numeric scales still load as equal axes.

`world_matrix` reads a generation-checked cache and flushes pending work on demand. Runtime physics and extraction already call `update_world_transforms`; tools can call it explicitly after a batch. Multiple edits coalesce, unaffected branches keep their cached matrices, and `world_transform_stats` exposes actual cumulative computation counts. These counters/cache metadata are derived runtime state and are not saved. Cloning a Scene gives it an independent cache.

### Engine-owned typed component access

`ModelReference`, `MaterialReference`, `Arc<ModelPose>` and `BoxCollider` now occupy the same typed sparse storage as game components. `component` and read joins borrow their values directly. A pose component represents explicit model-local edits; bind pose has no Arc component, while the existing `model_pose` convenience getter still returns an empty pose for any live entity without edits.

Every registry includes four reserved `EngineOwned` descriptors with read-only inspection fields. Change these values through `set_model`, `try_set_material`, `try_set_model_pose` and `set_collider`; those operations coordinate dependent state and physics notification. Generic insertion and mutable joins return `ComponentError::EngineOwned`; mutable borrowed access and generic removal return None for protected types. These guards apply before callbacks or mutation. Engine-owned types cannot be re-registered or injected as custom persistent records. Game components retain ordinary typed mutation/query support.

Scene's existing builtin fields serialize these values, and custom persistent records remain separate. This compatibility adapter keeps existing files/resource references intact and avoids storing built-in data twice. Changing a model to a different asset clears its pose, a same-ID rename keeps the pose token, removing the model clears material intent, and equal collider writes do not generate physics work. Despawn removes all typed data and generation checks prevent reused slots from inheriting it.

## Prepare reusable prefab source trees (P4 foundation)

The facade exposes `PrefabDocument`, `PrefabNode`, `PrefabNodeData`, `PrefabMount`, `PrefabLibrary` and read-only `PrefabBlueprint` values. A version1 definition has its own AssetId, a node list and optional nested mounts. Each node has an immutable ASCII `key`, a friendly `name`, an optional local parent key and ordinary transform/model/material/pose/collider/registered-component data. Mounts have their own keys, referenced AssetIds, local transforms and optional parent node keys. Model/material paths use the existing reference rules; instances do not invent gameplay or collision from a mesh.

Create a `PrefabLibrary::new(component_registry)`, `insert` borrowed definitions or `insert_json` bounded bytes, then call `prepare(asset_id)`. Missing dependencies can arrive after insertion, but preparation requires the complete acyclic graph. Blueprint nodes appear in deterministic path order: `nodes/<key>`, `mounts/<key>` for a nested anchor, and `mounts/<key>/nodes/<key>` for nested children. Paths retain mount prefixes through deeper nesting. Reordering arrays, changing display names or moving a node's parent keeps its stable path; changing a key intentionally changes identity. Reusing one definition under two mount keys yields separate children. `persistent_ids(instance_id)` proposes high-bit derived IDs and checks collisions inside the proposed tree; later live publication must also check the world.

`engine::load_prefab_blueprint(root, resource_reference, component_registry)` resolves registered IDs and prepares the tree from loose, captured or packed roots, with no asset-tools feature required. The previous asset_tools alias remains available. Definition IDs must match metadata; nested references must identify prefabs and owned surface references must have the expected registered asset kind. Known IDs retain normal priority over stale hints. Unrelated legacy files do not block runtime preparation. Source checking reports `prefab` document coverage; this covers tree/component/reference semantics, not rendering or decoding every referenced mesh. Pack building and check-pack retain and validate original prefab JSON and instance-scene bytes, including game-defined components; the matching schema is required. A SceneDocument renamed `.prefab.json` is not this prefab format. Previous prefab handling was an unreleased scene-shaped packaging stub; convert such authoring files to explicit version1 nodes/keys if you created any externally.

Limits:4MiB per input/normalized definition,1024 library assets/64MiB of normalized definitions,16 nested assets along any dependency path,16384 expanded nodes including nested anchors, and the existing64-ancestor scene depth under a virtual instance anchor. Total dependency input and conservatively repeated definition bytes are separately bounded at64MiB. Stable paths use the existing1024-byte identity limit and128-byte ASCII segments. These are format/preparation bounds, not a bound on all parser/codec/transient memory or a performance certificate. Borrowed component JSON is checked before cloning; default JSON parser recursion limits remain enabled.

After preparation, `scene.instantiate_prefab(&blueprint, local_transform, parent)` stages a complete instance on an independent Scene clone and returns its ordinary anchor Entity. `scene.prefab_member(anchor, "nodes/door")` returns persistent intent for a live owned child; resolve it against the scene before editing. Use the same registered game schema for the library and scene. A failed schema/identity/parent/depth check leaves the active scene unchanged; arbitrary game Clone/codec external side effects are outside rollback. Cloning the whole scene is a correctness foundation, not a large-district performance certificate.

`to_document` and `save_scene` retain instance references and diffs rather than expanded copies. Scene5 `prefabs` records contain anchor PersistentId, asset AssetId, changed properties by stable path and removed paths. Translation, rotation and scale are independent overrides; model/material references, pose and collider retain whole-property overrides. New component changes use the separate default-empty `component_patches` map. Explicit loaded edits stay explicit even when a new base has the same value. Unedited properties and unrelated component types follow the supplied base. Pose remains a whole-property edit; new component payload edits are finer grained.

Each component patch names a registered persistent `type_name`, an RFC6901 object-key `pointer` relative to its payload, and a typed `change`: `{ "op": "set", "was_present": true, "value": 75 }` or `{ "op": "remove" }`. An empty pointer addresses the complete component. Set with an empty pointer can add a component; Remove with an empty pointer removes it. Set with a null value retains an explicit null payload/property, which is different from removing it. `was_present` records whether the target existed in the base when the edit was authored; existing-target edits become an orphan error if a later base removes their target. Explicit additions can keep their value if a later base introduces the same key/type. Missing ancestor objects still reject. Object keys escape `~` as `~0` and `/` as `~1`; empty and numeric object keys are valid. Arrays are atomic values: edit the array's own pointer rather than an index whose meaning can shift.

All edits for a node are applied before the resulting component records pass the game's codec, validator and persistence-policy guards. Pointers name the codec's canonical encoded payload. Codec normalization may adjust values, but a Set target must still be present afterward and a Remove target must stay absent; ignored unknown fields, omitted null fields and recreated defaults reject rather than silently lose the edit. Unknown, RuntimeOnly or EngineOwned record injection remains rejected. Duplicate or ancestor/descendant paths within one type reject rather than depend on patch order. Pointers are limited to4096UTF-8 bytes/64segments; at most65536component edits/diff work items per instance are accepted. Values retain1MiB/depth64/node65536 limits, with conservative16MiB aggregate admission shared by ordinary overrides and component patches, including patch metadata. Oversized generated diffs fail snapshot capture before file writing; the normal16MiB scene-file limit also applies. These bounds are not an overall process-memory/performance certificate.

Existing Scene5 `overrides[node].components` values remain whole-component-list intent. The loader and next snapshot preserve that legacy behavior, including equal-default intent; they do not guess which fields were originally edited. Combining that coarse list override with new component patches for the same node rejects. New snapshots use fine patches unless restoring an explicit old whole-list override. This keeps old saved data usable without silently changing its meaning.

Use `Scene::from_document_with_prefabs(document, schema, library)` or `load_scene_with_prefabs(path, schema, library)` when supplying a library directly. Normal AppConfig startup now resolves definitions from its asset root for both with_scene_asset and explicit developer with_scene_path files; load_scene_from_asset_root_with_registry does too. Rootless plain loaders still reject unresolved instances. An empty/missing library or dependency, orphaned override/removal, removed parent with retained child, ID collision, ambiguous parent, or invalid resulting tree returns an error. The root remains an ordinary serialized entity, and external ordinary game entities attached beneath owned children store `parent_persistent` instead of a missing file-local alias. Both parent forms together reject; prefab/persistent-parent records require complete version5 identity metadata. Added ordinary entities retain their own identity. For stable instance-owned additions, use the keyed batch API described below.

Instance-scene preparation loads unique dependencies through one bounded library: at most1024 unique definition assets and64MiB raw dependency input/normalized definitions across the selected roots, retaining the per-definition/expansion limits above. Asset kind validation includes overridden owned model/material references; ordinary runtime entities may still use legacy paths without metadata. Release checking/packing requires metadata for every packaged reference. Runtime startup/reload reuse the selected metadata view and bind derived asset IDs into original prefab baselines, so automatic identity enrichment does not become a user override. An explicit instance ID is never mistaken for the original source ID.

F9 remains a whole-scene developer reload from the selected workspace file, which can live outside the asset root. The worker resolves prefab dependencies and the game's component schema before preparing resource leases; publication waits for model GPU readiness and validated pose/material bindings. Failure keeps the working scene bindings and registry. This is not yet a watcher that merges base-asset changes into existing live instances while preserving transient game components. Missing initial definitions still produce an explicit load error; the planned defined placeholder remains incomplete.

Use `despawn_recursive` for a whole instance or owned branch. Removing the anchor while retaining children makes snapshot capture fail explicitly until the branch is removed/repaired; owned children are never silently baked into ordinary saved entities. Reparenting within an instance persists; moving an owned child outside its instance currently rejects snapshot capture. Ordinary hierarchy operations retain their existing local-transform semantics. Metadata is pruned once the complete instance is gone. Dedicated prefab asset-service payload/watch/version lifecycle, publishing watched live merges through resource readiness, defined missing-prefab placeholders remain pending. Common FBX/OBJ/Blender conversion, full PBR and character-animation acceptance remain assigned in the existing/free asset compatibility section of the P4 plan.


### Add stable instance-owned parts

`Scene::add_prefab_children(anchor, &BTreeMap<String, PrefabAddedNode>)` stages a complete batch and returns references keyed by the supplied local keys. `PrefabAddedNode` holds a friendly name, optional parent path and ordinary `PrefabNodeData`. A parent may be `nodes/door`, a nested source path, `added/support` (including a forward reference in the same batch), or None for the anchor. Use a single ASCII key of at most128 bytes, like `barricade`; names and hierarchy positions do not enter its derived identity. Source `nodes/` and `mounts/` namespaces remain disjoint from `added/`.

Resolve the new member with `prefab_member(anchor, "added/barricade")`. Normal validated model/material/pose/collider/component setters and hierarchy operations apply. Ordinary entities can attach beneath added parts using persistent parent links. A base member can parent to an added part if the final hierarchy is valid. Failed batch validation, schema, identity collision or parent/depth checks leave the working scene, live handles, identity counter and physics notifications unchanged. Surviving runtime-only game components remain live; this API does not reconstruct existing entities from a saved document.

Scene5 stores default-empty `PrefabInstanceRecord.added`, keyed by local key, with each added node's complete current data and parent. Base members still store fine component/property diffs. Added members are owned and omitted from ordinary entity records. Removed added nodes remain as bounded tombstones in `added` plus their `removed` path, so a different logical object cannot silently reuse a saved reference. Use a new key for a new object; remove the complete instance to release its reservations. Deleted added payloads still receive schema validation on load. Renaming/reordering/reparenting source nodes does not change added IDs; an orphaned live parent rejects rather than silently detaching.

Base plus added members (including tombstones) share the16384-member limit, full64-ancestor hierarchy limit, and derived-ID collision checks. Added keys/names/parents and borrowed game JSON are bounded before recursive serialization or clone; component payloads keep the1MiB/depth64/node65536 bounds. A conservative16MiB per-instance budget includes added serialization, custom values and other diffs; the whole saved scene also must fit the normal16MiB file bound. Very large assets need decomposition rather than raising global limits. Whole-scene staging is a correctness mechanism and remains unmeasured for district-scale authoring.

Source/root checks, original-byte pack construction, packed startup and offscreen game replay cover added owned models too; invalid or wrong-kind references reject. This completes keyed addition storage/publication, not asset-service live base merging, watcher/version/readiness, missing initial placeholders, atomic game saves or damage gameplay.


### Merge a prepared base into live instances

`Scene::update_prefab_instances(&blueprint)` captures the current instance edits at the call boundary and stages one update for every instance of that AssetId. `PrefabUpdateReport` counts instances and retained/spawned/removed owned members (anchors are excluded from member counts). Surviving members keep their actual Entity handles/generations and persistent IDs. Runtime-only component values, root transforms/parents and ordinary game objects attached to surviving parts remain intact. New source parts receive their derived IDs; unedited removed source parts are deleted. Base component fields keep fine/legacy explicit intent, and added parts retain their complete authored data and tombstones. Explicit edits stay explicit even if a new source default temporarily matches them.

The same registry and normal builtin setters validate replacements, including removal of old model/material/pose/collider values and persistent component types that disappeared from the source. Changing parent edges stages detachment before attachment, so a valid parent reversal can succeed without an intermediate cycle. Final placement checks the actual surrounding hierarchy and attached ordinary descendants. A no-op does not reallocate members or dirty physics/world transforms. Whole-scene cloning and per-instance preparation remain a correctness mechanism with no district-performance certificate.

Orphaned property/component/removal paths, missing added parents, collisions, schema failures and excessive final depth reject the complete asset batch. A source member with ordinary external children cannot be removed implicitly: reparent those objects deliberately first. One instance failing after another was staged still leaves every active instance unchanged. Source keys remain authoring identities; friendly renames are safe, while changing/removing a key may require an explicit authoring migration for existing edits. Ordinary counter allocation is unchanged by derived child additions.

This API is the CPU merge boundary. Apply it at a fixed update boundary, using the latest working scene. The actual packaged-game fixture exercises prepared base changes to transforms/collision/health on an already loaded mesh, preserving current70 while maximum150 becomes180 and a runtime-only tick value stays42. It records exact debug/release replay, saved intent and a rejected replacement. The incoming prepared definition is held in memory; this is not a file-watcher or new-resource readiness certificate. Automatic payload/watch/version handling and publication after model GPU/material/pose readiness remain required. An asynchronous owner must rebase on current game edits at publication rather than publish an old scene snapshot; a scene-file F9 replacement retains its separate contract. Arbitrary user Clone/codec/validator external side effects remain outside rollback guarantees.


### Stream and version prefab definitions

The normal facade exports `PrefabAsset`. On a manually constructed AssetServer, call `register_prefab_loader(game_schema)` before the first `load::<PrefabAsset>(request)`. Normal AppConfig windowed/headless startup registers the prepared application schema automatically. Definitions use the existing bounded worker pool and strong/weak asset handles. A Ready payload exposes `blueprint()`, an immutable `shared_blueprint()` Arc and `version() -> [u8;32]`. ID/path aliases share the usual handle; the blueprint can outlive a later replacement without being mutated.

The version hashes exact definition inputs, selected metadata and normalized blueprint data. It changes for nested definition edits, selected reference identity/path/metadata changes and codec-normalized data changes. It is a content token for this selected input view, not an AssetId, renderer token, monotonic counter or global cross-root release identifier. Whitespace-only definition edits may yield a new version; an identical reread retains it. Mesh/material contents have their own leases and versions: preparing a prefab validates their registered identities/kinds without decoding meshes or claiming GPU readiness.

Nested definition source files and their metadata, plus selected model/material metadata, are tracked for development-watch. Actual Windows notifications have been exercised for nested edits, surface metadata changes, invalid metadata/source retention and repair. Failed schema, kind, missing-dependency or decoded-budget admission keeps the prior Ready payload/version on replacement. Initial failures remain explicit failed handles. Captured/packed roots load through the same read view and remain immutable; source-free package serving is tested with the loose source folder unavailable and its old leaf deliberately damaged.

Prefab payloads own CPU data and declare zero GPU upload bytes. The production renderer handles them without new managed models/textures/materials or GPU upload state. The worker's conservative admission estimate uses64 times normalized serialized blueprint bytes plus fixed bookkeeping to cover owned Value/maps/strings/vectors/paths; it must fit max_decoded_bytes and existing source/library/expansion limits. This is conservative managed-asset accounting, not a process-RAM or district-performance measurement. Shared Arc data held outside the service is not magically freed by clearing the service.

Custom worker adapters can use `LoadContext::read_dependency(path, limit)` for bounded cancellation-aware reads and `track_dependency(path)` when consulting external metadata. Dependency names are normalized through the selected root, including accepted Windows separators, before notification matching. Watch tracking retains at most4096 paths/1MiB of path text; metadata dependencies must be tracked explicitly. Without development-watch the same read/validation/cancellation behavior remains, with no retained notification set.

This completes definition payload/version/watch support. Applying watched definition versions to working instances is still the next runtime integration: stage against current edits, wait for referenced model GPU/material/pose readiness, rebase on the latest game state at publication, and keep working scenes/leases on failure. No automatic live-world watcher, new-resource publication, missing-prefab placeholder or atomic save-game certificate is implied by a Ready PrefabAsset.


### Keep working resources isolated from candidate updates

`AssetServer::create_scope()` captures a metadata view without starting IO. `load_scoped::<T>(&scope, request)` shares type/ID/path aliases inside that scope, while other scopes and ordinary requests receive independent handles and backend ownership. Ready and failed scoped attempts are never reloaded in place. This lets a staged world load a new resource with the same AssetId while the working world continues drawing its previous resource. Normal unscoped load/reload behavior is retained.

The scope's `registry()` supplies its selected metadata view. Source bytes are read later by the existing bounded workers: a scope is not an atomic filesystem snapshot. Before publication, the owner must validate referenced models/materials/poses, the current prefab version and latest game edits, and reject an invalidated scope. `is_invalidated()` and `invalidation_generation()` expose source invalidation; the generation is a monotonic change token, not a count of native events. Its saturation remains invalid forever. Definition and resource source changes can arrive separately; never publish solely because all handles say Ready.

Development-watch marks affected scopes invalid instead of replacing their payloads. Metadata inventory replacement/rejection invalidates all active scopes, including ones that have not requested a resource yet. Explicit set_registry and clear invalidate them too. Existing handles keep their versions usable until normal lease/cache lifetime ends; new requests on an invalidated scope reject. Scope identity and request-identity exhaustion and cross-server use return contextual errors through the fallible scoped API. Scope identities are transient and must not be saved as game data.

After publication, retain `scope.monitor()` and release the request scope if no further requests need its registry. AssetScopeMonitor observes invalidation without retaining an old full metadata inventory. Cached entries keep only weak links to monitoring state, and immutable behavior survives dropping both the scope and monitor. Tracking permits4096 distinct retained scopes/monitors and prunes expired owners; metadata snapshots explicitly retained by request scopes are separate from decoded resource statistics. The usual pending/decoded/cache budgets still apply across all scopes. No process-RAM or target-PC performance claim follows from these logical resource limits.

Real GPU acceptance loads two GLB variants under one AssetId, stalls the candidate at a zero upload budget, and compares the working image exactly before/during/after upload. A renamed candidate graph rejects the working named pose, and a later damaged source fails; both retain byte-identical working pixels and resource ownership. Releasing candidates does not release the working version, and final clear returns managed resources to baseline. This verifies the isolation mechanism; wiring scoped model/material leases into automatic watched prefab scene publication remains required next.


### Watched world publication

With development watch enabled on a loose asset root, model and material bindings retain immutable working versions. A changed prefab or bound resource stages a new scene/resource scope. All models/materials must finish GPU admission, named poses must resolve and material UV requirements must pass before the new world becomes visible. A failed or superseded update retains the working world. Queued observed prefab refreshes count as Pending even before a bounded worker slot becomes available.

Pending publication rebuilds from the current scene at each frame boundary. Surviving entity handles, runtime-only components, current persistent game edits, root placement and ordinary attachments survive. It does not restart game ticks, discard the fixed-step remainder or invoke on_scene_replaced. Updated collision uses the ordinary incremental synchronization path. An unchanged rejected source/intent is not retried every frame. The runtime retains one bounded rejected resource attempt as an observer, so repairing a newly introduced mesh/material can trigger recovery even when no working resource or prefab bytes change. This releases on retry, successful publication or clear, and does not retain the rejected registry snapshot. A source notification or changed persistent game intent permits another attempt.

Explicit F9 replacement remains a whole-scene operation with its established game callback/time-reset contract. It cancels a pending automatic candidate and isolates the candidate registry until readiness. Packed/captured replay sessions keep watch disabled. This development mechanism is not a filesystem snapshot, save transaction, initial missing-prefab placeholder, general destruction system or district-scale performance certificate.


### Missing prefab sources at startup

Normal AppConfig startup uses the recovering root-aware scene loader. Each unavailable source produces a bounded diagnostic. An anchor without its own authored model displays a renderer-owned checker marker; an authored anchor model remains visible as the stand-in. Healthy instances still load. Scene::unavailable_prefabs()/prefab_unavailable(anchor) expose the condition; AssetView::scene_ready reports an error while any instance is unavailable. Strict tooling, packaging and F9 replacement reject missing/bad sources and retain their existing failure contract. Unknown registered-component schemas and invalid saved scene/diff values are not downgraded to missing art.

The original AssetId, edits, added records and removals remain in the snapshot, without expanded fake entities or a marker asset path. Missing members resolve to None until repair. Instance anchors remain editable; adding new members waits for the base definition. Source-dependent fine patch targets validate fully when the definition returns. The ordinary borrowed-value/type/path/count/depth/encoded budgets still apply before retained values are cloned.

An ordinary entity attached to an unavailable member temporarily appears as a world root. Its transform stays local to the saved parent, and deferred_prefab_parent(entity) exposes that pending link. Successful explicit set_parent, including None, cancels deferral. On repair, the complete candidate restores links through ordinary cycle/depth guards; orphaned links reject without losing saved intent. Deleting every unavailable anchor while dangling attachments remain requires reparenting/removing those attachments before saving. Current anchor transforms, runtime-only data and surviving ordinary handles remain intact through watched recovery. Captured/packed sessions keep watch disabled; later explicit replacement can resolve their source state.

### Save storage while the complete game-load manager is under construction

The public `save_format`, `save_store` and `save_fs` modules support bounded immutable game-save records and primary/backup recovery in an explicit directory. Construct a validated GameIdentity and SlotName, a GameSaveCodec, and an AtomicStore backed by NativeSaveFs. The commit builder receives its assigned generation and must return a complete valid immutable encoded record. Serialization failure occurs before temporary files are created. Native IO is synchronous; run storage work away from the frame loop after capturing a coherent snapshot.

Recovery copies verified candidates under a shared OS lock and then releases it. Examine candidates in descending generation order and prepare the world, game state and session before publication; do not mutate the active plugin merely because framing passed. Report the selected RecoverySource and recovery issues. Unsupported/foreign records are retained, and a write refuses to overwrite them. User-data roots, complete session snapshots, fresh game factories and running resource-ready publication are provided by the APIs below. Settings use the same store through the startup preference APIs. F5/F9 developer scene persistence remains a separate existing feature.

The interruption tool exercises real native storage with an actual version5 scene, registered game component and persistent links plus coherent test session fields. Its100 process-kill checks are not a certificate for the still-pending running-game integration, power-loss durability or district performance. See docs/phase-4-checkpoint.md and the emitted acceptance.json for the verified baseline.

### Prepare a complete saved game privately

Use save_runtime::SaveSnapshot::capture at a completed fixed boundary with the coherent SessionState and read-only game plugin. Implement GamePlugin::save_state with an explicit schema version and bounded game bytes; its default returns an error. Encode through encode_record so header playtime comes from the saved clock. To load, decode_record validates framing/time consistency, then prepare validates the scene/prefabs, invokes a GameSaveFactory for a fresh plugin, runs its scene replacement callback and prepares private motor/camera/simulation state. Inspect PreparedGameSession for diagnostics. The caller must still finish native asset/GPU preparation before publishing the candidate. Never load into the active plugin or assume an arbitrary closure's hidden state was captured.

CharacterState stores capsule position, stance, vertical velocity and grounding. SessionState additionally stores movement/camera configuration, view angles/mode, sprint energy/state, seed, RNG algorithm and completed tick. Input edges, held controls, pending jumps, mouse capture, smoothing/interpolation, asset/device/voice handles and frame timing are ephemeral. Restoring a player inside candidate collision rejects instead of silently teleporting it. Game-owned entity references should use EntityRef and validate their intended targets during factory preparation.

For per-game storage, select AppConfig::with_identity("studio","game") and handle its error. Normal startup uses APPDATA/studio/game; with_user_data_base chooses an existing explicit base for portable runs and tests. initialize_user_data exposes saves/logs directories and the settings.toml path after checked creation. All current automated checks use isolated artifact roots. The native save_session facade test demonstrates registered links, framed AtomicStore IO, scoped paths and fresh candidate preparation. Background save dispatch and resource-ready publication are described below. Settings restoration is opt-in with explicit writes; log-directory routing remains pending integration.

### Request save/load from a running game

Create a save_control::SaveHandle, keep a clone in the game/UI, and pass a clone to AppConfig::with_save_control(handle, "0.1"). Set with_identity and provide with_save_factory when a GamePlugin owns state. Use handle.save("slot") or handle.load("slot"); both return a request ID or a capacity/availability error. Poll the handle for SaveEvent results and show useful status in your game HUD. Saved receipts report the captured completed tick and generation; loaded receipts report the selected primary/backup generation and recovery issues. The default game save hook refuses unsupported persistence; it never silently drops game state.

Save snapshots occur after the completed gameplay/collision boundary and are written by a background job. The game keeps running while a load prepares fresh game, scene, motor, camera and isolated prefab/model/material resources. A failed or invalidated candidate leaves the active world and controls in place; publication waits for actual graphics/pose/material readiness. Successful load clears transient controls/voices/UI history and resumes from saved seed/tick. Keep meaningful game state in registered components and your explicit GameSaveState; opaque SceneUpdate closure state is unsupported. Slots use the validated per-game data root, while F5/F9 continue to edit developer scene files.

There are four queue slots and16total outstanding requests/events. Poll completed events to release capacity; stopped runtimes close their handles permanently. Recorded playtests explicitly reject save/load requests because ordinary trace ticks cannot jump backward. Current acceptance includes two prefab instances, cross-entity links, player/clock restoration, older-generation semantic fallback, and exact live framebuffer preservation through zero-upload waiting, scope invalidation, bad named poses, incompatible material UVs and missing models. Startup settings-file persistence is described below. The public persistence example and coordinator-driven IO/process-interruption checks are described in the following sections; they retain their distinct evidence scopes.


### Persist startup preferences

Give the application a stable identity, then opt in with `with_persistent_settings(true)` to restore settings before native/headless startup. Missing/damaged settings keep the supplied usable configuration and report recovery diagnostics; valid older backups may be selected. `restore_settings_preferences()` exposes the selected source/generation and issues to a launcher. All automated examples use an existing isolated `with_user_data_base` rather than the owner's profile.

Capture `settings_preferences()`, change the typed fields, and call `save_settings_preferences(&preferences)` outside a frame loop. It validates/prepares every field and binding, writes through AtomicStore, then adopts the complete configuration. Failed writes leave the configuration unchanged. `apply_settings_preferences` prepares a startup configuration without writing. These are AppConfig/startup APIs: an already running native window is not changed by editing a separate configuration. A live settings menu/controller remains later integration work. InputSystem::preferences captures actual rebindings without held keys/edge latches/context stacks.

Settings include window size/mode/resizability, presentation preference/clear color, CameraConfig/mode, UI scale, six audio levels and pointer/gamepad conditioning plus registered action bindings. The game owns context routing and the action catalog. Unknown/removed actions reject a candidate; new baseline actions survive; empty contributors intentionally unbind an existing action. Device policy, ducking, limits/handles, security settings and transient game state are omitted.

The managed `settings.toml` is bounded to512KiB and carries ownership/version/generation/checksum comments. `settings.bak1.toml` and `settings.bak2.toml` share the game-save atomic writer/reader-lock protocol. Other games' files, unknown ownership and future versions are never overwritten. For deliberate edits, use `SettingsPreferences::from_toml`/`to_toml` as a validated unframed editor format, then commit the typed result. Changing managed semantic values without updating the checksum is damage; harmless whitespace/comments/CRLF changes remain valid. Numeric/name/duplicate/unknown-field validation precedes application. Corrupt settings are not automatically rewritten at startup.


### Run a public persistence game

`examples/persistence` contains a standalone native application and public-facade game library. Its two prefab buildings/door overrides, linked registered Container components, carried supplies and explicit game schema exercise the same SaveHandle/factory APIs described above. E changes the doors, R collects from nearby storage, F6 saves, and F7 restores. See its README for normal and packaged asset-root commands. It uses sample box graphics and has no finished character/survival content.

With the `playtest-headless` feature, `headless_game::GameHost` embeds an unrecorded game without a window or physical audio. Supply `without_audio()` and a starting capsule centre; `poll` pumps workers/uploads and publishes completed saved worlds without advancing time, `wait_ready` performs a bounded cooperative wait, and `tick` runs one ordinary fixed game/physics boundary. `key`/`mouse_button` route mapped contributors. Read-only `scene`, `player`, `session` and `snapshot` expose coherent owner-thread observations. `capture` uses the current player camera after publication; `capture_view` supplies a validated inspection camera without changing the saved player. `shutdown` joins pending persistence work and releases managed assets. Hosts stay on their creating thread. Readiness/driver calls and teardown are cooperative, not preemptible deadlines.

GameHost explicitly refuses recorded sessions and enabled physical audio. Continue using `playtest::headless` for trace recording/replay; ordinary trace save/load requests remain rejected rather than silently jumping clock identity. Windowless host acceptance is not desktop focus/input, physical audio, power-loss or minimum-hardware certification.


### Observe coordinator storage in an acceptance host

`AppConfig::with_save_backend_factory` supplies a `save_backend::SaveBackendFactory` called inside the `ube-save-io` worker after the ordinary per-game namespace/root validation. The default NativeSaveBackendFactory keeps using the existing AtomicStore/NativeSaveFs protocol. An acceptance factory can wrap NativeSaveFs in a fault/gate observer and return `Box::new(AtomicStore::new(observed_fs, supplied_codec))`. No active scene/plugin/resource handles enter that interface. Factories without save control reject configuration.

SaveBackend exposes object-safe recovery and a single immutable assigned-generation builder. Custom implementations must honor the documented store protocol and supplied codec/namespace; native filesystem guarantees are not promises about arbitrary third-party stores. Semantic game, physics, asset/GPU readiness and owner publication still run through the coordinator. Backend creation errors and worker panics report request failures while the working game remains active. The supplied observer test is deliberately limited to publication/read/setup/panic controls; it is not the exhaustive per-operation/process-kill certificate.


`tools/coordinator_torture.py` exercises the running public persistence game's actual save worker and fresh graphics-backed coordinator loads in separate native processes. It seeds coherent generations, gates observed filesystem operations, terminates only its owned writer and checks all recovery records plus the selected game/player/clock/pixels. Default acceptance is50kill points per build profile. Its isolated artifact roots, source/binary guards, exclusive verification lock and receipts distinguish it from the earlier storage/private-session `save_torture.py` probe. Both test process termination; neither certifies power loss. The example's separate ignored coordinator tests cover every before/after SaveFs error, short/zero writes, staged read-back corruption, damaged/future records and working-game preservation.


### Assert persistent scene state during record/replay

`LiveSessionConfig::with_scene_assertions` accepts `playtest::scene_assertions::SceneAssertion` values with a unique label, tick and SceneCheck. Tick0 checks startup after resources are ready; other checks run after completed gameplay/collision boundaries. Entity checks use PersistentId, never transient slot indices. Component checks name a registered persistent type and explicitly specify presence plus the exact expected ComponentValue (JSON null and component absence are distinct). Reference checks select a canonical persistent-ID string through a bounded JSON pointer and check both intended target and whether it resolves. Runtime-only/engine-owned components require their own inspection path and are rejected by these persistent-record checks.

The native and headless live-session paths share this evaluator. For a validated plan, live reports include `scene_assertions` with checked/passed/detail for every configured check, including unreached checks after early failure. A failed check fails the session; an assertion does not edit the scene. Existing trace wire version/observations remain unchanged, so replay may apply new checks to the same compatible trace. Limits:256checks,128byte unique labels/type names, JSON pointers up to1024bytes/32segments, expected values up to32levels/4096nodes/16KiB each and256KiB total. Programmatically deep expected JSON is rejected/dropped iteratively. Save/load clock jumps remain outside ordinary recorded traces.

### Remove branches and inspect structural work

`Scene::despawn_recursive(entity)` removes the complete branch and its typed data,
identity/cache entries, prefab memberships and pending attachment entries. A
child stores its position in its parent's vector, so unlinking swaps the last
sibling into that position instead of scanning the surviving siblings. Borrowed
`children()` slices remain available; their order is deterministic for the same
mutations, but is not insertion order. Use an explicit game order or sorted
persistent identities when order matters.

`removal_stats()` returns cumulative `RemovalStats`. Compare before/after snapshots
to inspect visited nodes, child edges, removed nodes, sibling unlinks/moves,
component-store visits and indexed prefab/deferred operations. Unlink counters
also include reparenting. Removing an inconsistent prefab anchor does not silently
bake its surviving members: provenance stays until its final owned member is gone,
and saving rejects the inconsistent instance.

Structural traversal is local to the removed branch for a fixed component catalog;
every removed entity still visits the existing type stores. Hash-table expected
costs, ordered-map logarithmic entry costs and arbitrary game/authored-data drops
are distinct from these counters. These measurements do not certify frame time,
district memory use or the eventual minimum PC.

### Upgrade game-owned save data

Keep game payload versions distinct from the engine's save-envelope and scene
versions. A `GameSaveFactory` dispatches on `GameSaveState.version`, decodes the
matching older/current layout, explicitly converts older intent, then validates
the result against the candidate scene and saved session. Return an independent
current plugin only after these checks pass. Its `save_state` writes the current
schema. Unknown versions and failed conversions return contextual errors; ordinary
coordinator fallback/publication rules apply.

`examples/persistence/src/versioned.rs` supplies a public example: version1's
carried counter becomes version2's inventory object. The same game validates
conserved supplies, door transforms, clock and persistent building/container links
after conversion. Its integrated acceptance starts with an actual legacy writer,
loads through the production worker/resources/physics/GPU coordinator, re-saves
the new schema and restores it into another fresh engine instance. The old demo
factory remains an explicit version1 producer; use the versioned plugin/factory
together when adopting the upgrade. This does not add heuristic engine-side JSON
rewriting or permit clock jumps inside recorded playtests.

### Start a district in your own game

Create `assets/districts/city.world.json` in the loose assets directory. This version-1 catalog uses eight-metre cells, loads the player's current cell, and retains neighboring cells within one grid step after a crossing.

```json
{
  "version": 1,
  "cell_size": 8.0,
  "load_radius": 0,
  "retain_radius": 1,
  "files": []
}
```

Add a prefab with a model to the same asset root and generate missing sidecars with `ube-asset new-meta --root assets`. For an existing prefab, copy its original sidecar with it. The prefab document’s top-level `id` must equal the `id` in its `.prefab.json.meta` file. If the original sidecar was lost, `new-meta` now recovers the authored ID before packing. It reports duplicates or incomplete prefab JSON before writing the batch. Existing sidecars retain their contents. If an older tool wrote a mismatched sidecar, compare it to the original prefab and reconcile the two identities before packing. Give the player solid ground in the starting scene, and start inside the cell you want to edit. For example, this configuration starts inside cell `[0, 0]` and looks toward its center. It assumes your project has already constructed `scene` and selected an editor font.

```rust
let config = config
    .with_scene(scene)
    .with_world_catalog("districts/city.world.json")
    .with_workspace_scene_path("workspace.scene.json")
    .with_player_start([4.0, 0.93, 6.5], 0.0, -0.15)?;
```

1. Start the game with its loose assets. Press **F3**, then **Ctrl+Shift+N**. The grid picker starts at the camera. Choose an empty cell and press **Enter**. UBE publishes the first district revision and selects its anchor.
2. Press **P**, choose the prefab, and press **Enter**. **Ctrl+Z** removes that placement and **Ctrl+Y** restores it. **F5** writes a snapshot of the resident scene to the workspace path.
3. With the prefab or its district anchor selected, press **Ctrl+Shift+S** to publish the district. The catalog now points to the new revision. Keep the catalog, generated revision directories, and their metadata together. Older saves may reference earlier revisions.
4. Close and reopen the game from the same cell. For distribution, build the asset pack from the published loose root. Reopen with the pack selected and the loose assets moved aside to check what players receive.

The [authoring checkpoint](phase-8-checkpoint.md) records which editor, cold-start and packaging paths have run.

### Inspect an authored prefab district

The persistence sample also supplies `district::create` and `DistrictManifest`.
Use its game-owned authoring helper as a reference for building larger scenes
through the public `engine` facade: Depot Row instantiates12building and12prop
prefabs, inserts linked registered components and authors independent additions,
removals and door overrides. It returns the scene, the sample's existing game
plugin and persistent references for inspection. Those references are stable
intent; runtime entity slots remain session-local.

The ordinary save factory persists the entire district scene along with its
game/player/session state. Its test changes/saves the district, changes it again,
restores it live, then launches a separate reader process. Full snapshots and
near/wide/player frames must match. The same flow runs from a pack after its own
source directory moves offline. Copy/adapt the authoring pattern into your game;
the engine does not own a city layout, supply rules or faction decisions. This
fixture proves persistence rather than streaming or minimum-PC performance.

### Use context-first updates and deferred structural commands

Implement `GamePlugin::fixed_update_gameplay` and return Some(GameFeedback) for
the modern path. Read `context.clock()`, `actions()`, `scene()` and `assets()`;
use the context's validated setters/component editing and `set_hud` output.
Queue `spawn`, `despawn` or `instantiate` instead of changing structure during
the callback. Results arrive as `GameEvent::CommandCompleted` in `on_game_event`
on the next tick. Commands created by that handler commit after the current
update. Store stable entity references for game state, and use tickets only to
correlate active-session outcomes. Successful scene/session replacement discards
transient tickets, pending outcomes and context HUD state.

The existing legacy hooks run unchanged when the new hook returns its default
None. Modern updates run before player movement and legacy updates after it;
see `docs/migration/phase-5.md` for the ordering/queue/failure contract.
`examples/persistence/src/commands.rs` is a public-facade sample that places/removes
prefab buildings and observes their outcomes. Launch it with `--commands`.

### Query the collision world

Name custom collision slots with `AppConfig::with_collision_layer(0, "loot")`.
Inside a modern callback, use `context.collision_layer("loot")`,
`context.physics().raycast(...)`, `raycast_all`, `shape_cast` or `overlap` to find
stable entity references. Filters select layers, excluded entities and sensors.
For an interaction at the centre of the screen, call
`context.camera_raycast(context.viewport_aspect(), max_distance, filter)`.
The fixed-step camera checks obstruction using the current surface width and height.
Windowless games use their configured window size. A recorded playtest preserves
the aspect ratio at each tick, so resizing during recording reproduces the same aim.
Use `context.set_collision_profile` and `set_collider` for collision edits;
queries retain their entry snapshot until the next physics synchronization.
`examples/persistence/src/acceptance/queries.rs` demonstrates the public path:
select a prop, change it into a queryable nonblocking sensor, select/remove the
next prop, then cold-reload the saved scene and replay the query observations.
See the P5 migration contract for exact geometry, limits and remaining dynamics/
events/actor scope. Game rules still decide what a hit means.

### Start a physics-backed prop

After adding a validated collider, call `Scene::try_set_rigid_body(entity,
Some(RigidBody::default()))`, or use `context.set_rigid_body` with an EntityRef.
The runtime runs the fixed solver and publishes scene poses plus BodyMotion;
normal interpolation and rendering follow those poses. Context/body-motion setters
can establish validated velocities. Use Static or KinematicPosition intent where
appropriate. The old no-body collider path stays static.

The public-facade dynamics acceptance example creates a body in its game callback,
queries it, captures actual falling/resting pixels, writes/reloads the scene while
falling and records/replays its motion. It is in
`examples/persistence/src/acceptance/dynamics.rs`. Read the P5 migration contract
for moving-parent, extent and state limits; the next joint/shape/event services
and the complete game-save street scenario are still under development.

### Prepare and replay the integrated street

`examples/street` combines actors, a motorized door, crate pushing, trigger
events, navigation and complete saves through the public `engine` facade.
`create_with_geometry` selects primitive colliders or a cooked triangle floor
and convex crate. Asset preparation and acceptance also cover source-free loose
cooked models and packed archives. Storage, supplies and NPC behavior remain
game-owned. See the example README and Phase 5 checkpoint for exact verified
source/profile scope; native phase exit and camera-ray interaction are still due.

Controlled replay waits for assets, audio bindings and navigation before consuming
the next input/tick. The default continuous readiness budget is 30 seconds.
For an intentionally larger preparation, use
`LiveSessionConfig::with_resource_timeout(Duration::from_secs(300))`. Preparation
rejects budgets outside 1 ms to 1 hour. A ready boundary resets the continuous
wait; expiration fails the session. `HeadlessOptions::max_wall_time` separately
limits the whole observed run and is not extended by the readiness setting.
Driver calls and worker teardown remain cooperative, not hard latency guarantees.

The street's current game payload is version 2. Its factory also accepts the
original version 1 producer, which used a 0.15 m radius for following and could
leave an old chase goal after follow was disabled. Private load preparation
preserves that old scene/payload exactly. The first published gameplay callback
sets active follow to the actual player feet with 1.1 m personal space, or clears
an inactive old chase goal while retaining legitimate fixed waypoints. New saves
then write version 2. Unknown versions and inconsistent game/scene candidates
still fail. This is game-owned migration; engine session/scene formats do not change.


## Profiling a development game

Enable `profiling` on the `engine` dependency of the profiling build. In the game's logging setup, attach the layer once at startup. A separate console filter keeps per-frame events out of the game log.

```rust
use tracing_subscriber::{EnvFilter, Layer, prelude::*};

tracing_subscriber::registry()
    .with(tracing_subscriber::fmt::layer().with_filter(EnvFilter::new("info")))
    .with(engine::profiling::tracy_layer())
    .try_init()?;
```

The profiler records CPU phase spans on the local machine. The [district profiling instructions](plans/PHASE-7-scale.md#cpu-zones-in-tracy) give a capture command and a runnable example.

To sample asset memory from a game, call `ctx.assets().stats()` in a periodic diagnostic. The snapshot visits asset entries and includes live and cached counts, logical CPU bytes and logical GPU bytes. For example, the district benchmark samples every ten seconds alongside Windows process private bytes and working set.
