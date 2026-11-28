# Phase 2 migration (active work)

Slices 1–4 cover render interpolation, CharacterConfig, feet/eye presentation and automatic collision sync. The action-map migration below is implemented; whole Phase 2 acceptance is still pending gamepad, generic HUD/DPI, settings and logging. External game repositories are outside this worktree and have not been edited.

## Game actions are owned by the game

GameAction and GamePlugin::on_action are removed. This is an intentional source-breaking migration rather than an adapter that restores hardcoded survival keys. GamePlugin::fixed_update_with_actions(scene, step, player, &ActionState) runs once per fixed step. Its default delegates to the existing fixed_update, so fixed-update-only plugins keep working. If overriding both, only the action-aware hook is invoked by the runtime; it can explicitly delegate once if desired.

1. Build an InputMap before run. The default contains engine movement/camera controls only.
2. Bind game-defined names using InputBinding and engine-owned InputKey/InputMouseButton.
3. Read actions.in_context("gameplay").just_pressed("interact") in the new hook, then execute the game's rule.
4. Return sounds, respawn and input commands in GameFeedback, using ..GameFeedback::default().

Suggested old-to-new names (these are explicit game bindings, never engine defaults):

| Removed enum case | Example game action | Example binding |
| --- | --- | --- |
| PrimaryUse | primary_use | left mouse |
| Interact | interact | E |
| Reload | reload | R |
| SelectSlot(n) | slot_1 etc. | Digit1 etc. |
| ToggleBuild | toggle_build | B |
| CycleBuild | cycle_build | X and/or Tab |
| Eat | eat | F |
| CommandCompanions | command_companions | C |

The mutation consumer demonstrates explicit interact/primary bindings, a game-defined menu context, wheel zoom and runtime E-to-F rebinding. All game-facing imports come from engine. The engine no longer interprets these names as game rules.

## Edges, contexts and rebinding

A down/up tap shorter than a fixed step sets both just_pressed and just_released once, with held false. Several bindings can contribute to the same action; releasing one does not release other held bindings. Wheel impulses latch until consumption, then clear. Analog values use the strongest absolute contributor; digital diagonal motion is normalized while partial analog magnitude is preserved. Separate gamepad device contributors and disconnect cancellation are supported in the input layer, but no physical gamepad backend/acceptance is claimed yet.

InputContext::new("menu") creates a blocking, consuming, cursor-releasing context. Add it to the map, bind actions with bind_in, and return InputCommand::push_context("menu") through feedback. PopContext returns to the previous layer; the gameplay root cannot be popped. with_block_lower(false) permits lower contexts to receive unconsumed input. in_context selects an action owner's view; convenience queries use the highest active context with activity. Inspector always remains a protected blocking overlay. Context transitions and rebinding suppress newly exposed held bindings until release; unrelated active contributors survive a single-action rebind. Focus loss cancels pending presses.

Use InputCommand::rebind("interact", InputBinding::Key(InputKey::F)) for runtime changes (the constructor returns Result). Rebind_in can replace all bindings in a specific registered context; an empty list unbinds an action. Unknown actions/contexts are rejected without partially changing the map. InputMap edits before startup and InputCommand updates in a running plugin share validation. Persistence comes later.

## Physics and presentation

GameFeedback::physics_changed is a deprecated no-op: scene collider/transform/hierarchy edits synchronize automatically. Sync and full debug reload retain character state; respawn explicitly resets it without discarding static geometry. Game-owned scene handles still need reacquiring in on_scene_replaced. Scene::take_physics_changes belongs to the runtime when using engine::run.

PlayerSnapshot.position is capsule center. CharacterConfig::capsule_center_height(stance) derives feet; eye_height(stance) supplies the target view offset. First-person view smooths stance height using presentation elapsed time, with a 0.15-second time constant. Simulation authority remains fixed-step; rendered poses interpolate independently. Mark discontinuous entity moves with Scene::mark_teleported.

## Still pending

The generic HUD migration is now implemented below. Window/render/camera settings and logging hygiene are implemented below; physical controller acceptance remains optional and NOT RUN without hardware. External-game migration/build is NOT RUN; use the public-facade examples and update your external game's source before consuming this branch.


### Physical controller addition

Windows now polls gilrs/WGI after native window creation, through the same InputSystem/context routing as keyboard/mouse. InputMap defaults add controller movement/camera bindings; keyboard/mouse defaults are preserved. Use InputMap::empty or rebind_in when a game needs a different layout. New GamepadSettings is exported by the facade and configured through InputMap::with_gamepad_settings; see creating-a-game.md for defaults, limits and pending physical acceptance. engine.look_x/engine.look_y are signed camera actions. InputSystem::value_in reads a current routed analog value without consuming simulation edges. No gilrs types are public. Non-Windows physical controller support is not implemented.


### Generic HUD migration (source-breaking)

`GameHud` is removed. Return `HudModel` from GamePlugin::hud, or omit the hook for no HUD. HudSlot remains generic. Replace title/subtitle/objective/status/resources/ammo/compass/controls with game-defined HudPanel titles and lines, or HudModel::prompt as appropriate. Replace health/hunger/energy with HudMeter { label, value, maximum, role }; the engine no longer knows these gameplay meanings. Crosshair remains a bool. Replace intro_seconds/canned intro with a HudToast { id, text, duration, role } or game-controlled panel. All engine-owned survival branding/text is removed. See creating-a-game.md for notice lifetime and bounded responsive layout semantics.

`AppConfig::with_ui_scale` validates a 0.5..=3 accessibility multiplier before window creation. Native display scale combines with it; applications should not pre-scale HUD values or pixels themselves. Backend types remain private. Local public-facade consumers are migrated together; external game code/build remains outside this repository and NOT RUN.


### Startup display/camera settings

New facade types WindowSettings/WindowMode, RenderSettings/PresentPreference, CameraConfig, SettingsError and PresentationStatus/PresentationMode are backend-neutral. AppConfig title remains controlled by new(title); new with_window_settings / with_render_settings / with_camera_config builders apply the other startup values. Defaults preserve 800x600 logical/resizable/windowed, automatic vsync intent, 45-degree vertical FOV and the existing offsets. The far plane changes from 100 to 500 m. GamePlugin adds an optional on_presentation_ready callback; existing plugins need no change. See creating-a-game.md for validation ranges, linear clear color and supported fallback policy. Live settings persistence/menus are not part of this startup API.

Low-level engine_render consumers: Renderer::new retains default behavior; Renderer::with_settings accepts checked RenderSettings, and resize now returns Result for unsupported physical surface extents. Camera projection construction uses an engine_core ValidatedCameraConfig so invalid startup values cannot reach a perspective matrix. Facade game code continues using CameraConfig through AppConfig rather than importing renderer/platform crates.


### Diagnostic levels

Application logging remains caller-owned. Bundled examples now enable tracing-subscriber env-filter and install EnvFilter with an info fallback for unset/invalid RUST_LOG. If an external application's sample is copied, include the env-filter Cargo feature. High-frequency/movement/editor diagnostics move from info to debug; raw pointer/keyboard receipt is trace. Lifecycle/settings/save/load/warnings retain their levels. Scripts parsing those diagnostic messages must opt in to the appropriate engine module filter. Local native tools/reference benchmark now pass a shared per-child test environment explicitly. No implicit global environment mutation or always-on diagnostic logs are required.

### Native focus and queued input

The native runtime ignores keyboard, mouse-button, wheel and raw mouse-motion events while its window is unfocused, including late queued inspector/save commands. Native input starts inactive and is enabled from the created window's focus state, then updated on Focused events. Focus loss still clears existing held/latched controls and camera look and disarms the gamepad router. Discarded background events do not become held movement or shortcuts when focus returns; fresh focused events remain usable. Cursor capture requires focus as well as the active input context/hold-to-look policy.

This does not pause fixed gameplay, physics, asset workers or simulation ticks. Explicit programmatic InputSystem actions and public headless/replay scripts keep their existing behavior; recorded look is separate from physical pointer capture. Window close/resize/redraw/lifecycle events remain active while unfocused. No public signature or save/replay format changed. Native test tools must establish real foreground ownership before sending input; a windowed acceptance failure must not be hidden by posting background keys. The corrective dispatcher tests run without a window/device; they do not replace pending native/owner acceptance.
