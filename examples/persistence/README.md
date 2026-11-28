# UBE persistence example

A small, engine-independent game using the public `engine` facade. Two prefab buildings have collidable walls and doors. Two supply crates hold a registered game component with mutual persistent entity references. Game-owned inventory, door intent and tick identity are saved alongside the engine's player/camera/clock state.

## Context-first command example

### Collision update UI

```powershell
cargo run -p engine-persistence --locked --offline -- --mesh-commands --root PATH_TO_COOKED_PACK
```

T stages cooked triangle collision, B tries an unavailable primitive selection,
and R restores the original box. The HUD shows preparation, completion and
rejection; the committed collider remains active during preparation/failure.
Held keys do not repeat requests, and new requests wait for the current result.
Use a cooked asset root containing `models/BoxTextured.glb`. Ordinary raw glTF
without cooked collision correctly reports an error rather than generating a hull
at runtime. `--mesh-source ROOT_RELATIVE_PATH --mesh-node SOURCE_INDEX` selects
another collision-only cooked model. Geometry and model graph selection must
match that source; `--mesh-node` is not a flattened render-instance index.

Optional `UBE_MESH_COMMAND_TRACE=1` writes bounded state-change observations to
stderr for desktop acceptance. It does not inject input or alter gameplay.
The window title is `UBE Collision Update Check`; physical audio is disabled.
The public-facade GPU acceptance covers request/event delivery, preserved working
content, actual query distances, held-input behavior, rejection and recovery.
Its headless image captures do not include the native HUD; inspect that UI in
the desktop check before claiming native presentation acceptance.

### Prefab placement UI

```powershell
cargo run -p engine-persistence --locked --offline -- --commands
```

Press E to place a prefab building and R to remove the last one. The example uses
`GameplayContext`, its logical clock, deferred commands and next-tick outcomes;
its HUD shows completion. Held keys do not duplicate placements. It uses the
same public facade and authored building asset as the persistence sample. This
mode demonstrates active-session command ownership; the default mode below
continues to provide the complete-save example. The command demo supports both
loose and prepared asset roots through `--root` and keeps its developer scene
file at `artifacts/runtime/commands.scene.json`.

Run from the repository:

```powershell
cargo run -p engine-persistence --locked --offline
# Or supply an asset directory or a prepared pack:
cargo run -p engine-persistence --locked --offline -- --root assets
```

Controls: WASD move, hold right mouse to look, V cycles cameras, E toggles both example doors, R collects a supply from a nearby crate, F6 saves the `demo` slot, and F7 loads it. The HUD reports request results. Door interaction is deliberately a small sample rule; it is not a complete survival interaction system. Graphics reuse the existing test box/texture. Audio output is disabled. The visible player character and finished survival gameplay remain future engine/game work.

Normal native startup selects `%APPDATA%/ube-examples/persistence` and opts into validated startup settings restoration. Saves are managed under its `saves` directory. Settings writes remain explicit; this example does not provide a settings menu. Windowless automated acceptance substitutes a fresh directory under `artifacts/phase-4` and opens no window or physical device.

The factory prepares a fresh game plugin, rejects unknown schemas, mismatched ticks, duplicate/missing building/container references, broken links, inconsistent door overrides and impossible supply totals. Persistent scene state and player/session state publish together through the existing runtime coordinator. A failed load keeps the working game and input intact. F5/F9 remain separate developer scene controls.

Explicit windowless acceptance:

```powershell
cargo test -p engine-persistence --features playtest-headless,asset-tools --locked --offline acceptance:: -- --ignored --skip coordinator_process_probe --skip district_process_probe --nocapture --test-threads=1
```

This runs actual mapped input, gameplay, physics, background save IO and production GPU restoration with loose files and a pack whose source directory is moved offline. A separate recording case checks exact replay images/game observations. Ordinary tests cover the public prefab loader, private complete snapshot preparation, invalid saved game states and windowless startup guards. Run build/native wrappers under the repository's local verification lock; use the acceptance runner/checkpoint for the current frozen milestone. Native desktop input/focus and the full coordinator-driven kill certificate retain separate acceptance gates.


Coordinator interruption acceptance uses `python tools/coordinator_torture.py` (default50owned writer terminations/profile and fresh graphics-backed reader recovery). The helper takes the local verification lock and stores all evidence under a new phase-4 artifact root. To run ordinary explicit example acceptance, skip the child-only `coordinator_process_probe` and `district_process_probe`; these require their parents' isolated roots/environment. The district tests launch their own reader automatically. Process termination does not certify power cuts or native desktop focus/input.

For the separate owner-driven desktop check, prepare with `python tools/persistence_desktop_check.py --prepare`, then open `Run-Persistence-Desktop-Check.cmd`. Preparation opens no windows. The launcher explains four short game windows: save and fresh-process restore in release and debug. All keypresses are manual; it sends no desktop input. A child-only APPDATA isolates saves under the prepared artifact root. The checker inspects complete saved world/game state, actual native publication logs, restored player/camera and backups, and records the owner's visual confirmation separately. A failed run keeps its evidence; prepare a new root before retrying. The diagnostic continuation passed both native profiles on 2026-11-17; see the checkpoint for its exact source boundary and retained evidence.

## Authored district persistence

`district::create(&asset_root, save_handle)` builds **Depot Row**, a small authored
district using this sample's public scene/prefab APIs and game plugin. It contains
12 building instances, 12 linked prop instances, two functional supply crates,
an added barricade, a removed wall member and an independently rotated door.
Its returned manifest exposes persistent references for inspection. The sample's
door/loot rules still operate on the original two functional buildings/crates;
the other instances demonstrate independent authored state.

The explicit acceptance command above includes loose and source-free packaged
district cases. Each saves a changed district, mutates it again, restores it in
the live runtime, then launches a separate reader process. The reader compares
the complete snapshot, references, prefab differences, player view and near/wide
GPU frames against the saved state. Packaged acceptance moves only its own
temporary source directory offline before either runtime starts. This is a
persistence fixture, not a streaming/performance certificate or finished city.

After a newer build, supply its passing frozen receipt when preparing, for example
`python tools/persistence_desktop_check.py --prepare --reference artifacts/phase-4/removal-reviewed/verified-build.json`.
The default reference retains the earlier assertions milestone for compatibility;
it deliberately rejects a changed checkout. The prepared pointer records the
selected receipt, source and executable hashes. Opening the launcher again cannot
overwrite an already started run's evidence.

## Game-owned payload migration example

`versioned::VersionedDemo` and `versioned::VersionedFactory` demonstrate an actual
game-schema upgrade. After creating the ordinary scene/demo, use these in the
existing application configuration:

```rust
.with_game_plugin(engine_persistence::versioned::VersionedDemo::new(game))
.with_save_factory(engine_persistence::versioned::VersionedFactory(handle))
```

The original `Demo`/`Factory` and normal binary remain the version1 producer. The
versioned example reads version1's `carried` counter and version2's
`inventory.carried_supplies`, then writes only version2. Use the versioned factory
for later sessions after adopting the new writer; the original factory does not
read version2. Both versions retain building/container references, door intent and
completed ticks. Conversion precedes the existing complete game/scene/session
validation. Missing/unknown fields, invalid inventory totals, unsupported schemas
and inconsistent links reject before active-state publication. The engine does
not infer game migrations.

The explicit `acceptance::migration` case writes a real version1 save through the
coordinator, closes that runtime, loads it into a fresh current-schema runtime,
re-saves version2 with legacy backups intact and cold-loads the current generation
in a third runtime. It compares complete normalized world/game/session state at
matching ticks and exact real GPU frames. Re-saving advances one actual completed
tick, including legitimate vertical contact settling. Four malformed/domain/future
controls retain active state, pixels, held input and files and check the intended
rejection reasons. These are fresh engine instances, not separate OS processes or
native desktop acceptance; the separate interruption certificate retains that scope.

## Opt-in native acceptance diagnostics

The sample main honors `RUST_LOG` through the existing tracing filter. Its default
is info. For a scoped game-window acceptance run, `UBE_PERSISTENCE_TEST_TRACE=1`
also emits `PERSISTENCE_INPUT` JSON to stderr: movement/action values, player/camera
context, request/completion events and completed ticks. Idle frames sample at10Hz;
movement and save/load edges are retained. This is local sample diagnostics, not a
global keyboard recorder, and does not change input/save behavior. The native test
launcher supplies its child-only environment and redirects logs to its isolated
evidence folder. Keep diagnostics disabled for ordinary play/performance work.

A native attempt reporting unexpected extra generations or movement remains a
failure requiring trace review. Matching one older backup does not by itself close
an unexplained later-input issue. See the Phase4 checkpoint for current evidence.
