# Unbiased Bob Engine: guide for game-building AIs

Updated: 2026-11-19. Audience: agents building a **separate game using UBE**.

## 1. Read this before designing the game

UBE is a modular, Windows-first, native **Rust 3D engine**. Games consume its
public `engine` crate and implement their own rules through `GamePlugin`.
The engine upgrade is active; it is not a finished general-purpose editor or a
feature-equivalent replacement for a large commercial engine.

The intended first game is a single-player, free-roam urban survival game in a
post-war/post-apocalyptic city: scavenging, zombies, human factions, and possibly
mutated insects. Dinosaurs are outside that brief. Both cameras matter, with
third-person taking priority. Co-op is a later explicit owner decision.

**Design for the intended game, but implement against verified capabilities.**
Keep dependencies on unfinished engine services behind clear game interfaces.
Report a missing engine capability instead of inventing an API or quietly
modifying the shared engine.

The QFN coding harness/workbench is a separate project. Its Rust/TypeScript UI
choices do not change UBE's native Rust game integration contract. A web scene
or image prototype can communicate art direction, but playable UBE integration
requires a game that actually runs through this engine.

### Start a street from existing assets

For a working example, open the [integrated street](../examples/street/README.md) and its [prefab definition](../assets/prefabs/integrated-street.prefab.json). The walls, sidewalk and stairs reuse a single registered box model. Each prefab member has a stable key, its own transform and a collider. The two game characters, interactive door and navigation behavior are assembled separately. You can replace the greybox pieces with your own compatible models and preserve the member keys that your game or saved overrides refer to. Keep each asset's `.meta` file alongside it when you move or rename it. Use the public engine APIs demonstrated by the example in your own game crate.

## 2. Repository and version contract

Use the integrated checkout for both games. Run commands from the repository root (the folder containing `Cargo.toml`):

```text
<UBE repository root>
GitHub branch: main
Local build worktree: phase-6b-gait
```

The earlier native district reference used revision `7e2e7cf`. Game teams using the updated character motor should include revision `83a912c` or later for the level-floor patrol fix. Games importing existing prefab files with missing sidecars should also include `6b3a40c`, which preserves the identity embedded in the prefab. The original `UBE` folder is an older worktree. A GitHub checkout can also differ from this local revision. Read the newest entry in the checkpoint when selecting a build for your game. The public repository is [eOnoes/UBE](https://github.com/eOnoes/UBE).

For a new game, follow the complete **Supply Room** example in [Creating a game](creating-a-game.md). It includes the game's manifest dependency, asset setup, scene, input, HUD, entry point and Windows packaging command.

Before implementation, record the actual checkout's branch and commit, then read:

1. `docs/phase-5-checkpoint.md` — current verified state, evidence and next work.
2. `docs/migration/phase-5.md` — current gameplay, query and body contracts.
3. `crates/engine/src/lib.rs` — actual public exports.
4. `docs/creating-a-game.md` — project setup and broader API walkthrough.
5. The relevant example implementation listed below.

Paths in this guide are relative to the engine repository unless an absolute
path is shown. Older documentation sections may describe earlier milestones;
check the current checkpoint and source before relying on them. A roadmap item
is not evidence that a callable, verified implementation exists.

## 3. Keep the game in its own repository

Use a layout such as:

```text
Nims Chat/
  UBE-gait/             integrated engine checkout
  my-survival-game/     independent game repository
    Cargo.toml
    assets/
      models/
      materials/
      textures/
      audio/
      prefabs/
      scenes/
    src/
      main.rs
      game.rs
      world.rs
      components.rs
      persistence.rs
```

For sibling folders, the game's dependency is:

```toml
[dependencies]
engine = { path = "../UBE-gait/crates/engine" }
```

Use a reviewed, available commit when consuming the engine through Git instead.
Do not pin a local-only commit in a remote dependency until it is published.
Record the engine revision alongside game acceptance results.

Use the public facade. Do not make the game depend directly on `engine_render`,
`engine_physics`, private runtime fields, Rapier handles, or GPU resource tokens.
Keep engine examples generic; game-specific content belongs in the game repo.

## 4. What the game can rely on now

| Area | Available behavior | Boundary to respect |
| --- | --- | --- |
| Runtime | Native Windows window/render loop, fixed-step simulation and interpolated presentation | Other platforms are not certified targets |
| Rendering | Textured models, HDR, manual exposure, GGX metallic and roughness factors and textures, tangent-space normal maps, ambient occlusion, directional and local lighting, hemisphere ambient and height fog | Sun shadows support one or three distance ranges. One camera-mounted flashlight can cast shadows. The renderer supports optional 4× MSAA with an adapter-dependent fallback |
| Cameras | First-person, third-person and top-down modes | Third-person collision, recovery and close-range avatar fading are implemented. Test tight spaces with your own rig and camera settings |
| Player movement | Collision, jumping, stance changes, sprint energy, configurable steps/slopes/headroom | Scene-backed player and NPC motors support navigation. Games own behavior and goals |
| Scene | Hierarchies, validated transforms, stable identity, registered components | Use checked edits; invalid transforms must reject without partial publication |
| Prefabs | Stable members, instances, overrides, additions/removals and staged source updates | Keep member keys and asset identity stable |
| Assets | Root-relative resources, asynchronous loading, cooked data, packaging and staged reload mechanisms | Pending/failed resources are real states; formats/extensions must be supported |
| Persistence | Scene IO, transactional saved-session infrastructure and game-defined payloads/factories | A game must implement its own save contract; scene IO alone does not save arbitrary plugin state |
| Queries | Rays, sphere/capsule casts and overlaps, stable entity hits, masks and sensor filtering | Queries read a synchronized snapshot; edits do not change queries midway through a callback |
| Collision shapes | Boxes, spheres, capsules, cooked convex hulls and static triangle meshes. The engine restores cooked shapes from loose assets and packs. | Use a convex shape for a dynamic body. Save the mesh reference so the loader can resolve it on restart. |
| Bodies | Static/dynamic/position-kinematic intent, mass/density, damping, gravity scale, CCD, friction/restitution and saved motion | Deferred body operations and persistent fixed/hinge joints are implemented; see the checkpoint for verification scope |
| Gameplay commands | Bounded spawn/despawn, resource-aware prefab/collider requests and body operations, with correlation tickets | Completion follows actual publication; pending resource requests may take several ticks |
| Events | Command receipts plus scene collision/trigger/contact-force callbacks and saved overlap history | Give the player an entity-backed actor when gameplay needs stable entity identity for trigger callbacks |
| HUD/input | Game-defined actions and renderer-neutral HUD panels/prompts/meters/slots | Bind game actions explicitly and keep game meaning in the game |
| Audio | Clips, streams, controlled voices and saved spatial emitters on scene or prefab entities | Register the sound name, then trigger the authored emitter from game code. See the [game audio examples](creating-a-game.md). |
| Replay/testing | Controlled fixed-step/headless game paths, production GPU captures and same-build replay | This is not a cross-platform/network determinism guarantee |

The integrated street example combines an animated player, an NPC, a hinged door, a pushable crate and multi-floor navigation. Depot Row demonstrates streamed districts, persistent edits, supplies and cold-process save/restore. Use the example that exercises the feature your game needs.

**Setting scene exposure.** Pass `RenderSettings { exposure_ev: -1.0, ..Default::default() }` to `AppConfig::with_render_settings` to halve the game's scene exposure. Each additional stop doubles it. Older settings files default to zero stops. For an authored neutral color, supply a linear factor such as 0.18 or an sRGB base-color texture. Give screenshots and replays the same game settings. The HUD draws after the scene's exposure and display conversion.

**Authoring lights.** Use `Scene::try_set_light(entity, Some(SceneLight::…))` during setup and `GameplayContext::set_light` on a persistent entity reference during gameplay. Scene files, saves and packs retain these components. Directional and spot lights shine along the entity's local negative Z axis. A spot with `camera_relative: true` interprets its hierarchy as a mount in camera space. Ranges are in metres and cone angles are half angles in degrees. Colors are linear RGB. A point or spot fades smoothly to zero at its range. Environment lights set sky and ground ambient colors, fog color, density and height falloff.

Set `RenderSettings.gradient_sky = true` to draw an opaque sky behind the scene. The environment’s sky and ground colors form the upper and lower gradient. Its fog color sets the horizon, so distant fogged geometry meets the sky. Rotate the directional light and change its color or intensity to drive the sun disc from your game. A zero-intensity sun leaves the gradient visible. With the default setting, the configured clear color and background alpha apply.

One sun and one environment apply per view. When duplicates exist, the lowest persistent entity ID wins. Up to 64 active point and spot lights contribute, with camera mounts first, then nearest lights, then persistent ID for distance ties. Setting a directional light's intensity to zero turns off the default sun. The public example loads `scenes/lookdev.scene.json` from loose assets or a pack. Run `cargo run --release -p engine-lookdev`, walk through either open door and press E to toggle the flashlight.

For vertex-painted props and characters, export the first color set as glTF `COLOR_0`.
The engine multiplies it by the base texture and material color in linear space.
A white base texture and white material show the paint directly. Choose a masked
material for cutouts or a blended material for translucent paint. Colors survive
cooking, packaging and character animation.

For painted walls, cloth and concrete, export a metallic factor of 0. For bare metal, start at 1. Lower roughness gives a smaller, sharper highlight. Scenes with a sun, point light or spotlight show these differences directly. The engine also reads these factors from cooked assets and standalone material overrides. The original `models/MaterialSpheres.glb` provides ten reference swatches. See `examples/lookdev/README.md` to render the same chart from your asset pack.

Set `RenderSettings.sun_shadow` to `Some(SunShadowSettings::default())` for a 2048² map covering the first 32 metres of camera depth. The final tenth of the range fades into unshadowed lighting. Opaque and masked meshes cast, including posed characters and off-camera geometry between the receiver and the sun. Blended glass transmits direct sunlight. The filter covers nine neighboring depth samples. Adjust `distance` in metres, `depth_bias` in normalized light depth, and `normal_bias` in metres at grazing angles. Set `cascades: true` to use three 2048² maps. The dusk example uses this mode at 96 metres. The ranges end at 15%, 42%, and 100% of the configured interval. Across the last tenth of each range the renderer blends into the next map. Check `CapturedFrame.sun_shadow` or `FrameDrawStats.sun_shadow` for additional draws and storage. Shadow and color passes share the draw staging and instance budget. Allow 16 MiB for one depth map or 48 MiB for three, plus caster transforms. The `cascade_draw_calls` array lists submissions for each range, nearest first.

Set `RenderSettings.flashlight_shadow = true` to allocate a 1024² depth map for a camera-mounted `SceneLight::Spot`. The engine follows its position, direction, outer cone and range as the camera moves. If multiple mounts are on, the nearest active mount gets the map, with persistent ID breaking distance ties. The other lights keep their normal illumination. Opaque meshes, animated characters and alpha-tested fences cast into the beam. The depth map uses 4 MiB plus caster transforms. Both `CapturedFrame.flashlight_shadow` and `FrameDrawStats.flashlight_shadow` report its extra draws and memory. The dusk example enables both flashlight and sun shadows.

For a stylized game, set `RenderSettings.diffuse_bands` to a value from 2 to 8. Each sun, point light and spotlight applies those levels to its diffuse response. The default value of 0 gives smooth shading. Highlights, emissive signs and ambient light stay continuous. The four-band reference uses the material chart's `--ramp` option.

For a glowing sign, export the glTF material with `KHR_materials_emissive_strength`. UBE multiplies the linear emissive color by the authored strength, including values above one. A strength of zero turns the emission off. A model that omits the setting uses a strength of one. Rebuild existing packs from source to pick up the authored brightness. [Khronos emissive strength specification](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Khronos/KHR_materials_emissive_strength)

Use sRGB for base color and emissive images. Export metallic-roughness, normal and occlusion maps as linear data. UBE reads roughness from green, metalness from blue and ambient occlusion from red. One packed image can serve both the metallic-roughness and occlusion slots. Select UV set 0 or 1 per binding. Occlusion strength affects ambient lighting. RGB tangent-space normals and two-channel BC5 normals support normal scale. The cooker generates missing tangents from UVs and carries skin weights across split vertices. A player loading a loose mesh or an older pack without stored tangents derives a frame from the rendered triangle. Give normal-mapped triangles a usable UV area. For smooth shading across UV seams with standalone overrides, cook the mesh or supply tangents for the target UV set.


## 5. Integration limits and remaining verification

- The district reference uses 5,000 props, 50 workers and two streamed cells. The separate 20,000-prop test exposes longer district arrivals. Measure your own density, view distance, lighting, assets and NPC routes in a release build.
- The Ryzen 5 / 32 GB RAM / 8 GB GPU class remains the minimum-hardware acceptance target. The development PC and accelerated Windows guest have separate measurements.
- Use the animated street example for actor movement, navigation, door rerouting and character animation. Game-specific animation clips, grips, foot placement and camera framing need checks with the game's art.
- The native editor supports selection, undo/redo, prefab placement, component editing and district publication. Follow the save-slot contract for persistent gameplay changes. Depot Row supplies an example of portable packaging, settings and clean Windows save/restore.
- Author breakable props as bounded state changes. Co-op, arbitrary fracture and very large world streaming remain separate scope decisions.

**Preparing characters.** Export a glTF 2.0 or GLB
triangle mesh with up to four joint weights per vertex and 128 joints per skin.
Keep named clips for idle, walking, running and game-specific actions. The
integrated engine can load the source or a cooked character and evaluate poses on
the CPU. Its tests cover multiple skins sharing a mesh, missing indices or normals,
and joint hierarchies with intermediate nodes. Use hierarchy cook mode for
characters. The cooker writes unpainted rigs as UBEM v4, or v5 when a clip carries authored events. Rigs with painted geometry use v7, which preserves both vertex colors and clip events. The same asset path works
from a shipped pack after removing the loose source. The optional integer
`settings.cook.animation_sample_rate` controls cubic curve sampling in Hz
(default 30, range 1 to 240). STEP and LINEAR tracks keep authored timestamps.
To attach a sound cue or gameplay event to a clip, set `extras.ube_markers` on the
glTF **animation**. The same metadata works in GLB. For example, this clip signals
the latch at 37.5% of its duration and signals completion of the hand movement at the end.

```json
{"extras":{"ube_markers":[{"phase":0.375,"name":"latch"},{"phase":1.0,"name":"hand.free"}]}}
```

The game receives `GameEvent::AnimationMarker` on the fixed simulation clock.
Author up to 64 markers in phase order, with phases greater than zero and at most
one. Names may use up to 128 UTF-8 bytes. Different names can share a phase.
The marker list may occupy up to 64 KiB of source JSON. A nonempty
`Playback::markers` replaces the clip's cues for that actor. A synchronized speed
blend uses the dominant clip's cues, choosing the faster clip for an even blend.
A crossfade emits the destination's cues. Its fading source stays visual.
The joint layer uses its own track. Games choose what each event does.

For physical impacts, the street example listens for `PhysicsEventKind::CollisionStarted`
involving the crate and plays `street.crate-impact` at the crate's world position.
It reuses the footstep sample at a lower pitch. Continuous contact with the floor
does not restart the sound.

For gameplay, attach a model and scene animator and drive locomotion from the actor motor. See **Working with animated characters in the street** below for the integrated example, action playback and held props.

Load loose or packed character assets through the public engine crate.

```rust
let character = engine::rig::load_animated_gltf(&asset_root, "characters/survivor.glb")?;
for clip in character.clips() {
    println!("{:?} runs for {} seconds", clip.name, clip.duration_seconds);
}
```

Use `character.sample_pose(Some(clip_index), seconds)` to evaluate a clip and
`character.skin(mesh_node)` to identify skinned instances. Choose locomotion
from the actual motor speed in game code. Keep the source files and their
licenses with your game so assets can be recooked as the format evolves.

Networking/co-op, seamless huge-world streaming, automatic terrain/building
fracture and a polished general-purpose visual editor are not current promises.

## 6. Engine responsibilities versus game responsibilities

| Engine owns | Game owns |
| --- | --- |
| Window, rendering and resource publication | Art direction, world layout and content |
| Fixed-step scheduling, input/action plumbing and cameras | Player rules, weapons, damage and interaction decisions |
| Collision, physics, actor motors and navigation | Zombie behavior, faction decisions and encounter design |
| Stable entities, component codecs and prefab mechanisms | Health, inventory, loot, crafting, hunger/thirst and progression |
| Transactional save/storage boundaries and migration mechanisms | Game save schema, validation, migration policy and game-state reconstruction |
| HUD presentation primitives and managed audio | HUD meaning, prompts, sound selection and gameplay effects |

For a removable obstacle, give the game an `EntityRef` to the authored object.
Queue `ctx.despawn(target)` when the game decides it has broken. Match the
command ticket in `on_game_event` and update the game’s state on successful
completion. Depot Row verifies that an authored wall collider stays gone when
the player leaves, saves in a different district and restarts from loose files
or a pack. A separate barricade check compares visible pixels and passage.
A stable reference can temporarily be unresolved while its district is unloaded. Check a removed object after returning to
its resident district. The game owns health, break effects and debris.
[Depot Row save and restore check](../examples/persistence/src/acceptance/district/crossing/walking/disk/placement/authored_wall.rs)

## 7. Gameplay integration pattern

For new code, prefer the context-first callback:

```rust
use engine::{GameFeedback, GamePlugin, GameplayContext};

struct SurvivalGame;

impl GamePlugin for SurvivalGame {
    fn fixed_update_gameplay(
        &mut self,
        ctx: &mut GameplayContext<'_>,
    ) -> Option<GameFeedback> {
        if ctx.actions().in_context("gameplay").just_pressed("game.interact") {
            // Read the player/query snapshot, apply game rules, then use
            // checked component edits or enqueue a structural command.
        }
        Some(GameFeedback::default())
    }
}
```

This is the callback pattern, not a complete runnable game: the application still
supplies its initial scene, assets, action bindings and `AppConfig`.

- Bind `game.interact` through `InputMap` before startup. Prefer action names over
  raw native key/window handling. Use edge-triggered actions for one-shot use.
- Return `Some(feedback)` from the modern hook to handle the tick. The default
  `None` selects the legacy callback chain. Do not run gameplay twice through
  both paths.
- Use the fixed step and deterministic clock. Keep gameplay time independent
  of render FPS and wall-clock time. Current fixed scheduling is about 60 Hz.
- Structural commands publish after callbacks. Resource-aware requests can wait
  across ticks while dependencies load. Observe completion through `on_game_event`
  on the tick following actual publication; a ticket is not a spawned entity.
- `ctx.physics()` sees the synchronized callback-entry world. Re-query on the
  following tick when you need to observe a just-published change.
- Use validated setters and `edit_component`/registered validators. Do not bypass
  protected engine-owned components through generic mutable access.
- Keep callbacks bounded. Avoid blocking file/network operations or unbounded
  pathfinding, spawning and asset work in a simulation callback.

### Preload a model for an upcoming encounter

Inside `fixed_update_gameplay`, request a model as the player approaches the
encounter and keep the returned handle in your game state.

```rust
let model = ctx.request_asset::<engine::StaticModel>("models/BoxTextured.glb")?;
```

The snippet belongs in a helper returning `Result<_, engine::CommandError>`.
On subsequent ticks, inspect `ctx.assets().state(&model)`. While it is
`Some(engine::AssetState::Pending)`, continue the simulation. When ready,
`ctx.assets().with_ready(&model, |m| m.meshes.len())` reads the committed
geometry. A registered path and its stable asset ID share the same load. For a
failed loose asset, fix the file and call `ctx.retry_failed_asset` for a new
handle. The old handle still reports the original failure. Dropping the final
handle releases the game's claim on the asset.

Loose and packaged games use the same calls. Store the stable asset ID and
path hint in save data. Reacquire the handle when restoring the game. Keep
replay-critical decisions independent of the tick at which a worker completes.

## 8. Identity, components and saves

Use `EntityRef`/persistent identity for saved game relationships. A runtime
`Entity` is a generational handle; it can become stale after removal/reload.
Resolve stable references against the current scene and handle missing targets.

Register persistent game components with stable, namespaced, versioned type names
and validators. Health, inventory/container state and faction membership belong
in game-defined data. Keep engine-owned geometry/body/profile intent behind its
validated APIs. Runtime-only state is not automatically persistent.

Implement `GamePlugin::save_state` and the appropriate `GameSaveFactory` path.
The default plugin refuses transactional saving rather than discarding unknown
game state. Follow `examples/persistence` and its versioned example for a real
game payload, fresh reconstruction and migration.

Test more than the player's position: collected items, opened doors, destroyed
props, references, camera/motor state and game-owned progress must all restore.
Do not serialize native physics/GPU handles, pending command tickets or workers.
Body pose/velocity/sleep are available, but arbitrary contact-rich continuation
must be verified for your specific joint, actor and contact setup. Use a cold-process restore to check the complete game state.

### Authoring district cells on the phase-6b-gait branch

Keep the player and global services in the resident scene. Give each grid cell its own top-level entity with an ordinary persistent ID. Parent buildings, loot and placed structures to that anchor or one of its descendants. Give the whole world one persistent-ID namespace. Use an `EntityRef` for a link to another cell and handle a temporarily unresolved target. A cross-cell hierarchy link can prevent unloading.

For a world on disk, call `WorldCell::encode_file` at authoring time for each district. Write the returned bytes to the exact relative `.scene.json` path and serialize the returned `WorldCellFile` entries as the game's catalog. Ship that catalog with the game. For packaged builds, register each district as a normal scene asset before building the pack. Keep the exact emitted bytes, including whitespace. The catalog checksum identifies that version of the file. Regenerate the entry when changing the source.

At startup, deserialize the catalog, pass its entries to `scene.configure_world_cell_files(files, size, load_radius, retain_radius)`, then pass the base scene to `AppConfig::with_scene`. The catalog reserves the persistent IDs immediately. The actual district files are read and decoded on the asset workers as the player approaches. A 64-metre grid with radii 1 and 2 loads the player's cell and its eight neighbors and retains existing cells through the second ring. Games that already hold complete scene documents can use `configure_world_cells` instead.

Use the ordinary game save handle to resume a streamed world. Resident entities are saved once. An unchanged district can return to a file reference after eviction. Changed districts keep their complete edited state, including removals, even when unloaded. A game save factory may receive references to dormant entities that resolve when their cell returns. Plain scene exports describe the resident scene. Distribute matching authored assets with saves containing file references.

For a player-built structure, use its intended world transform to find the resident district parent and its local transform. A helper for a fixed gameplay callback can return a pending command ticket:

```rust
use engine::{CommandTicket, GameplayContext, PrefabBlueprint, Transform};
use std::sync::Arc;

fn request_build(
    ctx: &mut GameplayContext<'_>,
    blueprint: Arc<PrefabBlueprint>,
    world: Transform,
) -> Result<Option<CommandTicket>, String> {
    let Some((anchor, local)) = ctx.scene().world_cell_placement(world)
        .map_err(|e| e.to_string())? else { return Ok(None) };
    ctx.instantiate(blueprint, local, Some(anchor))
        .map(Some)
        .map_err(|e| e.to_string())
}
```

Match the ticket in `on_game_event` and persist the `EntityRef` from `CommandOutcome::Spawned`. A dormant or uncharted location returns `None`; keep the build preview pending or decline placement there. Translation, rotation and scale are converted relative to the live anchor. A transform requiring shear returns an error. After the player leaves, a saved `EntityRef` can temporarily resolve to no entity until its district returns. Remove a placed structure with `ctx.despawn(reference)` and clear the game's saved reference after the matching completion event.

The tests in `examples/persistence/src/acceptance/district/crossing/walking/` demonstrate loose and packaged file loading, a walking controller colliding with an arriving district, clean eviction, rejection of changed file contents and restoration of an edited door and supplies. The file-backed cases also place a collidable prefab during play, save while its district is dormant, restore it in a separate process, dismantle it and walk through the reopened lane after another district crossing.

When a streamed building adds a physical obstacle, an agent may temporarily have no path while its navigation profile rebuilds. Use the gameplay context's navigation status to show that state. A profile keeps its current graph and one previous layout. Revisiting the same collision geometry and settings in the same live world can restore navigation immediately. Agents still acquire fresh routes from their current positions. Exact box, sphere and capsule dimensions survive district reload for this comparison. A changed mesh or an older layout can require another build. Plan first-time crossings around this rebuild cost. On level, open ground, a raw path can now contain several adjacent waypoints along one straight line. Advance by position and use the navigation smoothing API when fewer waypoints are useful. In the 5,000-prop development-PC street check, a first-time wall took 1.16–1.19 seconds to publish navigation. Measure your own districts and give waiting NPCs an idle behavior.

To measure a populated crossing on your development PC, run this from the engine root in a release build. Give each run a new output directory whose parent already exists.

```powershell
cargo run --release --locked -p engine-street --features playtest-headless --bin engine-neighborhood-check -- assets street-crossing-1080p 50 5000 360 1920 1080 --streamed
```

The player walks east, returns west and re-enters the eastern district. The buildings and props come from two loose scene files. The walking surface, navigation region and animated workers stay resident. An elevated camera follows the player's east-west movement and keeps the crowd in view. Each district brings four curb lamps into the scene. The sun, fog, sky and shadowed flashlight persist across crossings. In `report.json`, `passed` covers gameplay and rendering assertions. `pacing_targets_met` checks p95 ≤16.7 ms, p99 ≤33.3 ms and every observed transition ≤50 ms. The crossing records show the player position, resident districts, worker motion count and time spent on each transition. Repeat with the intended hardware and content density before using the numbers as a game budget.

To compare content budgets across the engine's standard densities, build the same release executable and run the neighborhood matrix from the engine root.

```powershell
cargo build --release --locked -p engine-street --features playtest-headless --bin engine-neighborhood-check
python tools/benchmark.py --neighborhood
```

This runs 100, 1,000, 5,000 and 20,000 props with 0, 10, 50 and 100 moving workers at both 720p and 1080p. Each case walks the same district crossing for 360 measured frames after navigation warmup. The player uses the same lane as the 15-minute traversal, outside the workers' destinations, so a blocked pedestrian cannot change how many districts the run measures. Look in `artifacts/bench` for the aggregate JSON. Each row links to its case directory with the street image and raw report. Check `failed_cases` for functional failures and `pacing_targets_met` on each valid row for timing. Each crossing reports update and loading time separately from rendering and the GPU wait. The per-case adapter and active edge smoothing help compare results from different PCs. Keep the longer 15-minute traversal for memory and occasional hitches.

Run `python tools/benchmark.py --district-soak` on a build PC to measure the same two-district route for 15 minutes each at 720p and 1080p with 50 moving workers and 5,000 props. Use `--district-soak 30` to check the setup. The result records the selected GPU and dedicated memory, time spent loading and rendering at each district boundary, and whether memory levels off during the full run. For a game with different assets or a different target PC, measure that workload separately.

To build a portable benchmark for another PC, run `python tools/package_district.py` on the Windows build host and use the same ZIP on both machines. For a PC without Python, include the official embeddable ZIP with `--python-embed`. Both kit variants include the compiled window driver. See the [portable kit instructions](../tools/district_reference/README.md). For a native run directly from the checkout, use `python tools/benchmark.py --native-district-soak`. It repeats the route at both client sizes and checks the raw frame and district-change records. Keep the generated JSON, CSV files and logs together when sizing a game for the target machine. In the pair report, `memory_met` is null for runs shorter than 900 seconds. A full run reports true or false after checking memory growth. Use `intervals_by_residency` to see whether missed frames cluster around arrivals and evictions or while one or both districts are already resident. Each presented interval belongs to one group. The hardware section includes the firmware manufacturer and model when available. Record whether you used a physical PC or a guest, since a guest can report the host GPU name with a different memory allowance. See the [build and run instructions](plans/PHASE-7-scale.md#windowed-district-measurement).

On the Ryzen 9 7900X / RTX 4080 SUPER development PC, the moving-camera dusk scene with 5,000 props and 50 workers measured 11.39 ms p95, 14.63 ms p99 and a 15.26 ms worst crossing at 1080p. With 100 workers at the same prop count, p95 rose to 27.02 ms. At 20,000 props and 50 workers the 1080p run measured 30.72 ms p95 and 34.30 ms p99. All workers share one character asset, with edge smoothing off and four active shadow maps. A game with different characters, lighting or sightlines should measure a representative district. The separate 15-minute native Windows guest run at 1080p measured 8.65 ms p95, 10.04 ms p99 and a 22.24 ms worst crossing across 817 district changes. Process memory and asset counts stabilized at both resolutions. Qualification on the proposed Ryzen 5 / 32 GB / 8 GB minimum is still open.

### Replay a survival route through a real save

Games with the `playtest-headless` feature can run a deterministic disk checkpoint with `engine::playtest::headless::run_with_checkpoint(config, script, options, completed_tick)`. Supply the same checkpoint tick when recording and replaying. Configure a game identity, save control, a restore factory for a game plugin, an input map and disabled physical audio. The runner uses your save schema, the native disk backend and a new directory beside each report (for example, `replay.json.checkpoint/`). Choose fresh output paths for every run. The checkpoint must follow at least one fixed tick and precede the last tick.

The runner suspends logical time, stores generation 1, reloads it, rebuilds the game plugin and compares the complete serialized persistent snapshot before it consumes another input. The report records the restored tick, generation and snapshot SHA-256. The trace binds the checkpoint schedule to its identity. A plugin can use `playtest_state` for per-tick game observations and `save_state` for its restorable data.

From the workspace root, run the Depot Row example unattended:

```powershell
cargo test --offline --locked --release --all-features -p engine-persistence --lib fifteen_minute_survival_route_checkpoint -- --ignored --nocapture
```

The test prints a `DEPOT_SURVIVAL` directory containing the action trace, machine-readable reports, native saves and screenshots. It runs 15 minutes of simulated gameplay at 60 ticks per second. The shorter `short_survival_route_checkpoint` test covers the same save and replay path in 1,350 ticks. Frame-rate and minimum-hardware measurements have their own acceptance tests.

## 9. Asset authoring contract

1. Use the static glTF/GLB pipeline for runtime models. Convert source formats
   such as FBX/OBJ/Blend to supported glTF/GLB; do not assume direct import.
2. Choose `AppConfig::with_asset_root` and use paths relative to that root, such
   as `models/building.glb`. Prefer this over legacy `assets/models/...` references.
3. Keep external glTF buffers/textures inside the root. Absolute paths, traversal
   escapes and unsupported required extensions must not be used as workarounds.
4. Author valid triangle geometry, normals, UVs and material data. Verify the
   engine's actual supported channels/extensions on a representative asset.
5. Keep a consistent scale convention; use Y as up and author the game as roughly
   one world unit per metre. Check pivots, facing, collision size, stairs and
   door clearances in-engine before importing a large pack.
6. Model graphs and visual node poses do not automatically become physics
   geometry. For the currently verified game path, author explicit box/sphere/
   capsule colliders, or use the scoped cooked-mesh contract below.
7. Preserve metadata/asset IDs and prefab member keys. Do not regenerate identity
   casually when moving or updating content.
8. Preserve asset licenses and attribution. Engine code licensing does not grant
   rights to every art/audio asset found online or included in an asset pack.
9. Validate one asset first, then a small representative set, then the whole pack.
   Check bounds, orientation, materials, collision, readiness, reload and packaging.

“Broad asset compatibility” is an engineering goal with an import/conversion
workflow, not a promise that arbitrary store assets work unchanged.

## 10. Physics and world-design limits

- Treat render models and colliders as separate authored intent. A collision
  primitive does not create matching render art.
- Round collider world transforms require positive uniform scale without shear.
  Moving bodies also require a representable world transform and rigid/uniformly
  scaled parent world. Prefer simple body roots and put visual detail beneath them.
- Do not use numerical maximum coordinate/scale limits as practical world sizes.
  Measure precision and cost at the actual scale of the planned district.
- Use masks/profiles deliberately. A sensor participates in appropriate queries
  but is not a solid player obstacle. The standalone player capsule is not a
  scene entity in the current public query results.
- A real falling prop is available now; the full pushing/hinge/event/actor loop
  remains a dependency. Do not write game code against invented services.
- The eventual hardware target is 32 GB RAM, 8 GB VRAM and a Ryzen 5-class CPU.
  It is a target, not a certified minimum. Record frame time, memory, resource
  counts and workload instead of assuming that a render or small test certifies it.

## 11. Recommended first game slice

Build one small, convincing urban survival area that can later expand:

- One street/courtyard and a small enterable building.
- First-/third-person exploration with existing movement and cameras.
- Registered game-owned interactables, one loot container and a simple inventory.
- A door using the currently available mechanism, with the physical-hinge upgrade
  tracked separately.
- A bounded set of props and one authored breakable state.
- Saving, closing the process, reopening and restoring the complete game state.
- A clear HUD and a representative, licensed external asset set.

Prepare NPC/animation/navigation interfaces and content requirements in parallel,
but make their engine dependencies visible. Expand district size and enemy counts
after the necessary engine services and measured budgets are accepted.

## 12. Examples, verification and handoff checklist

For a third-person player, opt the skinned mesh into `Animator::hide_in_owner_first_person` and select its owning actor as the player. The native camera fades that character and its joint-attached props together when a wall brings the camera close. Switching to first person hides those opted-in visuals. A nearby NPC using the same rig stays visible. [Character camera checks](plans/PHASE-6B-animation.md)

To choose the first viewpoint for a game, use `AppConfig::with_player_start(position, yaw, pitch)?`. Position is the center of the standing capsule in world metres. Yaw and pitch are radians. At zero the player faces horizontally along negative Z. For example, the dusk street uses `with_player_start([-4., 0.91, 8.], 0., 0.)?` to face its open doorway. The builder reports invalid positions and directions. Games that omit it keep their existing camera start. Windowless game checks can use `GameHost::from_config(config)` to exercise the game's actual starting view. The existing `GameHost::new(config, position)` overrides the starting position for a scripted scenario.

Run `cargo run -p engine-lookdev --release` for the dusk street. Walk forward through the open doorway and press E outside and inside to compare the flashlight. Hold the right mouse button to look around. Press F2 for game settings. The anti-aliasing row offers Off, FXAA and 4× MSAA. Apply changes the running game and saves the preference for the next launch. Cancel discards the draft. On a GPU that cannot resolve four HDR samples, the menu shows the FXAA fallback. Games can offer the same menu with a game identity and `with_game_settings_menu`.

Run `cargo run -p engine-sandbox --release -- --audio-lab` for the interactive spatial-audio example. Walk to hear footsteps, follow the moving beacon in stereo, and use the on-screen controls to mute or seek the streamed music. The voice counter lets you see which sounds survive a burst of competing playback requests.

To make a collision, animation cue or interaction play a sound, register the
clip with `AppConfig::with_sound_effect` and call `ctx.play_sound(request)`
from the gameplay event. Use `ctx.play_emitter(request)` to attach the voice
to an entity. Supply a request ID and handle its result in `on_voice_started`.
A door removed in the same tick returns an attachment error. An existing clip
with output deliberately disabled returns an unavailable-device error.
[Gameplay audio migration notes](migration/phase-5.md#play-a-sound-from-a-gameplay-event)

For an isolated game test, create an absolute user-data directory first, set
`with_identity(studio, game)?`, then pass the directory to `with_user_data_base`.
The engine creates the game's saves and logs beneath it.

| Need | Start here |
| --- | --- |
| Basic public scene/render setup | `examples/gallery`, `examples/sandbox` |
| Movement/curbs/stairs | `examples/street_blockout` |
| Prefab kit/world construction | `examples/modular_kit` |
| Game components, saves and migrations | `examples/persistence/src/lib.rs`, `examples/persistence/src/versioned.rs` |
| Modern commands and command outcomes | `examples/persistence/src/commands.rs` |
| Actual public query behavior | `examples/persistence/src/acceptance/queries.rs` |
| Actual public body/primitive behavior | `examples/persistence/src/acceptance/dynamics.rs`, `primitives.rs` |
| Current upgrade requirements | `docs/plans/PHASE-5-gameplay.md`, `docs/phase-5-checkpoint.md` |

The `acceptance` files are test implementations; copy the integration pattern,
not their hard-coded fixture IDs, test assets, private helpers or evidence paths.

Before handing over a game milestone:

- [ ] Record the actual engine commit, game commit and feature flags.
- [ ] Build through the public `engine` facade in the independent game repo.
- [ ] Run format/check/lint/tests locally and report real outcomes.
- [ ] Run the actual native or supported headless production-render game path.
- [ ] Test input, interaction, collision and failed/missing resource behavior.
- [ ] Test complete save/load into a fresh process, including stable references.
- [ ] Check the intended distributable without the development source asset tree.
- [ ] Record resource/frame-time measurements for the actual scene and hardware.
- [ ] State missing engine dependencies and unsupported features explicitly.
- [ ] Keep shared engine edits coordinated with Eddie; this guide is not permission
  to change the engine checkout, run conflicting desktop tests or publish anything.

For automation, keep `playtest_state()` canonical and bounded to the current
16 KiB explicit-state limit. The trace already records each tick; do not copy a
growing whole-session history into every observation. Same-build replay is a
verification aid, not a replacement for playing and testing the game.

Follow repository GitHub Actions cost controls. Prefer local checks; do not
trigger workflows or consume Actions minutes without the required authorization.

**Expected handoff from a game-building AI:** a playable Rust game slice, its
engine/version requirements, owned assets and licenses, verified behavior,
performance observations and a precise list of remaining engine dependencies.


## 13. Current cooked-mesh integration contract

The public path is verified for packed cooked assets, static triangle
collision and dynamic convex bodies, callback queries and complete saved-session
restore in a fresh GameHost at the verified commit listed in section 2. Consult
the current checkpoint before relying on subsequent lifecycle additions. The
additional loose development-cook/watcher proof covers source replacement,
corrupt-source and missing-selected-node rejection, and byte-only repair. A
separate prefab source-update regression checks changed geometry bounds while
preserving game state and an external child.

Authoring example before the scene enters a running engine:

```rust
use engine::{ColliderShape, CookedMeshKind, MeshColliderReference,
             MeshColliderSelection, ModelNodeSelector};

let source = MeshColliderReference::new(
    "models/building.glb",
    MeshColliderSelection {
        node: ModelNodeSelector::Name("Collision".into()),
        primitive: 0,
        kind: CookedMeshKind::TriangleMesh,
    },
)?;
scene.try_set_collider_shape(entity, Some(ColliderShape::CookedMesh { source }))?;
```

This fragment assumes your asset actually has a unique mesh node named Collision,
that entity is valid, and the enclosing function returns a compatible Result.
Primitive is an ordinal within that node, not an arbitrary flattened render index.
Choose a real mesh node; root nodes may have no primitive. Preserve/migrate node
selectors when re-exporting a model changes names or source indices.

The model must contain valid cooked collision data. A raw GLB name alone does not
promise automatic collision generation. The verified pack flow uses the public
asset-tools build_pack_with_registry/check_pack_with_registry tooling; use the
existing persistence mesh acceptance as the exact runnable reference.

At runtime use GameplayContext::set_collider_shape for committed/prepared assets.
Unknown/unprepared live resources reject before replacing working geometry.
For a new/unloaded root resource, use
`GameplayContext::request_collider_shape(target, shape)` and retain its ticket.
Handle `CommandOutcome::ColliderChanged { target }` in completion results.
`GameplayContext::instantiate` now also prepares a blueprint's model/material/
pose/mesh dependencies before publishing it. Blueprints are prepared game inputs;
this does not fetch/import arbitrary external files or network URLs.

At most256 requests can be outstanding, with one waiting resource attempt prepared
at a time. Simple spawn/despawn can pass a waiting resource request, so completion
order need not match admission order. The working scene stays usable during
ordinary-game IO; controlled replay pauses logical time/input consumption until
that private load settles. Pending commands/tickets are ephemeral and are cleared
by successful session replacement or shutdown. Persist game intent explicitly.
Both-profile lifecycle acceptance now interrupts a real partially uploaded mesh
and a genuinely completed native result awaiting delivery. Successful complete
loads restore the exact saved snapshot/pixels and discard the old command;
rejected loads preserve the active snapshot and let the original command finish
once. This covers a32K-triangle fixture; repeated large-scene churn and broader
source/device failures remain separate requirements.
See `docs/migration/phase-5.md` and
`examples/persistence/src/acceptance/meshes/placement.rs` for the exact contract. Serialized references
are resolved again on load; derived native geometry is not game save data. Use
saved-session coordination, rather than the asset-free Snapshot.prepare method,
for complete mesh game loads.

Collision-only assets need no visible entity/model, but currently reuse model
asset CPU/GPU residency. Prepared source buffers share a 64 MiB per-owner cache.
Native geometry has a separate default charged retained-data budget of 256 MiB
and4096 live shapes per binding owner. Four strong cached linear-transform
variants per selected source are supplemented by weak tracking of installed
native shapes; unchanged geometry can be reused while every pose still receives
full coordinate/body-policy validation. These charges estimate retained data;
they do not certify exact allocator/RSS use, construction scratch/peak, combined
active/staged owners, frame time or the minimum PC. Staged startup/live refresh,
resource commands, saved-session loads and watched/developer reloads prepare cold
source/native geometry on one CPU worker per runtime owner, retaining the working
scene until publication. The owner uses cached-only probes; current native
variants remain readable during another variant's construction. Eight admitted
tickets and a bounded eight-slot queue limit worker ownership. Canceled tickets
cannot publish; shutdown joins before asset drainage. Immediate checked edits
still validate synchronously: prefer deferred resource commands for cold/changed
large geometry. A local release probe measured about286ms cold
for a synthetic991,232-triangle surface, versus1.55ms median for repeated
translated preparations. These are scoped observations, not full-game FPS.
A scoped running-game probe now measures the worker path at32K/295K/991K
collision triangles. The largest release case published in6.89ms, with1.61ms
median steady game steps and approximately662MiB sampled peak private memory
including fixture cooking and GPU startup. Screenshots are outside timed steps;
this is not complete-game FPS or exact native scratch/peak accounting. Debug is
much slower. See `docs/performance/mesh-worker-observations.md` for both profiles,
raw evidence and the remaining large-scene/churn requirements. Ready CPU revision leases avoid model
buffer clones, count retained old revisions and reject exhausted admission; their
limits do not certify total process RAM. Process-local revision IDs invalidate
outdated preparation even when model graph layout is unchanged. Both-profile
CPU refresh tests retain the same asset handle and graph token while an old
completed native result is held: valid replacement publishes new query geometry;
missing convex data preserves the working scene and old query geometry. These
custom-loader/zero-upload tests add no GPU or watcher coverage. The current
cooker also limits each primitive to3M tangent
corners (1M triangles); split larger authored resources into bounded primitives.
Both packed and loose-cooked collision cases now verify a fresh host and an
actual separate OS process, including complete saved bytes and one-step continued
state/pixels. Separate60-tick replays verify actual query/game observations and
exact screenshots. The loose fixture keeps its cooking pack and original collision
GLB outside the configured root; it deliberately mixes cooked collision with an
ordinary visible GLB and prefab files. This is not a live-mutating-source replay
or a complete native-desktop acceptance claim. See
`examples/persistence/src/acceptance/meshes/loose.rs` for the public-facade example.
Keep broader fault/lifetime, other source-revision races and native presentation
work visible.

Repeated larger-mesh acceptance now runs four cycles in one GameHost per build,
alternating294,912/524,288 triangle colliders. Each cycle installs real query
geometry, returns to the original primitive, rejects missing convex data and
cancels a real partial GPU upload through complete save restoration. Saved bytes
and visible pixels match baseline; old native shape charges return to zero and
managed asset counters return to baseline after every cycle. Both debug and
release pass. These are four scoped cycles, not unbounded churn, exact process
memory/scratch accounting or native-desktop certification. The runtime API and
production behavior are unchanged.

The public `engine_persistence::mesh_commands::MeshCommandExample` demonstrates
game-owned loading/error/recovery messages for deferred collider changes. Run
`engine-persistence --mesh-commands --root COOKED_PACK`; T applies cooked
collision, B tries an unavailable primitive, and R restores the original box.
Use `--mesh-source PATH --mesh-node SOURCE_INDEX` for another collision-only
resource. Ordinary raw glTF without cooked collision is an expected rejection.
The example keeps the active collider while a request prepares or fails, blocks
overlapping requests and ignores held-key repeats. Both-profile public GameHost
acceptance checks its actual requests/events, HUD model, query geometry and
successful retry. Native HUD pixel acceptance remains pending; headless scene
captures do not include that HUD. See `examples/persistence/README.md`.

## 14. Body commands for game code

These APIs require the body-command milestone in the current checkpoint, newer
than the earlier worker baseline above. Call
`GameplayContext::request_body_command(target, BodyCommand::...)`. Handle its
`Result` and retain the returned ticket. The bounded session queue reports
`GameEvent::CommandCompleted` with `CommandOutcome::BodyChanged { target }` on the
next fixed tick. Existing exhaustive outcome matches need this new variant.
Numeric invalid input rejects before admission; stale targets, unsupported modes
and unsafe mass/inertia-derived motion return a correlated commit error. A
successful command does not predict the outcome of future contacts.

| Operation | Contract |
| --- | --- |
| `Impulse { vector, point }` | World-space impulse, optionally applied at a world-space point; off-center application also produces angular motion |
| `Force { vector, point }` | Accumulates world-space force for the first solver step after commit, then clears; repeat from game state for sustained thrust |
| `TorqueImpulse(vector)` / `Torque(vector)` | World-space angular impulse / one-step torque |
| `Velocity { linear, angular }` | Sets authoritative velocities and wakes the body |
| `Teleport { position, rotation, reset_velocity }` | World position and unit quaternion in x/y/z/w order; retains world scale, checks the parent/local TRS and resets interpolation for affected descendants |
| `Sleep` / `Wake` | Sleep clears velocities and accumulated native forces/torques; wake makes the body active |

Force, impulse, torque, velocity and sleep/wake require Dynamic bodies. Teleport
also supports static colliders and position-kinematic bodies. A teleport rejects
unrepresentable world/local shear rather than changing the collider's shape.
`reset_velocity: true` also clears accumulated forces/torques. Otherwise momentum
is retained. Callback queries keep their entry snapshot; commands commit after
the callback. Use this API for scene bodies. Use the selected-player actor and respawn APIs for player movement.

Force/impulse/torque components are finite and bounded to1e6, world points and
positions to `MAX_COORDINATE`, and velocities to Scene's existing bounds. Native
mass/inertia preflight also bounds accumulated force effects over the largest
supported100ms solver step; unusually large commands can reject even if each
input component is inside its limit. Scene motion persists; native accumulators,
command tickets and pending requests do not. Save sustained force intent in the
game payload and reconstruct it explicitly after loading.

The checkpoint records full verification status. Focused acceptance includes
real native response and query bounds, fresh-world continuation from saved
motion, same results for batched fixed steps, interpolation discontinuities and
exact rendered public command replay. Contact-event services, a complete
new game save schema and native HUD acceptance remain separate requirements.

## 15. Persistent fixed and hinge joints

`JointDefinition` is protected engine data stored on a joint entity, with two
stable `EntityRef` endpoints. Separate joint entities allow several connections
to share a body. Both endpoints need an explicit `RigidBody` and a collider;
at least one must be Dynamic. A static anchor therefore needs
`RigidBody { kind: BodyKind::Static, ..Default::default() }`.

Create intent with `JointDefinition::fixed(body_a, body_b)`, configure its
`frame_a`/`frame_b`, then use `Scene::try_set_joint` during authoring or
`GameplayContext::set_joint(&joint_entity, Some(definition))` during gameplay.
`None` removes it. The checked setter rejects invalid edits before publication.
Native activation follows at the physics boundary; `joint_status` and
`joint_stats` expose the synchronized constraint state without native handles.

`JointFrame::anchor` is in body-local metres, independent of the visual node's
scale. Its unit quaternion uses x/y/z/w order. Frame X is the hinge axis; rotating
both frames90degrees around Z aligns that axis with body Y. Frames must describe
the same intended pivot in world space. Fixed joints lock both frames together;
hinges permit only rotation around their X axes.

Set `JointKind::Hinge { limits, motor }` for a hinge. Optional limits are ordered
radians within -PI..=PI. `HingeMotor` supplies `target_angle`, `target_velocity`,
`stiffness`, `damping` and `max_torque` using a force-based motor. Targets must
remain inside configured limits; all values are bounded and finite. Connected
body contacts are disabled by default; `contacts_enabled` enables them explicitly.

Live setters require available compatible bodies. If a later body removal,
unsupported mode or imported unresolved reference makes a joint unavailable,
the native constraint is removed and its saved intent becomes `Suspended` with
a reason. A recycled runtime slot never becomes the old endpoint. Restoring
compatible bodies with the same persistent identity can reactivate that intent;
removing the joint entity removes its constraint. Body-mode changes also discard
accumulated force/torque from the previous mode.

Joint endpoints require representable positive-scale world TRS. Static cooked
geometry's baked rotation is handled internally so the public frame convention
stays consistent. Joint definitions are capped at4096, including registered
component replacements. Scene v5 registered components preserve definitions,
frames, motors and endpoint IDs; runtime constraint/contact caches are rebuilt.
Consult the checkpoint for complete save/load, cold-owner restoration and
rendered replay evidence. Exact future cold-contact warm-start continuation and
cross-process joint acceptance are not implied. The older open/close demo is
still a separate behavior; use this joint API for a physical hinge.


## 16. Collision, trigger and contact-force events

Handle GameEvent::Physics { completed_tick, event } in on_game_event. Previous-step
physics events arrive before the next update, after command receipts. Pair a/b
are stable EntityRefs ordered by persistent ID; sensor_a/sensor_b identify triggers.
An endpoint can be deleted before exit/end delivery; never substitute a recycled
slot. Continuous overlap gives one enter and one exit, including sensor-mode
changes. Two sensors share one pair event. Batches sort by endpoint IDs then
end/exit before start/enter, with force last.

PhysicsEventKind has CollisionStarted/Ended, TriggerEntered/Exited and ContactForce
{ vector, magnitude }. Force defaults off. Use set_physics_event_config with
PhysicsEventConfig { contact_force_threshold: Some(newtons) }. Checked settings
commit after the callback; thresholds are finite, 0..=1e12, strictly greater.
Force is normal contact impulse / dt; magnitude sums lengths, so it can exceed
vector length. Sleeping cached contacts produce no new force reports. Games own
damage/destruction rules. Sensors include static and kinematic pairs; solid pairs
retain the backend default body-mode policy. These are discrete solver overlaps,
not swept sensor detection. The existing legacy player has no entity collider;
player trigger integration follows the actor milestone.

Complete sessions write version 2 with settings, tracked overlaps and pending
events. Version 1 migrates empty history: previously unsaved history is unknowable.
Version 2 requires valid explicit history. Scene v5, save framing v1 and game
payload versions remain independent. New-world SessionState literals initialize
physics_events: Default::default(); live worlds use runtime snapshot capture.
Current history restores undelivered events without duplicating an existing enter.

History is bounded to 4096 pairs and 16384 queued events. Exceeding a limit returns
an explicit step error retaining prior history; it does not roll back an already
completed solver step. Low-level PhysicsWorld callers drain take_events(); the
runtime drains each callback boundary. Consult the checkpoint for current evidence.


## 17. Entity-backed NPC actors (verification in progress)

Use ActorDefinition and ActorMotorState with stable EntityRefs. Author an explicit
RigidBody of kind KinematicPosition, a solid capsule from
ActorDefinition::collider(PlayerStance::Standing), and an upright unit-scale world
pose, then attach intent through Scene::try_set_actor. Keep visual scaling on a
model child. Assign NPC collision layers explicitly when NPC-specific filters are
needed. ActorDefinition::character reuses CharacterConfig; the existing physics/runtime import
paths remain supported. Configuring a normal body alone does not attach a motor.

Each fixed callback can request_actor_drive(target, ActorDrive {
horizontal_velocity: [x, 0.0, z], jump, stance }). Velocity is world metres/second,
finite/horizontal and at most1000m/s; game/navigation code chooses speed. A drive
lasts one solver step. Supply it again for held movement; later same-tick intent
for an actor replaces earlier intent. ActorDriven receipts mean input admission,
not guaranteed unobstructed travel. They arrive next tick. Current callback
queries remain unchanged by queued input. Inspect scene pose/motor state for
actual movement, and actor_status/actor_stats for native readiness/diagnostics.

Motors prepare in persistent-ID order in the shared world, exclude their own
collider and sensors in movement queries, and obey bilateral collision layers.
ActorMotorFrame and body frames publish capsule/posture/pose/motion atomically.
A blocked stance stays unchanged. Failed global publication retains saved state
and restores native capsule ownership. Actor intent persists across an incompatible
body edit with explicit Suspended status. Removing intent releases the controller
and motor state but retains the authored body/shape. Despawn removes the entity.
The actor limit is256, including registered imports.

Prop pushing defaults off. ActorDefinition mass and push_impulse_limit configure
mass-weighted centre impulses, bounded per actor per step across struck dynamic
bodies. This bounds direct controller pushes, not impulses from unrelated solver
contacts. BodyCommand teleport of an active actor clears grounded state; with
reset_velocity it also clears motor fall/jump velocity. Unsupported tilted actor
teleports reject before scene publication. Authored position/yaw changes reach
the native actor instead of being overwritten by its prior kinematic pose.

Scene v5 saves actor intent/motor state alongside real body pose/motion, and
session v2 retains contact history. Held drives and tickets are not serialized;
restore game/navigation targets in the game payload and issue new drives after
load. Require valid actor targets in a game factory if that game needs active
actors; intentionally suspended intent can otherwise be preserved.

The selectable player actor and camera/sprint/input adapter remain pending.
The legacy player capsule is separate; its interaction with NPC actors and its
trigger notifications are not certified by NPC tests. Navigation, camera recovery,
animation and complete street/native acceptance also remain required. Consult
phase-5-checkpoint.md for exact current evidence and the accepted commit before
integrating uncommitted APIs.

NPC verification: the source-frozen27-gate matrix and raw-evidence review pass in
`artifacts/phase-5/npc-actors-final-e1257698010845b98d9cd7f8ee47deea/acceptance.json`.
Its `postcommit.json` identifies the accepted local commit. This covers12 native
actor cases, seven authoring cases, ordinary callback/batched steps, both-profile
complete airborne save/cold-owner and360-tick exact rendered replay. It does not
certify the pending selected-player adapter, native avatar visuals or navigation.


## 18. Selected player actor (verified milestone)

Author a validated ActorDefinition on an upright unit-scale position-kinematic
capsule as in section17. In the modern callback, queue
request_player_actor(Some(stable_ref)); query player_actor() to read committed
selection. The request commits after the callback and produces PlayerSelected
next tick. None returns to the legacy controller; it retains the authored actor.
Admission is generation/config checked and native ownership is checked at commit.
An invalid selection preserves the prior binding; a missing/suspended selected
target stops before physics rather than steering a reused slot. Recover explicitly.

Runtime action input owns the selected actor drive; use request_actor_drive for
NPCs. Input, camera-relative direction, sprint, jump and requested posture are
prepared before the shared solver; the camera follows the published actor after
it. GameFeedback respawn publishes a standing motor/capsule/pose with cleared
motion and preserves state on invalid positions. The P2 bounded geometry-overlap
correction preserves an in-progress jump. PlayerSnapshot remains the documented
read adapter; modern code also gets stable actor identity. Camera obstruction
recovery, avatar animation/fade and navigation remain later work.

Complete saves advance to session format3 with an explicit player_actor reference
or null. Typed v1/v2 migration rejects later-version fields on older versions.
Scene format stays5; game payload versions stay game-owned. Candidate preparation
checks that actor config, posture, pose and vertical motion match the saved motor;
its own real body is excluded from occupancy checks, other blockers remain.
Loose/packed collision preparation retains the binding. Held input/tickets are
omitted. The full29-gate feature/profile matrix and independent raw state/query/image
review pass. Consult the checkpoint for exact proof and its postcommit receipt
for the accepted local identity. Navigation/camera-recovery/native-street work
remains required.


## 19. Navigation kernel and live runtime contract

The new engine_navigation crate currently implements an offline layered standing
navigation kernel: real static collision snapshots,0.25–0.5m cells, several floors
per column, capsule clearance, character-controller walking links, bounded octile
A* and checked smoothing. Its work/capacity errors are explicit. Dynamic bodies
and sensors are excluded from the base bake. Geometry keys are process-local;
never serialize them or assume they replace scene/session lifecycle checks.

The kernel passes the full13-gate feature/profile matrix and raw review, plus a
both-profile public client that builds on a worker and returns the real graph to
the owner after dropping its source world. See the checkpoint/commit receipt for
exact scope.

The core now adds NavProvider/update_region, resumable NavSearch and a guarded
NavBuildWorker; the checkpoint owns their current verification status. Region
updates reuse unaffected surface samples but refresh connectivity globally.
The region must cover every changed source shape's old/new bounds; failure is
transactional. Paths/jobs keep their old immutable mesh alive, so discard them
when the published owner/settings/source changes. Geometry keys are not save IDs.

Call worker.poll with authoritative current owner/settings/geometry before each
gameplay use. If capture fails, use poll_unavailable to hide/release navigation
and cancel/join stale output; do not substitute an empty map. One active worker
means one admitted thread, including ready output waiting to be joined. Shutdown
joins actual work. Keep endpoint admission geometry work separately budgeted;
advance persistent searches with small quanta sharing one per-frame search budget.
These are operation limits, not wall-clock guarantees for native BVH internals.

Authored NavObstacle volumes are now exported by engine (check the checkpoint
for their verification/commit status). Use scene.try_set_nav_obstacle on a stable
doorway anchor with local center, positive half_extents, enabled and layers. The
full parent transform projects the local box to an intentional world-axis-aligned
blocking volume. Toggle enabled from game rules when a door changes passability;
do not attach to a swinging hinge unless you intentionally want moving bounds.
The volume changes navigation only; it adds neither a physical collider nor a
walkable floor. It should span the height/width you intend to block. Actual
static collision meshes remain the geometry source, with no box substitution.
Obstacle intent and prefab overrides save through the existing scene5 component
schema. Overlay capture is counted, complete-replacement, layer-filtered and value
stable; no-op captures do not invalidate a mesh. Capture errors are explicit.

NavWorldDefinition and NavAgent now provide protected saved intent (see the
checkpoint for current proof status). Author unique global profile slots0..3,
world-coordinate bake bounds and exact character settings. NavAgent stores an
optional world-space feet goal plus bounded speed/arrival/separation/repath values;
None means idle. The four-profile and256-intent limits reject explicitly. Profiles
use stable game-selected slots across prefab restores; avoid embedding a duplicate
world definition in every NPC prefab. A goal may remain saved when its actor or
profile is absent; the runtime reports suspension rather than
silently moving an unrelated replacement. Initial navigation is standing-only and
requires an exact character match and speed within the configured walk speed.

Modern gameplay can author these records with GameplayContext::set_nav_world,
set_nav_agent and set_nav_obstacle using stable entity references. These are
validated scene-intent edits consumed by the runtime described below. Meshes, search
queues, paths, tickets and owner identities are never saved. NavSettings is shared
with engine_scene and retains its engine_navigation reexport, avoiding divergent
saved-versus-baked settings validation.

The ordinary runtime now schedules sources/builds/searches and native motor
steering. See the checkpoint for current full-matrix/commit status. Context reads
navigation_profile_status, navigation_agent_status, navigation_stats,
navigation_cells, navigation_path and actor_snapshot. Snapshot changes publish
before the next motor step. Native snapshots expose center state and feet(); stale
native data rejects. Grid/path readers return data; the explicit GPU overlay API
is described in section20.

Active goals own NPC steering. Clear the goal before request_actor_drive; both
admission and commit reject conflicts. Selected-player input keeps ownership.
Initial admission requires standing posture, exact character/speed and exact
actor/profile bilateral collision layers. The mask selects source groups.
Missing/incompatible profiles suspend. None is idle; NoPath may retry later.
repath_ticks sets unreachable retry timing and grounded stall threshold; unchanged
successful routes are retained. Physics motors own actual movement and contacts.

NAV_* constants bound shared search work, endpoint admission and pair separation;
navigation_stats reports counted use. GameEvent::Navigation arrives on the next
callback. Queues are bounded with dropped-event stats. Reset cancels/joins workers;
replay waits before consuming input/time while builds are pending. Focused checks
cover50 actual native actors and350-tick ordinary CPU file replay, not minimum-PC,
a complete navigation/native-street exit or minimum-PC certification. Consult the
source-bound proof and the separate GPU/session supplements.


Public navigation acceptance now also covers production offscreen cube rendering
and complete version3 SaveHandle/game-factory restores in hot/cold GameHost owners.
Both complete bytes and restored pixels match; rejected factories preserve the
working game, goals resume, and model asset counts drain to zero. These checks
use primitive collision and same-process ownership. Consult the checkpoint for
exact scope: fresh-process/cooked collision/hinged street acceptance remains
pending. Explicit debug drawing has its own source-bound evidence in section20;
the cube is a diagnostic proxy, not an avatar.


## 20. Navigation overlay contract

Public NavigationDebugOptions defaults to disabled. Enable cells and/or paths and
call GameplayContext.navigation_debug for bounded current DebugLine data plus
NavigationDebugStats, or headless_game::GameHost.capture_navigation_view for an
actual depth-tested production capture and the same stats. Paths receive priority
before sampled cyan cell edges; gold routes and cyan cells remain hidden by solid
objects. Omitted counts are explicit, and stale source/profile/obstacle data is
hidden. This is a diagnostic view, not game-world geometry or saved state.

Native F3 inspector includes opt-in Navigation cells/NPC routes controls. Both
public offscreen profiles and real depth rejection have been exercised. In the
native integrated street, open F3 and scroll to **Navigation cells** and **NPC
routes**. Click the controls to enable their overlays. Press N with F3 closed to
give the NPC a fresh waypoint. Both the packed release and loose-asset debug
build displayed the navigation grid and the new route in native Windows checks.
Do not assume minimum-PC performance, exact nav polygon rendering, avatar support
or the remaining Phase5 street/camera work from this overlay feature.


## 21. Third-person camera collision

The current working camera casts a real sphere from the actor head toward the
requested view, excludes the selected actor and ignores sensors. Its safety volume
covers the actual near-plane corners for the FOV and viewport aspect. Default
CameraConfig.collision selects (LayerMask::WORLD|LayerMask::PROP).bits(), with a
0.15m minimum radius,0.2m margin and0.35s recovery. It clamps inward immediately and
recovers outward by elapsed time. Config fields are validated; use struct defaults
when selecting only some values. The native camera check in both profiles verified
that a nearby wall fades the selected character and held prop while a second
character stays visible. It also exercised the camera switch through first and
third person. See the [character camera measurements](plans/PHASE-6B-animation.md).

For a tight head volume, a bounded safe near-plane reduction can retract the view
to the head without changing saved FOV/mode/config. If no view can be proven safe,
controls and UI keep running; moving or switching modes can recover. The fixed
context exposes camera_obstruction() and camera_obstruction_error(); these describe
the prior complete boundary at stable aspect1. on_camera_obstruction reports actual
native viewport/fade/near-plane/fallback presentation. Treat it as presentation
state, not deterministic game rules. Fade output is0opaque..1hidden; an actual
animated avatar/fade application remains P6b. First-person/top-down have no
third-person snapshot. Never derive feet/head from a new unrelated Default config;
use the actual session/actor character settings and native actor feet snapshots.

Public GameHost.capture uses the safe authoritative view with no presentation
history mutation; capture_view remains an explicit inspection view. It rejects
pending collision synchronization rather than using stale geometry. Save/load
resets presentation history and reconstructs safety from restored geometry/config.
Both-profile GPU, save/factory and watcher checks are recorded in the checkpoint;
native windows, the complete street and minimum-PC certification remain pending.


Navigation endpoint recovery also considers physically reachable neighboring cells
when a clear actor's own cell center is blocked. This consumes the same bounded
geometry work and never teleports the actor or crosses a wall without validation.
The bake is still a sampled grid: use a suitably fine/aligned profile for narrow
doorways and inspect cells/routes; physics clearance alone does not create graph
samples. Current source-bound camera/endpoint acceptance remains in the checkpoint.

## 22. Integrated public street (working example)

`examples/street` is a separate combined service example; the old
`examples/street_blockout` remains the movement regression. Run from the repository
root with `cargo run --release -p engine-street`. It uses the public `engine`
facade for native actors, a real motorized hinge, pushable crate, trigger events,
navigation and complete saves. Storage, supplies, counters, interaction ranges,
follow/waypoint choices and conservative logical doorway passability are game-owned.
Controls and exact acceptance limits are in the example README and first checkpoint.
Its optional `engine-street-check` binary runs offscreen in distinct create/restore
processes; it never requires desktop focus or physical keyboard events.

The current short-tread navigation correction handles a rounded capsule resting
on a riser corner above the ray-sampled tread. A native grounded probe resolves
that standing point within one configured step, keeping X/Z fixed, requiring free
headroom and checking every walking connection normally. Baked cell points may
therefore denote supported standing feet above the literal tread plane. This is
navigation preparation, not an actor teleport or a replacement for real colliders.
The engine checkpoint distinguishes the passing focused regression from full
street/native acceptance and minimum-PC performance measurements.

The hardening worktree adds `GeometryMode`/`create_with_geometry` for primitive
or cooked triangle-floor/convex-crate cases, alongside original-file, source-free
cooked-loose and packed runtime checks. Follow uses1.1m personal space and stops
when disabled; fixed waypoints still require the configured0.15m arrival radius.
Navigation clearance includes the actual controller contact skin, preventing a
wall-adjacent graph goal that the native motor can leave but cannot enter.

Street game payloads now use version2. The factory also reads the originalv1
follow/default-radius and stopped-follow layouts. It preserves private candidate
bytes exactly, then normalizes navigation on the first published callback. The
engine's scene5/session3 formats are unchanged. Both-profile actual coordinator
migration and cold-current restore pass; the checkpoint records exact source,
binary and pixel comparisons. Full asset/replay/workspace gates are tracked there.

`LiveSessionConfig::with_resource_timeout` explicitly budgets continuous asset,
audio and navigation waits before advancing recorded input. Default30s; permitted
1ms..1hour. It does not extend the overall headless wall budget. Debug street
replay explicitly requests300s for its measured unoptimized navigation preparation.

The street example now uses camera targeting for interaction. In either camera
mode, aim at visible storage or the door within 2.5 m of the player's eyes.
E performs the action shown in the HUD. R also collects from targeted storage.
An empty container displays its empty status. The game owns these rules. The
runtime supplies the camera and physics query. The phase checkpoint records
offscreen and native presentation coverage.

## Working with animated characters in the street

The sample model `models/StreetWorker.glb` has Idle, Walk, Run, Attack and Death clips. It faces positive Z. The first three clips loop and the last two play once. The game moves the character through its motor. The GLB and its cooked counterpart carry the same rig.

Assign the model to a scene entity and store its `engine::rig::playback::Animator` with `Scene::try_set_animator`. The runtime loads the rig, advances its clock once per fixed tick, and draws its pose. Two entities can use the same model with independent animation. A one-shot track delivers `GameEvent::AnimationCompleted` to the game during the tick that completes it. A speed blend accepts sorted thresholds in game-defined units. A layer covers a selected joint and its descendants. Scene and game saves preserve these tracks and transitions. Games still choose clips and set speed from their own movement rules.

The street attaches each mesh at the feet of its motor. A game component saves the previous horizontal position, so the next fixed step can derive movement speed even after a load. Set `Animator::hide_in_owner_first_person` on the selected player's full-body mesh. First person then hides the body, and third person gradually fades it as a wall pushes the camera closer. Set `CameraCollisionConfig::fade_start` and `fade_end` to the boom distances in metres where the fade begins and finishes. Props using `AttachToJoint` follow the body's visibility. The animation clock continues throughout. Top-down and inspection cameras show the full mesh.

For timed actions such as footsteps, put named `AnimationMarker` values on a `Playback` track in ascending phase order. Phase 1 marks the end of a cycle. The runtime sends `GameEvent::AnimationMarker` when the clock crosses a marker, including its actor mesh, simulation tick, base or layer slot, and offset in seconds within the tick. A paused clock produces no events. During a crossfade the incoming track supplies contacts. A restored track resumes after its saved phase. Rendering additional frames does not repeat events.

The street game uses phases 0.5 and 1 for right and left contact and sends a spatial sound request at the moving, grounded actor’s feet. The native example binds `street.footstep` to `audio/footstep.wav`. Include that sound when distributing the playable street.

Press J in the street to play the player's Attack clip once. The game fades back to the motor-driven gait at completion. Press K to preview the NPC's Death clip and cancel its navigation goal. The NPC holds the last frame and ignores follow and waypoint input until K restores locomotion. Follow and waypoint commands then work again. These bindings belong to the street example. A game can choose its own controls and consequences while using the same Animator and save system.

### Using an animation to move a character

On the animation branch, a game can opt into horizontal root motion for a clip that has authored travel. Put the animated mesh on an entity with an actor motor, or parent it beneath that actor. Set the selector on one animator per actor. Use the node that carries the rig's travel in the source asset.

```rust
let mut animator = Animator::new(Playback::clip("Advance", PlaybackMode::Loop));
animator.root_motion = Some("RootNode".into());
scene.try_set_animator(mesh, Some(animator))?;
```

Each fixed tick the engine converts travel through the mesh's world orientation and scale into a horizontal velocity request. Physics resolves the actual distance. A blocked stride is consumed that tick. The motor still handles jumping, stance and gravity. The selected rig subtree keeps its animated height and orientation while its horizontal origin stays at the bind position. A visual-only animation layer can pose the character without moving its capsule.

Keep the selector at its default `None` for the shipped street worker's in-place walk and run. Those clips use speed measured from the motor. The `Advance` clip above is an example of what a game asset would supply. A scene save retains the selector and playback clocks.

### Holding a prop

For visible equipment, bind the prop to an animated mesh once. In a gameplay callback, `prop` and `worker_mesh` are persistent entity references, and `grip` is a validated `AffineTransform` in the joint’s own coordinate system.

The shipped `StreetWorker.glb` uses metre-scale joints. A grip translation of `[0.1, 0.15, 0.0]` offsets the prop by 10 cm and 15 cm along the hand’s local axes. Grips authored against the older worker with the 100× armature scale need their local prop scale and translation multiplied by 100 to retain the same visible size and placement with the baked worker. Keep the grip rotation. This conversion applies specifically to that asset revision.

```rust
use engine::rig::playback::AttachToJoint;

ctx.set_joint_attachment(&prop, Some(AttachToJoint {
    entity: worker_mesh.clone(),
    joint: "Hand.R".into(),
    offset: grip,
}))?;
```

Scene authors can use `scene.try_set_joint_attachment(prop_entity, Some(binding))` during setup. Scene saves keep the binding. Each render uses the same interpolated joint pose and world transform as the character. A hidden owner, unresolved joint or cyclic binding hides its dependent prop. A valid owner and joint make it visible again. Pass `None` to detach and draw the prop at its authored scene transform. Collision and gameplay queries use its scene transform throughout.

### Placing a gameplay entity at the grip

Keep a persistent entity reference to the character mesh and another to the prop. Store the joint selector and a grip transform with your game's attachment state. During a fixed update, resolve the mesh and ask for the grip in world coordinates. This follows the actor’s current blended pose. An offset is expressed in the joint’s local coordinates, so its size depends on the imported armature scale.

```rust
let matrix = ctx.assets().attachment_world(ctx.scene(), character_mesh, "Hand.R", grip)?;
ctx.set_world_matrix(&prop, matrix)?;
```

Handle these calls' errors in your game. A pending or swapped model can temporarily make the joint unavailable. Duplicate joint names require a source-node index. Writing the result accounts for the prop's existing scene parent and rejects transforms that cannot be represented under it. A load can rebuild the binding from the saved entity references, joint selector and grip.

## Choosing edge smoothing

Games can set the `anti_aliasing` field in `RenderSettings` when configuring the renderer. Set it to `AntiAliasing::Msaa4` for four coverage samples per pixel on geometry, including chain-link cutouts. The engine selects `Fxaa` automatically if the adapter cannot resolve the four-sample HDR image or create the matching depth buffer. Choose `Fxaa` explicitly for a lower memory profile. It smooths edges in the final scene image and can soften fine texture details. Existing games default to `Off`.

Pass the settings to `AppConfig::with_render_settings` at startup. Native `Renderer::anti_aliasing()` reports the active mode. The offscreen game host also supports switching modes while assets stay loaded. The native HUD is drawn after scene smoothing. At 1280 × 720, the HDR color and depth targets together require about 49.2 MiB with four samples or 10.5 MiB with Off or FXAA. These figures cover those attachments alone.

## Setting memory warnings for a game

Pass byte limits to the runtime when creating the game. This example allows 256 MiB of tracked CPU resources, 384 MiB of tracked GPU resources and 32 MiB of controlled audio playback.

```rust
use engine::{AppConfig, MemoryBudgets};

let config = AppConfig::new("Depot Row").with_memory_budgets(MemoryBudgets {
    cpu_bytes: 256 << 20,
    gpu_bytes: 384 << 20,
    audio_bytes: 32 << 20,
});
```

F3 shows the bytes in use and the budget for each pool in MiB. Hover over a row for exact bytes. A completed frame above a budget marks its row **OVER** and logs a warning even when F3 is closed. Staying over produces one warning. Returning to or below the budget allows a later crossing to warn again. Zero catches the first nonzero use. The defaults are 512 MiB CPU, 512 MiB GPU and 64 MiB audio. These advisory thresholds let the game keep running. Asset admission, upload, staging and voice limits have their own settings.

| Pool | Included in the measurement |
| --- | --- |
| CPU | Decoded and queued asset bytes, retained color and shadow draw staging, and CPU uniform buffers |
| GPU | Managed asset bytes, draw uniforms, shadow resources, HDR color and depth attachments, and the output texture for an offscreen view |
| Audio | Controlled voice source upper bound and reserved stream buffers |

Windows private commit, driver memory, swapchain buffers, physics and game-owned allocations have separate accounting. An audio voice can retain a shared CPU asset. Read each pool independently. For unattended tests, call `GameHost::memory_counters(&view)` after `render_view`. The offscreen soak records all three counters under `tracked_memory`. A windowed game can implement `GamePlugin::on_memory_counters` to receive the same values F3 shows after a successful presentation.

The native district benchmark samples these counters every ten seconds. In `native-memory.jsonl`, `presented_tick` identifies the frame that supplied the counters and `tick` identifies the fixed update that sampled process and asset memory. The pair report’s `tracked_memory_peaks` gives each pool’s largest sampled value, budget and number of samples above budget. A short spike between samples can exceed the reported peak. Older captures retain their original process and asset measurements.

## Undoing inspector edits

Open F3 and left-click a model in the viewport to select it. The inspector picks the frontmost covered triangle under the cursor, including animated models and models without colliders. Cutout holes and fully transparent surfaces let you select objects behind them. A visible translucent surface is selectable. Clicking sky clears the selection. Clicks on the inspector panel leave the world selection alone. Use Tab to cycle through entities, including invisible markers. Press **G** for move handles or **R** for rotation rings. Drag a colored handle with the left mouse button and release to apply one edit. Red is world X, green is Y, and blue is Z. The preview follows the selected object and its children. Physics updates when you release. **Esc** cancels; releasing over the inspector panel also cancels. An unrepresentable rotation under a non-uniformly scaled parent leaves the original transform intact. A prop driven by an animated joint has a separate attachment offset.

**To edit several objects**, Shift+click each model, or use Shift+Tab to add the next entity. Shift+click a selected object to remove it. A white circle marks each selected pivot. The last added object holds the handles and serves as the pivot for group rotation and uniform scaling. A plain click or Tab returns to a single selection. A group follows a world-space nudge or drag together. A selected child follows its selected ancestor once. If one member rejects the change, all members keep their original transforms. One undo restores the whole group and its selection. Keyboard scaling uses one factor for the group. When a selected root reaches the inspector’s scale limit, the group stops growing or shrinking together.

**To place a prefab**, open F3, select an entity at the desired location and press P. Type part of a prefab path to filter the list. Browse matches with the arrow keys or Tab, then press Enter. The new anchor starts at the selected world-space pivot. With selection cleared it starts at the player's position. In a streamed world, placement belongs to the resident district at that position. Use the existing handles or keyboard nudges to adjust the new anchor. Esc cancels a pending placement. Register the prefab and each referenced resource in the game's asset root so the loader can resolve their IDs.

**To remove a prefab**, select its anchor or one of its members and press Delete. Ctrl+Z and Ctrl+Y work for placement, removal, transforms and component edits in their original order. Restoration reuses the anchor and member persistent IDs. Use `EntityRef` for game references that survive removal and restoration. Detach separately authored children first if you intend to remove only their prefab parent. If a prefab source has changed since deletion, restoration reports the conflict. F5 saves the resident workspace scene. Use the district publication command below to save one authored cell.

**To create a district**, open F3 in a game with a loose asset root and a registered world catalog. Press **Ctrl+Shift+N**. The picker opens at the camera’s grid square. Use the arrows to choose an empty square, then Enter to save its first revision or Esc to cancel. The new anchor starts at the center of the square at Y = 0. Work near the district so it stays within streaming range. With its anchor selected, press **P** to place a prefab. Ctrl+Z and Ctrl+Y undo and redo object edits.

**To publish an edited district**, start the game with a loose asset root and `AppConfig::with_world_catalog("districts/city.world.json")`. In F3 select any one object in the resident district and press **Ctrl+Shift+S**. The inspector shows the grid and file path after a successful save. Restarting the game reads the revised catalog. F5 continues to save a standalone resident scene. F9 loads that workspace scene; reopen the authored world to publish further district revisions.

A version-1 `engine::WorldCatalog` contains `cell_size`, `load_radius`, `retain_radius` and a `files` list. Build each entry with `WorldCell::encode_file` and write the returned bytes under the exact asset-relative path. Write the catalog JSON to a `.world.json` asset, register the catalog and cell sidecars, and provide an always-resident base scene with distinct IDs. All cells use the same ordinary entity ID allocator. The loader reserves their IDs before gameplay spawns begin. Packed games use the same catalog path.

Each successful publication writes a new revision and atomically switches the selected catalog entry. Earlier revisions support existing save slots and are included by the all-assets packer. Reload the authored world if the inspector reports that another editor changed the same district. An independent neighbor edit can be preserved when its identity reservations remain compatible. The catalog is writable only for loose assets. Work directly under the same catalog directory for cooperating editors to share the publication lock.

**To edit a game component**, select one entity in F3 and press K. Tab and Shift+Tab move through its declared fields. Enter starts a draft. Type to replace its value, then press Enter to apply. Text accepts literal characters, and vectors use JSON such as `[1, 2, 3]`. Esc discards a draft, and Esc from the field list returns to the main inspector. Component edits and transforms share Ctrl+Z and Ctrl+Y. F5 and F9 save and reload the resident scene from the main inspector.

For a property to appear, register a persistent game component with inspection metadata and a validator. The field name must match a top-level key in the codec's JSON object. Supported kinds are Boolean, Integer, Number, Text, Vector3, EntityReference and AssetReference. For an entity link, declare a field of type `EntityRef` or `Option<EntityRef>` with inspection kind `EntityReference`. Select the component owner in F3, press K, move to the field with Tab, and press Enter. Click a visible target or type its persistent ID. Enter applies the link and Escape cancels the draft. An empty value clears an optional link. The editor checks that a changed target is still present before applying it. The keyboard editor accepts drafts up to 16 KiB. If gameplay changes a field while its editor is open, close and reopen the field list to inspect the current value. A rejected edit leaves the live component and undo history intact.

To link a sound, model or other registered asset, declare an `AssetId` or
`Option<AssetId>` field with inspection kind `AssetReference`. Open the field
with K and Enter. Type part of the asset's name to filter the paths. Scroll
through the results and click a path, or use the up and down arrows. Press
Enter to apply the selected path. With an empty search, the first
choice clears an optional link. Escape cancels. A game's component validator
can restrict which assets a field accepts. The inspector shows the current
registered path and stable ID for an assigned asset. An unresolved link shows
its saved ID and a missing-asset message. A full asset ID searches by identity.
To repair a missing link, search for the replacement by name and confirm it.

The saved value is the stable asset ID. Keep its `.meta` file alongside the
source when moving or renaming it. Resolve the saved ID through the active
asset registry. When building a pack that contains game-defined components,
pass the same component registry to `asset_tools::build_pack_with_registry`
that the game uses on load.

For procedural editors, convert proposed world transforms with `Scene::local_transform_for_world_matrix` and publish independent roots together with `Scene::try_set_disjoint_local_transforms`. A returned error leaves every local transform intact. Pass each root once and let its descendants inherit the change.

The arrow keys and Page Up/Down move it, the brackets rotate it, and minus/equal scale it. Use **Ctrl+Z** to undo and **Ctrl+Y** or **Ctrl+Shift+Z** to redo. The inspector shows the number of available steps and selects the affected entity after each successful history operation. F5 saves the current workspace scene. It writes a complete sibling file before replacing the selected scene. If another Windows program holds the scene open and prevents replacement, close that handle and press F5 again. Your live edits and undo history survive a failed save. Loading a workspace scene with F9 or loading a game slot starts a new edit history.

Each successful move, rotation or scale change records the exact before/after local transform. The most recent 128 edits are retained across opening and closing F3. A new change after undo starts a new branch. If gameplay changes the target’s transform or parent, the inspector reports the conflict and preserves the current scene. An edit on an unloaded district entity can be retried when the same entity returns. Use the game's save-slot path when the save must include dormant districts.

## Reading a slow frame

For a frame-by-frame CPU timeline, enable the optional `profiling` Cargo feature and attach the engine's Tracy layer in your game's tracing setup. The native district example captured input, navigation, animation, rendering and presentation on Windows. The [profiling recipe](plans/PHASE-7-scale.md#cpu-zones-in-tracy) includes the build command and the local capture settings.

Press F3 during play to see the completed frame-time interval and, on compatible GPUs, a recent sample of the individual render passes in milliseconds. The color pass includes scene geometry, sky and world debug lines. The overlay pass measures the native HUD or inspector draw. The timing covers only passes that ran on the sampled frame. If an occasional hitch is the issue, use the maximum and count above 50 ms alongside the percentiles. For a reproducible renderer workload, use `python tools/benchmark.py --profile` after building the release stress executable. CPU phases and GPU passes have separate entries in its JSON.

glTF and GLB materials can use `MSFT_texture_dds` for stored mipmaps. UBE reads the extension's selected image from a buffer view or a URI. The supported DDS subset is one 2D DX10 RGBA8, BC4, BC5 or BC7 texture. For a non-power-of-two texture, supply the complete chain down to 1×1. A PNG or JPEG in the standard texture slot lets other tools display the model. The chain-link fence has both an embedded PNG and an RGBA8 sRGB DDS. The asset checker reads the stored mip count, and it also opens registered fonts with the runtime font parser. [glTF DDS extension](https://github.com/KhronosGroup/glTF/blob/main/extensions/2.0/Vendor/MSFT_texture_dds/README.md)

The offline model check selects the static or animated glTF reader from the source and validates the full rig before measuring its geometry. A cooked `.ubem` with animation goes through the same geometry budgets. Set `settings.category` to `character` in the sidecar to use character limits. At runtime, load skinned or animated models through the animated model loader. The included StreetWorker demonstrates that path with five clips.

## Ship a portable Windows game

From a Windows x64 build machine with the pinned Rust toolchain, cached Cargo dependencies, Python and cargo-about installed, run the packager from the engine workspace. For the Depot Row persistence example:

```powershell
python tools/package.py --package engine-persistence --name "Depot Row" --asset-list examples/persistence/package-assets.txt --features playtest-headless
```

Distribute the whole `dist/Depot Row/` directory. Players launch `Depot Row.exe`. Keep `assets.pak` beside it. The package contains the game license, regenerated dependency notices, selected asset notices and `version.json`. Depot Row opens doors with E, collects nearby supplies with R, saves with F6 and loads with F7. Its profile lives under `%APPDATA%/ube-examples/persistence/`. Removing the portable game directory leaves saves, preferences and logs there.

For your own game, pass its Cargo.toml with `--manifest` and a release name with `--name`. The packager selects the game package’s `assets` and `dist` directories. Use `--assets` or `--dist` to override either path. Built-in engine examples use the engine workspace’s shared directories. Use `--bin` when a package has several executables. In an optional asset list, put one asset-root-relative file or directory per line. A trailing slash selects a complete directory tree. For example, `vendor/city-kit/` selects the models, external buffers, textures and notices beneath that folder. List dependencies and shared licenses outside it separately. For individual files the packager also picks up a same-stem source notice, such as `Door.SOURCE.md` beside `Door.glb`. Selected notices such as `LICENSE-MIT`, `LICENSE-APACHE` and `ATTRIBUTION.txt` ship under `ASSET_NOTICES` with their relative paths. For unusually named credit files, place them in a `licenses/` directory and list them there. The packager includes the asset budget file and existing identity sidecars. Without a list it checks and packs the entire asset root. Supply a game-aware asset tool that implements `pack` and `check-pack` using `--asset-tool` for custom component codecs. The tool builds offline, checks the cooked pack and publishes the distribution only after the notices and license are present. Choose a fresh `--dist` parent for an additional build of the same name.

For a packaged executable, call `engine::diagnostics::init_game_logging(&paths, env!("CARGO_PKG_VERSION"))?` once at startup. Integrated Street and Depot Row use it to write to both the console and the game profile and to capture Rust panics. If the log file is unavailable, the game can continue with console logging. Games with their own tracing subscriber can attach the writer returned by `GameDiagnostics::open` and install its panic hook directly. Per-game logs rotate at 2 MiB, with a previous file retained. A Rust panic report includes the game version, a backtrace and up to 200 recent lines. These reports stay on the player's machine.

For a packaged Windows game, keep the `GameDiagnostics` handle. If its native `engine::run` returns an error, pass the error, the game title and the optional handle to `engine::diagnostics::report_graphics_startup_failure`, then return the error to the caller. This displays a native dialog for adapter, device and display-surface initialization failures. It includes the active log path when the cause was written successfully, even with tracing turned off. The dialog does not require a working renderer.

Windows games that want reports when native code terminates the game can use the persistence example’s two calls. Dispatch `engine::diagnostics::is_native_exit_observer()` at the top of `main` and return from that branch after `observe_native_exit(game_title, game_identity, build_version)`. Start the observer with `logs.start_native_exit_observer()` just before entering the native game loop. It uses a second copy of the game executable to wait for that session. After a fatal Windows exit it shows the status code and the path to `logs/native-exit-<slot>.txt` when the report could be saved. It has no game window during normal play. Rust panic reports and orderly renderer errors keep their existing reporting paths.

Run `tools/package_sandbox_check.py --package "dist/portable-native-exit/Depot Row" --output <new-evidence-directory> --graphics-unavailable --disable-vgpu` to exercise the failure and recovery. The checker disables the rendering backend for a playtest-enabled game and separately ends another test instance with a controlled fatal Windows status. Windows supplies its software renderer on the healthy launches. The check reads the dialog, dismisses it, checks the exit code and hashes the existing player files before restoring the saved game.

The example's `playtest-headless` build feature includes a packaged installation check. On the build machine run `tools/package_desktop_check.ps1 -Package "dist/Depot Row" -Evidence <new-directory>`. It uses a temporary installation and launches the native game, saves progress, restores it in a fresh process, and checks which files survive removal of the installation. On hosts with the Windows Sandbox CLI, `python tools/package_sandbox_check.py --package "dist/Depot Row" --output <new-directory>` opens the normal native game window in an offline guest, restores a save after relaunch, removes the portable install, and checks the surviving save, settings and log against SHA-256 receipts. Each check uses its own test profile. Add `--disable-vgpu` to exercise Windows software rendering. Both the save and restore processes must report the Microsoft Basic Render Driver for that check to pass.

For a native settings menu, give the game its own identity and call `with_game_settings_menu(engine::input::InputKey::F2)` on its `AppConfig`. Choose a key reserved by the game. Opening the menu pauses fixed gameplay updates. Use the mouse buttons on each row, or use Up/Down to choose a row and Left/Right to adjust it. Enter saves and applies the draft. Escape discards it. Depot Row exposes mouse sensitivity, inverted mouse Y, master volume and separate music, effects, ambient, interface and voice levels. Players can choose a windowed client size in logical pixels, switch among windowed, maximized and borderless fullscreen, and select VSync, uncapped or mailbox presentation. The windowed size is remembered while fullscreen. A custom size supplied by a game or an existing profile stays in the size picker. The renderer chooses a supported presentation mode and the menu reports when VSync is the active fallback. Each game's settings file lives in its own user-data profile.

For controller movement, use the routed action values each fixed update. Disconnecting a controller releases its contributions. If another controller or a key still holds the same action, that input continues. After reconnecting, release the buttons and center the sticks before moving again.

Open **Controls** with Tab. Up and Down select a registered action by context. Left and Right select an existing input or the “Add input” slot. K captures a keyboard key. G accepts a new controller button press or lets you choose a named button or directional axis with Left/Right and Enter, even without a connected pad. Delete removes the selected input. Escape backs out of capture; Escape on the main controls view discards the draft. Enter there applies it. Editing one input preserves the action's other keys, mouse inputs and analog axes. Register your game's actions with its input map so they appear here. The inspector key and the game's settings shortcut stay reserved. A game can implement `GamePlugin::hud_with_input` and use `InputMap::bindings_for(context, action)` to show the player's current controls. Depot Row uses the first assigned input for each HUD prompt and displays “Unbound” for an empty action. Existing games can keep using `hud()`.

For a game that can play silently, use the default `AudioOutputPolicy::Optional`. The engine retries when Windows has no output. Keep the intended music and ambience in game state. Audio Lab clears finished voice handles, waits for the assets and requests the loops again. This lets the same game session play music after output returns. If sound is essential to play, set `AudioOutputSettings.policy` to `AudioOutputPolicy::Required` with `AppConfig::with_audio_output` and report the cause of a startup error to the player.

Depot Row registers its packed footstep clip through `with_footstep_sound_path("audio/footstep.wav")`. This enables the optional audio output. A game can start and keep updating while the engine retries an unavailable device. The offscreen installation probe uses its own silent configuration.

On a Windows Sandbox host, add `--no-audio-output` to exercise native play without an output device. The launcher opens the doors, switches camera, walks, saves, relaunches and restores. It compares the complete scene, inventory, camera, player position, saved tick and backup. Use `--recover-audio-output` to bring audio back in the same running game after the restore. The launcher builds its window driver with the host's .NET Framework compiler. The audio-service changes occur only inside the disposable guest.
