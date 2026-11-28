# Authoring, replay and shipping

The phase exit requires three independent demonstrations. Build a new district in the inspector, including undo and redo. Replay a 15–20 minute single-player survival loop unattended with behavior assertions. Install and exercise a packaged game on clean Windows. Keep the Phase 7 minimum-PC and frame-time evidence separate from these checks.

## Starting point

At `ffbd599` F3 selects one entity with Tab, nudges its local transform, and saves or reloads a workspace scene with F5/F9. Transform setters validate scene and physics constraints. Entities have persistent identity, streamed districts own their placed prefabs, and the save-slot path supports transactional replacement. The general scene writer used by F5 serializes before opening the destination but then writes directly to the file. A workspace scene document contains resident scene content; the game save slot also contains the streaming catalog and dormant state.

The runtime already has a fixed-step playtest session and offscreen graphics, structured assertions, asset packs, per-game user data and settings persistence. Use the actual game entry points when verifying these services together. A passing pack read or short movement replay covers one part of the shipping gate.

## Workspace scene saves

The inspector now uses `save_scene_atomic` for F5. The file format is unchanged. The writer validates and serializes the scene, creates an exclusive sibling, flushes it to disk, closes it and publishes it with a same-directory rename. This supports ordinary local JSON scene files. A killed writer can leave a `.ube-scene-*.tmp` sibling. F9 and later saves ignore it. A successful rename replaces one file name, so any other hard links keep their original contents. Applications needing in-place writes can use the existing `save_scene` API. The workspace operation covers the resident scene. Ctrl+Shift+S publishes a selected file-backed district through the authored world catalog. Sudden power loss is outside the verified guarantee.

## Viewport selection

F3 left-click resolves an entity from the frame rendered for that click. The renderer draws the same posed triangles into a depth-tested integer attachment and reads one physical pixel. It preserves the submitted entity identity through culling, sorting, material splits, and instancing. Material alpha masks and the camera subject's dithered coverage participate. A partially transparent surface is selectable where it contributes opacity. Edge selection uses the pixel center even when display anti-aliasing uses four samples. This pass is requested by a click and waits for GPU readback. At 3840 × 2160 its two temporary attachments total about 63 MiB before driver overhead. The headless game host exposes the same selection through `GameHost::pick_view`.

### Transform handles

The inspector draws world-axis translation arms and rotation rings at the selected entity's authored world pivot. G selects translation and R selects rotation. Handle hit testing and dragging use the presented camera, viewport dimensions and display scale. During a gesture the renderer previews the selected hierarchy, including props attached to a moved character. Release publishes the world transform through the scene's validated world-to-local conversion, synchronizes physics and records one undo entry. Escape, lost focus, leaving the client area, a resize, or release over the panel discards the preview. A changed or removed target cancels the gesture. A rotation that would require local shear under a non-uniformly scaled parent is rejected with the prior state intact. Joint attachment offsets are a separate component.

### Group editing

Shift+click toggles a picked model. Shift+Tab adds the next entity in scene order, including markers. A normal click or Tab replaces the selection. Shift+click on empty space preserves it. White circles identify selected pivots, and the last added member owns the transform handles. A group drag previews a common world-space delta across its hierarchies. Group keyboard nudges use world axes, and group rotation and uniform scaling act around the active pivot.

On release the editor converts the proposed world transforms for independent selected roots. The scene validates every root and affected physics subtree before publishing. Selecting an ancestor and a descendant applies the change to the ancestor once. Group undo/redo checks every member's persistent ID, expected local transform, parent and nearest selected ancestor before changing any root. It restores the selection with the gesture. History retains up to 128 gestures and usually up to 65,536 target records. The newest gesture is always kept whole.

### Registered component fields

F3 opens a keyboard editor with K for a single selected entity. Game-authored persistent components expose top-level fields through their inspection metadata and codec. Boolean, integer, numeric, text, three-number vector and entity reference fields support staged edits, validation, undo and redo. The scene checks the live field against the inspected value, decodes and validates the whole proposed component, re-encodes it to detect sibling changes and installs only the edited component. History retains the actual encoded value after numeric rounding. Runtime and engine-owned components retain their existing mutation paths. When editing an entity reference, click a rendered object or enter its canonical persistent ID. The selected component owner stays in place while the new target is staged. Confirming validates the target against the current scene. An existing unresolved ID can survive save and load, and a recycled entity slot cannot redirect it.

The keyboard editor receives committed text through the native event handler. Its modal input keeps typing, field navigation and gameplay shortcuts separate. General pointer-driven property widgets remain open.
For asset references, the keyboard picker lists paths from the active game's
registry and stores the chosen stable ID through the component codec. An assigned field resolves its path from the current registry. A missing full ID has no search result, even when a different asset contains that ID in its filename. Debug
and release games restored a renamed sound from loose and packaged assets.
Rejected edits preserved the previous value and redo history.

### Prefab placement and removal

P opens a searchable keyboard palette of registered prefab definitions. The selected pivot or the unselected player's position provides a world-space placement. The editor resolves a resident district parent when a catalog is active, loads the definition on the asset worker, prepares the candidate scene's dependencies and verifies the instance before publishing the scene and leases together. Esc cancels pending work. Delete operates on one prefab anchor or member.

History retains the instance record, source baseline, stable parent and member identities. Removal captures the latest game runtime-only components on the branch for in-memory undo. External children, stale authored values, a missing parent or an incompatible source reject the operation before publication. Undoing or redoing a prefab action goes through the same resource preparation. Disk persistence uses the normal prefab reference and authored overrides.

### Publishing a resident district

A version-1 `.world.json` selects the grid settings and registered scene files. The regular game startup reads it from loose, captured or packed assets. In F3, Ctrl+Shift+S resolves a single selection to its resident file-backed district. The writer checks the old digest, the current catalog pin, the schema and the new ordinary-ID reservations. It stages a content-addressed revision directory with its own metadata and publishes a single catalog file under the cooperating writers’ lock. Old revisions remain readable by prior saves. The live streamer advances its clean baseline only after the catalog commit succeeds. Dirty evictions retain their original file pins through save and reentry.

Separate Windows processes exercise a saved district and its untouched neighbor after loose and packed cold starts, with the loose content unavailable to the packed process. A held catalog handle tests the failed commit and retry path. Ctrl+Shift+N opens a grid picker at the camera. Creating an empty district commits its first revision and selects its anchor. The writer reserves the new anchor ID against both the live scene and the latest on-disk catalog. An occupied square or failed catalog commit leaves the picker open for retry.

## Inspector workflow

1. Record successful transform edits as commands addressed by persistent entity ID. Undo and redo must apply the engine’s validated edit path, update physics, and give the same rendered result as the corresponding original state. Check independent edits, rejected changes, redo branching, bounded retention, selection changes, unloading and explicit scene replacement.
2. Add mouse picking and translate/rotate handles with a camera ray through the viewport. Keep handle dragging separate from gameplay input. One drag is one reversible edit. Multi-selection must validate all target changes before publishing them. Verify occlusion, empty space, cancellation and mixed-validity selection.
3. Expose registered editable component fields and a prefab palette. Route changes through component codecs and resource-aware prefab commands. Record a history entry only after publication succeeds. Undo placement or removal must preserve hierarchy, component values and persistent references needed by adjacent entities.
4. Provide atomic workspace scene save and reload. On failure the prior file and working scene must remain usable. For streamed authoring, select a district explicitly, preserve neighboring files and references, update the authored catalog checksum with its content, and verify a cold reload of the edited district and an untouched neighbor. Include loose authoring and subsequent repacking.
5. Use these controls to build a small district, undo and redo edits, save it, open it in a new process, then verify picking, visuals, collision and identity.

## Replay and game settings

Run fixed-step recording and playback with the same game build, resources and seed. Assert player location, persistent entity/component state, relevant game events and error-log status at named ticks. Capture screenshots at repeatable checkpoints and retain machine-readable results for QFN. Exercise the complete survival route for 15–20 minutes, including an interaction, a district crossing and a save/load boundary. Verify that a deliberately broken assertion reports the first failing tick. Keep test controls and observation costs out of normal play where appropriate.

The Depot Row survival route exercises 54,000 fixed ticks from packed assets, with alternating east and west supply runs, a mid-route disk checkpoint and readback from four GPU captures. Each run owns a separate save slot. Recording, replay, wrong-tick configuration and the intentionally broken scene assertion run in fresh processes. See the game-builder guide for the reproducible command and report location.

Depot Row opts into the native pause menu for mouse sensitivity, inverted Y and six volume controls. Run the package check with `--settings-menu` for three real game launches using an isolated profile. The driver edits and cancels a draft, applies it, checks the restored value after relaunch, and reopens after damage to the primary file. The same menu controls logical window size, windowed/maximized/borderless modes and VSync/uncapped/mailbox. Add `--display-menu` to exercise those settings in a separate guest profile. The check measures Windows client dimensions, caption and monitor coverage and compares the GPU's selected presentation modes across launches. The Controls tab edits registered keyboard and controller bindings by context and slot. The package checker’s `--binding-menu` option uses real saves to exercise a changed key and its alternate in two game processes. It compares the entire saved profile against the original with only the intended row replaced. The Windows input-router regression covers fresh controller-button capture and subsequent live action routing. When combined with the other settings checks, the binding scenario runs in a fresh guest desktop. The game HUD uses the current map for its control prompts.

## Packaging and clean Windows acceptance

`tools/package.py` builds the portable distribution using the release builder, asset pack checker and cargo-about. The persistence sample passed save, settings and render verification in separate processes on a clean Windows guest. Assemble the executable, `assets.pak`, regenerated `THIRD_PARTY_NOTICES.html`, license and version under `dist/<Game>/`. Test a package with loose source files unavailable. Route saves, settings and rolling logs to the game’s user-data directory. Verify a panic in a disposable child process records the build version, backtrace and the last 200 log lines.

The fresh Windows checks cover first native launch, saving and loading, persisted settings, files retained after portable removal, software rendering, and optional audio startup and recovery. Native state comparisons use two save generations from separate processes. The `--graphics-unavailable` check exercises failure inside the normal native renderer setup with a playtest-only empty backend set. It checks the Windows dialog and fatal log, exit status, unchanged player data, normal relaunch and subsequent saved-game render. A physical machine lacking DirectX 12 has not been tested. A separate observer now reports abrupt Windows exits during native startup. The accelerated and software guest checks each terminate a test game with controlled status 0xC0000005, verify the separate dialog and retained report against the actual game PID, and restore the saved game after relaunch. The original graphics-driver fault was not reproduced.
