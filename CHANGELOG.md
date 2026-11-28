# Changelog

## Unreleased — package a third-party asset folder

A game can select a full vendor directory by adding its relative path with a
trailing slash to the packager's asset list. Model buffers, textures, metadata
and credit files under that directory retain their relative paths. Selecting
an individual asset also includes its adjacent same-stem `.SOURCE.md` notice.

## Unreleased — glTF triangle strips and fans

Imported models can use triangle lists, strips, or fans. Indexed and unindexed surfaces work with the same model-loading and packaging APIs. The cooker rebuilds cached models from source on the next cook.

## Unreleased — inspector asset references and transform previews

The component inspector shows the registered path and stable ID of an assigned
asset. A complete asset ID selects only that identity. Translation preserves
the authored local rotation and scale under a transformed parent. The transform
handles preview the local hierarchy pose used when an edit is committed.
`Transform::to_matrix()` exposes the same column-major local affine matrix
used by the scene. Existing callers can continue using their current APIs.

## Unreleased — game callbacks and editor references

Games can call `GameplayContext::request_asset`, `play_sound` and `play_emitter` from event and fixed-step callbacks. Existing feedback hooks continue to work. When migrating a sound to a direct request, remove its old feedback submission to avoid playing it twice. Handle voice admission in `on_voice_started`.

For game components with asset fields, the inspector searches registered paths and stores the stable ID. Custom editors assigning a new asset through `Scene::edit_game_field_with_assets` supply a membership check against the active registry. Existing scalar and entity field edits can continue to use `edit_game_field`.

## Unreleased — game asset residency and native district measurements

The integrated street example now loads its editable 23-piece room and sidewalk prefab in both development and packaged builds. Older saves and packs remain supported. Scoped assets with no remaining handles are now discarded once the scope expires. Active and globally reusable assets keep their existing lifetimes.

Games can now inspect `ctx.assets().stats()` through the public gameplay context. Existing callers need no migration. Games collecting memory diagnostics can sample this snapshot periodically to track live assets, cached assets and their logical CPU/GPU bytes. Windowed district runs record these counters alongside process memory and independently check long-run growth.

## Unreleased — optional CPU frame profiling

Games can enable the `profiling` feature on the public engine crate and attach `engine::profiling::tracy_layer()` to a tracing subscriber. The layer starts an on-demand loopback client for engine frame phases. Existing callers keep their current features and logging setup.

## Unreleased: standing clearance and integrated street hardening

- Navigation standing clearance now includes the native character controller's
  contact skin. Goal attachment no longer selects a wall-adjacent sample that
  the motor can leave but cannot enter. Connection limits and regional rebuild
  padding use the same validated `NavQueryWorld::clearance_radius` envelope.
  Migration: navigation graphs are derived data and rebuild normally; scene and
  session formats are unchanged. Tighter clearance can remove unreachable cells.
- The public street example adds `GeometryMode` and `create_with_geometry` for
  primitive or cooked triangle-floor/convex-crate geometry. Source-free loose and
  packed acceptance uses the ordinary game, physics, save and render services.
- NPC follow requests now apply immediately, keep 1.1 m personal space and stop
  when toggled off. Fixed waypoints retain their configured 0.15 m arrival radius.
  Street game payloads now write version 2. The factory accepts the original
  version 1 radius/stopped-follow rules without mutating private candidates,
  preserves old bytes until publication, then normalizes intent on the first
  gameplay callback. Engine session/scene versions remain unchanged.
- Added `LiveSessionConfig::with_resource_timeout` for continuous asset, audio
  and navigation preparation waits. The default stays 30 seconds; explicit
  budgets must be 1 ms to 1 hour. Readiness resets the wait, no ticks are consumed
  while waiting, and the headless runner's overall deadline still applies.
- Release offscreen checks cover separate-process exact save restoration and
  600-tick replay for three asset variants. Debug, native and complete Phase 5
  acceptance remain separate gates; no minimum-PC performance claim is made.

## Unreleased: context-first gameplay services

- Added `GameplayContext`, deterministic `GameClock`, session-scoped command
  tickets/outcomes and bounded deferred spawn/despawn/prefab requests. Outcomes
  arrive on the following fixed step; callback-issued work commits afterward.
- Added the optional `GamePlugin::fixed_update_gameplay` and `on_game_event`
  hooks. Returning Some(feedback) selects the pre-motor path; default None keeps
  the existing after-motor hook chain. Validated component edits stage one value.
- Added the public persistence sample's `--commands` mode with verified actual
  GPU/exact-replay acceptance,36local gates and preserved legacy regressions.
  Full P5 physics/actor/navigation/camera services remain pending.

## Phase 4 verified: world model and transactional saves

- Closed the scoped world/component/hierarchy/prefab/migration/save/settings
  requirements with36local gates, native save/load and named district restart.
- Completed68general native checks across debug/release, preserving23unchanged
  passes and running45remaining cases. Material reload/recovery and asset-stream
  ready/cancel/failure lifecycle controls pass in both profiles.
- Final audit records exact source/binary/evidence scope and retains failed runs.
  The remaining gameplay, animation/lighting, performance and shipping work is
  tracked in the later phases; this does not complete the whole engine upgrade.

## Unreleased: authored district persistence example

- Added the public `district::create` builder for Depot Row:12building and12prop
  prefab instances with linked registered components, independent additions,
  removals and door overrides. Scene authoring remains in the sample game.
- Added loose and source-free packaged acceptance with live restoration and a
  separately launched process comparing complete saved state, references and
  real near/wide/player frames. See the checkpoint for verified scope.
- Owner-driven release/debug native save/load acceptance passed at a8af1aaa;
  the earlier failed attempt and its unresolved cause remain documented.

## Unreleased: explicit game-payload migration example

- Added public `versioned::VersionedDemo`/`VersionedFactory`, converting the legacy
  carried counter to a version2 inventory object and validating game/scene/session
  invariants before publication. Current writes use version2; the original demo
  remains a separately usable version1 producer.
- Added strict version/layout controls and an actual legacy-writer → migrated
  runtime → re-save → cold-current-runtime acceptance path, with complete state,
  real graphics, backup and failed-load input/file checks. Engine envelope/scene
  formats and recorded-playtest clock rules remain unchanged.
- Native desktop acceptance and the district persistence demonstration remain
  separate Phase4 gates; see the canonical checkpoint for actual verification.

## Unreleased: indexed branch removal and counted locality

- Recursive removal now unlinks siblings by stored parent position and updates
  only affected persistent-ID prefab memberships/deferred attachments. Source
  expansion, additions, reload, missing-source instances, clones and saved-world
  reconstruction retain the indexes; partial anchors cannot silently lose provenance.
- Borrowed child slices remain available. Removal/reparenting can swap the last
  sibling into the vacated position; iteration is deterministic for the same
  mutations and does not promise insertion order. See the Phase4 migration guide.
- Added public `RemovalStats` with actual traversal/unlink/store/index operation
  counts and explicit component-catalog/map/destructor cost limits. Added scaled
  unrelated-world, mutation-churn, prefab/restore and wide-detach controls.
- The native desktop-check tool can bind a new frozen build receipt explicitly
  and refuses to reuse an already started evidence folder. It sends no UI input.
- Corrected a PCM test's seek synchronization to wait for the requested epoch,
  playable state and sufficient buffered frames; the exact sample assertion stays
  unchanged. Production audio behavior is unchanged.

The canonical Phase4 checkpoint records current verification. Settings, the public
persistence example and the full coordinator IO/process-kill certificate have
since been implemented/verified; older chronological entries below retain their
then-pending integration context. Native desktop acceptance, positive game-payload
migration, the named district persistence demonstration and final exit review
remain separate gates. The overall engine upgrade is incomplete.

## Unreleased: live transactional saved-world publication

- Added bounded save/load handles, background slot IO and snapshot capture after completed gameplay/feedback/collision boundaries. Newest unusable generations fall back with a reported source and diagnostics.
- Loads prepare immutable prefab definitions and graphics versions, fresh game/player/physics/clock state, named poses and material UV compatibility before one owner-thread publication. Failed attempts retain active state/resources/input; successful loads clear transient controls, voices and presentation history.
- Added stale-prefab watch handoff protection, shutdown write completion and real runtime/offscreen graphics acceptance. Settings persistence, the public persistence example and full coordinator-driven interruption coverage remain open; see the Phase4 checkpoint.

## Unreleased: complete saved-session candidates and scoped user data

- Added explicit saved scene/game/session payloads, including motor velocity/stance, camera/controller values, seed and completed tick. Framed record helpers validate playtime against the saved clock; transient controls, interpolation and native handles are omitted.
- Added a fresh-game factory contract and private CPU candidate preparation. Callbacks run on the candidate before physics/resources; invalid schema, game state or occupied/unrepresentable collision rejects without editing an active session. Native resource gating and owner-thread publication remain required integration work.
- Added per-game studio/game save/log/settings paths, opt-in AppConfig identity and explicit portable/test bases. Directory creation rejects reparse boundaries and preserves unrelated data. Existing applications without identity retain their behavior; no dependency or package schema changes.

## Unreleased: verified save-storage transactions

- Added bounded game-save framing with game identity, generation, version, time/playtime and SHA256 integrity checks, plus an injectable filesystem protocol and explicit-directory native adapter.
- Save publication stages and verifies three files, rotates verified backups and replaces the primary last under an OS writer lock. Recovery copies independently validated generations under a reader lock; foreign/future files and unrelated data are preserved.
- Added native writer-kill/independent-reader tooling and IO fault, partial-write, read-back, conflicting-generation and exhaustion controls. These verify storage only; whole running world/game/session publication, settings and user-data discovery remain required. See the Phase4 checkpoint for exact evidence.

## Unreleased: explicit bounded scene migration chain

- Added the public migration module and explicit1→2→3→4→5 typed steps. Current-version documents remain borrowed; legacy source-version constraints are checked before promotion and identity assignment.
- Shared source entity validation keeps existing version/pose/material/scale/component rules. Legacy encoded input and migrated output must fit16MiB before activation; migration does not invoke game codecs or replace full scene validation.
- Core construction now applies the migration framework, covering byte/file/root/captured/package/F9 callers. Actual legacy/current GPU parity and full regression status are recorded in the Phase4 checkpoint. World/game/session/settings transactions and100process-kill recoveries remain open.

## Unreleased: lossless missing-prefab startup recovery

- Startup shows renderer-owned markers for unavailable prefab anchors while retaining complete source IDs, saved diffs and ordinary attachments. Healthy prefab siblings still load and receive watched updates. Structural scene and registered-component schema errors remain failures.
- Captured/packed roots share the recovery path; strict validation, package building and F9 replacement stay strict. Restored definitions rejoin the resource-ready watched publication path without resetting anchors or current game state.
- Unresolved attachment transforms remain local to their saved parent and are temporarily presented at world roots. Explicit reparenting cancels deferral; unavailable targets after repair reject publication without dropping links. No marker model or fake child identity enters snapshots.
- See the Phase4 checkpoint for current verification. Explicit migration chains and transactional world/game/session/settings saves with process-kill recovery remain required.

## Unreleased: resource-gated watched world publication

- Development watch now pins working model/material versions, consumes prepared prefab versions and stages a complete candidate. GPU upload, model poses and material/UV checks finish before publication; invalid or superseded candidates retain working resources.
- Pending candidates rebase the latest live scene, preserving surviving handles, runtime-only components, current game edits and ordinary child attachments. Publication keeps simulation ticks, the fixed-step remainder and game callbacks; collision changes use normal incremental synchronization.
- Manual scene reload uses an isolated metadata/resource scope and cancels pending watched publication. Captured and packed sessions retain their existing watch-disabled behavior. Queued observed definition refreshes report Pending before worker admission.
- Actual native-notification/GPU acceptance and the full regression matrix are tracked in the Phase4 checkpoint. Missing initial placeholders, explicit migrations and full transactional saves/recovery remain required.

## Unreleased: isolated resource versions for staged world updates

- Added AssetScope/AssetScopeMonitor and fallible scoped requests. Aliases share within one scope; separate scopes and ordinary handles retain independent resource versions, including the same AssetId. Scoped attempts never reload in place.
- File notifications invalidate scopes while retaining their working versions. Registry replacement/rejection and clear invalidate even unused candidates; monitors retain notification state without old metadata inventories. Tracking, identities, pending work and cache lifetimes remain bounded.
- Real GPU tests preserve exact working pixels while a same-ID candidate uploads and after pose/source rejection. Automatic scoped prefab-world publication remains the next integration, alongside other outstanding P4 work.

## Unreleased: schema-aware prefab asset payloads and watched versions

- Added PrefabAsset, schema-aware worker registration, immutable shared blueprints and content versions based on definition inputs, selected metadata and canonical prepared data. ID/path sharing, bounded admission and last-good reload behavior use the existing asset service.
- Added normalized, cancellation-aware dependency reads/tracking. Real Windows notifications cover nested source edits, reference metadata, failed replacements and repair; captured/source-free package serving retains the game schema.
- Production GPU upload handling acknowledges CPU-only prefab payloads with zero new managed graphics allocations. AppConfig registers the prepared application schema. Automatic watched scene publication with fresh-state rebasing and resource readiness remains required next.

## Unreleased: merge prepared prefab bases into live instances

- Added update_prefab_instances and PrefabUpdateReport for atomic CPU merging across all matching instances. Surviving handles, runtime-only state, root placement, saved field intent, added parts and external child links are preserved. New/removed base parts and builtin/persistent component removals use existing validated mechanisms.
- Valid parent reversals stage changed edges; orphaned edits, external-child loss, ID/depth/schema failures reject the complete batch. Repeated identical updates retain identity and leave transform/physics notifications unchanged.
- Real source-free packaged gameplay exercises prepared updates on an already loaded mesh, health70/max180, transient state, failed replacement, saved intent and exact replay. Automatic prefab payload/watch/version/readiness publication remains open, alongside placeholders and full transactional saves.

## Unreleased: stable keyed additions to prefab instances

- Added PrefabAddedNode and atomic add_prefab_children batches with stable added/<key> identities, forward parent links and existing schema/parent/depth/collision guards. Working handles and transient components survive accepted additions; rejected batches preserve the active scene.
- Instance snapshots keep full authored added data, cross-boundary ordinary links and reserved deletion tombstones while retaining base property edits. Root/source-free package validation and real packaged game replay exercise added owned models.
- Dedicated live base merging/watch/version/readiness, missing-definition placeholders and full transactional saves remain open.

## Unreleased: fine component payload edits in prefab snapshots

- Added typed PrefabComponentPatch/PrefabComponentEdit records for component additions/removals, null values and nested object-property edits. New snapshots retain changed properties while unedited component fields and unrelated components follow new base defaults; explicit equal-default edits retain intent.
- JSON pointers address object keys, including escaped/empty/numeric keys; arrays replace whole values. Bounds, disjoint-path checks and final game codec/validator/persistence-policy checks run before accepting loaded state. Existing Scene5 whole-component-list overrides retain their original whole-list behavior.
- Extended real source-free packaged gameplay to retain saved current health75 while adopting a newer maximum150. Live base watching/merging, keyed added prefab children, missing-definition placeholders and atomic full-session saves remain later P4 work.

## Unreleased: prefab scene resolution in runtime and packages

- Normal startup, selected-root scene loading and staged developer reload now resolve prefab dependencies from loose, captured or packed roots. External developer scene files keep their explicit paths. All roots share one bounded dependency inventory; source/check-pack validation checks expanded references and saved overrides while preserving original scene/definition bytes.
- Exposed load_prefab_blueprint without asset-tools. engine_assets now always depends on the existing engine_scene crate; no external package/version or pack/scene format change. Ordinary legacy runtime paths remain supported; release packing still requires registered references.
- Automatic model/material ID enrichment now updates original prefab baselines separately from instance edits. Staged reload retains its GPU/material/pose readiness gate and old bindings/registry on failure. Watching and patching existing live instances with transient data preserved, keyed additions, finer custom patches and missing placeholders remain P4 work.

## Unreleased: live prefab instances and reference-based snapshots

- Added staged Scene::instantiate_prefab and persistent prefab_member references. Scene clones retain independent provenance; failed allocation/schema/ID/parent/depth checks do not publish a partial instance.
- Scene5 snapshots retain ordinary anchors plus prefab asset references, property overrides and removed paths, omitting expanded children. Cross-boundary ordinary children use explicit persistent parent references. Added library-aware document/file loaders; ordinary loaders reject unresolved instances. Explicit overrides survive matching new defaults; unoverridden properties follow the supplied base asset.
- Added core rejection/round-trip and real offscreen game save/edit/remove/respawn/replay coverage. Runtime root-aware loading, instance reload/readiness, stable added-child diffs, fine-grained custom-component payload patches and missing-prefab placeholders remain P4 integration work.

## Unreleased: portable prefab definitions and package preparation

- Added version1 PrefabDocument trees with explicit local keys, display names, typed scene data and nested asset mounts. PrefabLibrary validates registered components and prepares deterministic read-only blueprints with stable child-ID proposals, bounded iterative dependency expansion and whole-tree depth validation.
- Added root-aware prefab preparation to offline asset tooling, including loose/captured/source-free packed roots, metadata-ID agreement and typed model/material/dependency references. Asset checking now validates prefab content; packing preserves original definition bytes and checks the real prefab format instead of treating it as a SceneDocument.
- This is the preparation foundation. Live instance ownership/publication, saved instance diffs/additions/removals, runtime asset payload/reload and missing-instance placeholders remain P4 work; a blueprint is not a baked scene or a complete prefab instance. Added the owner's cross-phase existing/free asset compatibility requirement and real-pack acceptance plan.

## Unreleased: persistent entity identity and references

- Added nonzero world-local PersistentId values, checked monotonic low63-bit allocation, persisted counters and O(1) lookup. Scene5 stores canonical decimal strings beside its file-local hierarchy labels; metadata-free legacy1..4/early5 files migrate deterministically. Partial/duplicate/regressed identity metadata rejects.
- EntityRef stores persistent intent and validates an optional generation/identity cache. Serialization omits runtime handles; missing targets remain missing after ordinary deletion/slot reuse. Runtime generation overflow retires slots. try_spawn returns contextual allocation errors; compatibility spawn returns Entity::INVALID on allocation failure.
- Reserved the high-bit namespace for deterministic prefab-child hashes from instance IDs and explicit stable key paths. Hash collisions reject rather than remap. Reused pinned sha2 with no external package/version change. Actual prefab expansion/provenance remains the next P4 integration.

## Unreleased: per-axis world scale and affine box collision

- Transform.scale is now [f32;3], with with_scale_xyz/try_with_scale_xyz and retained uniform helpers. Legacy numeric scales load as equal XYZ values; saved scene5 emits arrays. Nonuniform content requires version5, and every axis must be finite, positive and within MAX_SCALE.
- Keep-world accepts representable nonuniform TRS and rejects shear with a per-column numerical reconstruction bound. Generic inspector scaling/display and saved-scene test helpers use XYZ values.
- Orthogonal static boxes retain cuboid collision; sheared boxes use their actual eight transformed corners and closed convex topology. Sync preserves handles when shape kinds change. Added geometry, character-contact/removal, malformed-input and real rendered/replay coverage.

## Unreleased: cached world hierarchy and explicit parent modes

- World matrices are generation-checked cached values, refreshed root-first for coalesced affected branches at physics/extraction boundaries or on demand. Counted work is exposed through WorldTransformStats; cloned scenes own independent thread-safe caches.
- Added KeepTransform::Local/World parenting and child-detach deletion, borrowed children/depth access, and iterative despawn_recursive with typed-data/cache/physics cleanup. Existing set_parent/despawn retain local-transform behavior. Unrepresentable keep-world conversions reject before tree edits.
- Enforced maximum hierarchy depth64 (root depth0), including the complete moved subtree and legacy scene loading. Deep invalid documents reject on a small stack. Per-axis scale, stable IDs, prefabs and atomic save-game transactions remain P4 work.

## Unreleased: deterministic opaque draw groups

- Opaque/masked batches now use their first scene ordinal within each pipeline for group order. Worker completion and allocation-time model/material tokens no longer decide equal-depth surface precedence.
- Preserved compatible pipeline/material/mesh batching and back-to-front individual transparent draws. Group ordering uses the bounded draw staging buffer and two in-place sorts, with no scratch allocation; record-size accounting remains automatic.
- Added allocation-order permutation coverage and retained culling, staging-budget and zero-allocation checks. Actual raw/cooked/packed city rendering is checked without relaxing pixel tolerances.

## Unreleased: game-aware scene validation and packaging

- Added opt-in engine/asset-tools APIs for source checks, pack builds and mapped pack checks using a game's ComponentRegistry. Standalone schema-less tools continue to reject unknown game types.
- Shared bounded scene validation checks component decoding/validation/encoding and model/material reference kinds. Packed scenes retain their original bytes; invalid/unknown/duplicate records and failed encoders reject instead of discarding payloads. Stream callers publish only successful output.
- Added schema-aware deterministic/source-free pack tests and a public offscreen game acceptance path covering packaged custom state, record/replay, invalid snapshots and missing schemas. Full prefab/identity/save transactions remain P4 work.

## Unreleased: built-in typed component storage

- Moved model, material, shared model-pose and box-collider values from Node into the shared generation-checked sparse sets. Existing getters/setters preserve lifetime checks, same-asset pose identity, material/model constraints and coalesced physics changes.
- Default registries describe four EngineOwned component types. Borrowed read queries can join them with game data; generic mutable access/queries/removal, codec replacement and persistent record injection are blocked so callers use validated Scene setters.
- Existing scene fields remain the engine-owned persistence adapter, with no duplicated component records or scene format change. Bind pose remains absence of an explicit Arc<ModelPose> component. New tests cover typed read identity, guarded writes, legacy files, pose sharing/release and generation/physics cleanup.

## Unreleased: registered scene persistence

- Scene format5 stores declared persistent game components; versions1–4 still load. Scene snapshots now return Result, and save/replay callers propagate serializer/validator failures before writing or hashing a document. Runtime-only data stays omitted.
- Scene owns an immutable shared registry. GamePlugin registration runs once before scene loading/session identity; AppConfig, loose/packed/captured-root scene loading and background debug reload carry that schema. Unknown types/policy conflicts reject rather than dropping data or promoting transient values silently.
- File reads and writes enforce the16MiB scene limit. This is scene-document validation, not the later atomic save-game manager. A public offscreen game test loads custom data from a real scene file, updates it, records/replays it and rejects an invalid snapshot.
- Removed rebuildable incremental caches and stale dependency debug symbols at the owner's request, preserving source/history/evidence/current executables. Automated Rust verification defaults to CARGO_INCREMENTAL=0, with an explicit environment override respected.

## Unreleased: registered component codecs and staged replacement

- Added explicit persistent/runtime registry policies, validated inspection descriptors, serde or game-owned codecs and contextual validators. Duplicate names/types and unknown, repeated or runtime-only persistent records are rejected.
- Component records can be captured in stable name order, fully decoded/validated, then applied to one live entity after target generation/type preflight. Replacement removes only the registry's persistent types and preserves transient data; returned preparation/preflight errors leave the target unchanged.
- Record depth/node/encoded-byte limits and bounded UTF8 diagnostics guard the shared codec mechanism. Rejected JSON, including unprocessed records after an early error, is disposed iteratively to avoid recursive-drop stack overflow. Scene v4 IO remains unchanged: automatic registered scene persistence, built-in storage migration and full save transactions are the next integration work.

## Unreleased: typed runtime component foundation

- Games can attach explicitly runtime-only typed data to live scene entities through the public facade. Generational sparse sets support borrowed access, replacement/removal, independently cloned containers and complete cleanup on despawn; stable type names reject collisions before mutation. Values follow their own Clone implementation.
- Read and mutable callback joins cover one through four types, drive the smallest dense set and expose candidate/probe/match counts. Mutable joins reject repeated types before callbacks and use checked disjoint storage borrows without unsafe code.
- Runtime-only data is deliberately absent from scene files. Registered persistent components, built-in component migration, stable entity IDs, prefabs and transactional save games remain the next P4 work; this does not claim that those systems are complete.

## Unreleased: native input respects window focus

- Fixed queued native keyboard input executing inspector/save commands after focus loss. The runtime now tracks focus from window startup and focus events, and ignores unfocused keyboard/button/wheel/raw-motion events before they can change controls or inspector state. Cursor capture also requires focus; gamepad initialization uses the same state.
- Focus loss retains input/camera clearing and controller disarming; fresh focused input works normally. Fixed gameplay and explicitly routed programmatic/headless replay remain independent of native window focus. No API, format or dependency change. Actual dispatcher regressions preserve an existing scene file on background F5 and verify movement/view/lifecycle controls. Native desktop acceptance remains separately pending.

## Unreleased: bounded no-error-log assertions

- Added playtest::logs::LogCapture/LogReport and LiveSessionConfig::with_log_assertions for shared native/headless sessions. An explicitly installed ERROR layer captures same-process game/worker events independently of formatting filters; an active-span probe rejects missing/disabled capture. No caller global subscriber is silently replaced.
- Error events stop at the completed fixed boundary and fail the report, including the final tick. Retain32 structured events with2048-byte fields/256-byte targets, count excess events, mark truncation/in-flight formatting, and fail closed on collector loss/poison. User formatting runs outside the mutex and late completion cannot leak into another session.
- Sandbox --assert-no-errors selects this policy for controlled sessions; diagnostic fixture modes exercise error/worker/flood/warning/final-tick cases with RUST_LOG=off. Normal sessions remain opt-in. Existing pinned tracing-subscriber becomes a runtime dependency and tracing a sandbox dependency; locked external packages/versions remain unchanged. Log report fields are additive; native acceptance/full G12 and other phase gates remain open.

## Unreleased: public headless game sessions

- Added optional engine/playtest-headless and sandbox playtest-headless features, exposing playtest::headless::{HeadlessScript, HeadlessOptions, run, run_with_options}. Scripted sessions use actual shared fixed gameplay, plugins, scene updates, asynchronous assets, physics and production GPU screenshots without creating a native window or opening input/controller/audio devices. Replay consumes the trace; record consumes bounded routed action/look snapshots.
- Sandbox --headless fixture|record|replay provides a public-facade entry point for QFN checks. The explicitly selected fixture game exercises seeded state, dynamic model loading, respawn and both cameras. Normal builds reject --headless before platform startup. Reports add execution/window_created/physical_device_opened; protected files, failure reports and same-build/content/settings identity remain enforced.
- Separated the renderer's optional offscreen host from stress/resource-churn/cook/watch features; no external dependency, lockfile or trace/scene/pack schema change. Observed wall budgets cannot interrupt a blocked driver or worker. Full G12, native window/device acceptance and the P3-visible/P4 gate remain open.

## Unreleased: exact-tick screenshot assertions

- Added playtest::screenshots requests, bounded PNG reference plans/tolerances/results and LiveSessionConfig::with_screenshots. Sandbox --record/--replay accept a final --screenshots PLAN_JSON. PNG outputs reserve new files; references are copied/decoded under explicit limits before the native event loop. Live reports include per-image hashes, camera, draw counts and mismatch metrics; failed/unreached captures cannot silently pass.
- A capture barrier stops at the requested completed tick, freezes the authoritative game camera and waits for current model/material/pose bindings before production geometry readback. First-person stance height excludes frame smoothing; normal presentation remains unchanged. Native Renderer and the offscreen test host share the draw/readback path, including BGRA-to-RGBA normalization. Captures exclude HUD/inspector/window composition and perform blocking diagnostic GPU/PNG work.
- Runtime now uses the existing pinned image0.25.10 (MIT OR Apache-2.0) normally instead of only under resource-churn. No package/version/source or scene/cook/pack/live-trace schema change; strict regenerated notices are normalized-identical. New report fields and public request types are documented in migration/phase-8-replay.md. Native window/device and full G12 acceptance remain pending.

## Unreleased: shared per-tick gameplay feedback

- Fixed ordinary-game respawns being delayed/coalesced across catch-up steps. Player updates, game callbacks, scene update, collision synchronization and respawn now share one fixed-step dispatcher with replay. Valid feedback finishes before the next tick regardless of rendered-frame grouping. External collision edits still synchronize on zero-tick frames; invalid respawn requests preserve the actor.
- Retained normal asynchronous asset behavior, audio/feedback order, input, presentation and per-frame callbacks; resource waits/trace observations remain session-specific. Real ordinary-dispatcher regression first reproduced the bug, then passes at1/2/3/5 steps per frame. Extended separate-process GPU proofs compare ordinary gameplay with recording and replay. No dependency, facade signature or data-format change. Windowed acceptance remains pending; see docs/migration/phase-8-replay.md.

## Unreleased: controlled native playtest sessions

- Added playtest::live::LiveSessionConfig/LiveReport and AppConfig::with_playtest_session, plus sandbox --record/--replay. Sessions capture asset inputs, bind executable/settings/content/seed identity, gate current model/material/pose/audio-binding readiness and route recorded actions/look at fixed boundaries. Replay restores the recorded initial view and ignores physical gameplay input.
- Added GamePlugin::playtest_state opt-in for canonical game-owned observations (16KiB maximum), full scene-document/pose/generation fingerprints and exact post-step player/game/scene divergence reports. Controlled steps observe scene updates and respawns, pause before pending resources and stop inside a catch-up batch. Protected bounded JSONL/report outputs preserve incomplete recordings and explicit failure results. Physical audio must be disabled; per-frame stats/presentation callbacks and inspector edits/reload are excluded during sessions. Ordinary runtime path remains available unchanged.
- Both-profile separate-process proofs exercise the actual shared native startup/tick functions with physics, seeded game logic, dynamic model requests, scene updates, respawn and real offscreen GPU captures. Native window/input acceptance, stable P4 component assertions, log assertions and long-loop/shipping acceptance remain outstanding. No dependency or scene/cook/pack-format change; live traces use their own version1 schema.

## Unreleased: live replay prerequisites

- Added bounded AssetRoot::pin_for_replay, PinnedAssetRoot/AssetSnapshotLimits/Stats and AppConfig::with_captured_assets. Windows loose captures own private guarded bytes and a frozen namespace while originals remain editable; packed captures retain existing immutable backing. SHA256 identifies actual captured bytes. Captured metadata/reload reject and runtime watching is disabled; blocking startup/final-owner cleanup and source-concurrency limits are documented.
- Added AppConfig simulation seed and GameContext::simulation_tick, with executed per-scene tick numbering and versioned stateless sample(stream_id). Existing fixed-step/physics/plugin ordering is preserved. Added AssetView::scene_ready for current model/material/pose pending/readiness/errors. Native recording/session routing, automatic readiness clock gating and full game replay remain required. No dependency or data-format change; see docs/migration/phase-8-replay.md.

## Unreleased: Phase 1

- Runtime rendered instances grow their GPU uniform capacity within device/dynamic-offset limits.
- New runtime model paths resolve once, cache success/failure, and warn once on failed requests. Missing startup assets remain fatal. Failed runtime assets are skipped rather than crashing; new paths in debug reload are validated before scene replacement.
- Renderer internal model-upload APIs now return Result as preparation for GPU validation and texture limits.
- Phase 1 final acceptance: 85 regular tests plus explicit DX12 validation and all 38 native checks pass; public API additions and migration are documented in docs/phase-1-checkpoint.md.

- HUD and inspector share one font-atlas context. Atlas changes are uploaded even on skipped presentation, and texture frees are consumed on every renderer exit path. Debug HUD rendering no longer drops unapplied texture deltas.

- Added GamePlugin::on_scene_replaced with a default body. Games storing entity handles must rebuild those handles after debug reload.
- Debug reload preserves the application scene updater and invokes the game hook before rebuilding collision. It no longer installs the demo spinner.
- Empty scenes are accepted. Built-in example animation is removed from engine simulation and explicitly supplied by the sandbox; the gallery updater safely tolerates absent entities.

- Added Transform::validate/try_with_scale, Scene::try_spawn/try_set_local_transform, SceneMutationError, MAX_COORDINATE and MAX_SCALE through the public facade. Invalid legacy spawn substitutes identity with a warning; invalid legacy transform edits return false without changing state. with_scale no longer panics. Collider deserialization validates constructor invariants.

- GPU callbacks retain contextual device errors instead of invoking the backend default panic handler. Texture dimensions are checked before upload; startup errors are fatal and runtime asset errors are cached/recoverable. Asset validation scopes preserve device usability. Automatic device-loss recovery remains future scope.

- Geometry explicitly uses counter-clockwise front faces with backface culling. UI pipeline culling is unchanged.

- Right mouse now captures only while held; left mouse invokes primary use without capture. Repeated keys no longer trigger gameplay actions, camera cycling or inspector commands. Inspector input blocks game actions. Platform KeyInput carries the repeat flag; configurable generic actions remain Phase 2 work.

- Derived collider transforms are checked after hierarchy composition before constructing Rapier shapes; invalid world geometry is skipped with a warning. This adds a dependency on the existing MIT-licensed tracing package, with no new resolved packages.
- Sandbox demo animation composes rotations from the current transform, preserving translation and scale across reloads even when entity handles are reused.

## Unreleased: Phase 2 progress

- Rendering blends the last two fixed-step object poses and character positions while retaining per-frame look. Gameplay snapshots remain authoritative and uninterpolated.
- Scene::mark_teleported marks an entity and current descendants for a clean presentation snap. Reload and respawn reset presentation history; external editor/action transform edits display immediately. This flag is transient, not part of the scene file.
- The runtime directly uses existing glam (MIT OR Apache-2.0); no new resolved external package. Native movement acceptance now includes a static-scene 120 Hz pixel sequence so object animation/HUD cannot hide camera stepping. Slice 1 acceptance: 94 regular Rust tests and all 38 native cases pass after a focused inspector acknowledgement correction; static-scene movement capture distinguishes smooth motion from a deliberately stepped negative control.

- WIP before owner-requested restart: CharacterConfig/CharacterConfigError and AppConfig::with_character configure capsule, movement/energy, gravity/fall, autostep/slopes/snap and stored eye-height settings. Invalid config is rejected before native startup. All runtime rebuild paths retain validated config. Physics course tests pass, but workspace acceptance is blocked by the new low-jump trajectory regression; this slice is not release-ready. Eye-height presentation and native street course remain pending.

- Resumed CharacterConfig WIP: low jumps now retain upward velocity while leaving Rapier's predicted ground-contact band; ceiling collisions cancel ascent. Original short-jump regression and a new ceiling test pass. Custom capsule height preserves initial feet location.
- Added an original MIT procedural street blockout (matching mesh/colliders), third-person public-facade example and native enabled/disabled-autostep course test. The lifecycle variant also verifies custom settings after editor edits, reload and game-feedback physics rebuild.
- Native audio keyboard events now include scan codes; capture helpers restore the owned test window and wait for a drawable client area before saving an image. Earlier failed runs remain in artifacts.

- Eye/feet presentation: first-person uses configurable stance eye offsets above feet with a 0.15 s exponential time constant. Physical PlayerSnapshot.position remains capsule center. Interpolation tracks stance for both endpoint poses to avoid a height-change bump. Third-person/top-down target offsets now use feet; third-person standing view is preserved. CharacterConfig exposes capsule_center_height and eye_height helpers. Slice 3 verification: 107 Rust tests, six gates, all 38 native checks and four street lifecycle cases PASS.

- Automatic collision sync: scene mutations coalesce affected collider entities, with explicit child links for ancestor updates/reparent/despawn. Physics updates existing handles and preserves stance, vertical velocity, grounded state and pending input. Full scene reload replaces collision geometry while retaining the actor; respawn resets only the actor.
- GameFeedback::physics_changed is deprecated and ignored. Scene::take_physics_changes and PhysicsChanges support runtime integration; engine-owned batches must not be consumed by a game using engine::run.
- Overlap recovery tries bounded upward probes then contact-normal pushes, retaining the original pose with a single warning if unresolved. Camera presentation snaps to a successful correction without clearing controls.
- New tests exercise actor-state preservation, real moved/removed-wall queries, invalid derived collider recovery, one updated handle among 10,000 colliders, bounded overlap recovery, and native crouch/prone/reload/queued-jump/ascent/fall behavior. A deliberate old-rebuild negative control is rejected; normal source was restored before final builds. R07 acceptance: six Rust gates, 118 regular tests, all 40 native cases and four street cases PASS; expanded pedestal/camera correction also passes in both profiles.

- Input-map migration (source-breaking): removed GameAction/on_action and the hardcoded survival-key router. Games explicitly bind named actions and receive one fixed_update_with_actions hook per step; its default delegates to fixed_update. Added ActionId, InputMap/Binding/System, ActionState/Value, context stack, runtime input commands, engine-owned key/mouse IDs, wheel pulses, pointer settings and synthetic per-device gamepad sources. No new dependencies; physical gamepad backend remains next.
- Action edges latch until simulation consumption; contributors, context ownership/consumption, focus cancellation and contributor-safe runtime rebinding are tested. Inspector blocks game input, including rebound actions. Engine movement uses action values and preserves partial analog strength. Native action checks now cover menus, rebinding, short taps and wheel routing. See docs/migration/phase-2.md. Slice 5 verification: 127 Rust tests and six gates PASS; combined 40 native cases and four street cases PASS, with affected action reruns after duplicate binding normalization. Physical gamepad integration remains next.


- Windows controllers: pinned gilrs 0.11.2/WGI, initialized after window creation, optional failure fallback, default generic movement/camera bindings, radial dead zone/response curve, linear triggers and digital hysteresis, per-presentation camera look, contributor-safe disconnect and neutral rearm after focus changes. GamepadSettings validates before startup; all physical sources still use contexts/rebinding. Rumble disabled; physical hardware and sleep/resume acceptance remain pending.


- Generic HUD migration: removed survival-specific GameHud fields and canned game branding. HudModel/Panel/Meter/ColorRole/Toast and existing HudSlot describe application-owned information; hud() defaults to empty. Bounded responsive panels/slots/prompts, crosshair, monotonic ID-based timed notices and invalid-meter fallback use the shared inspector atlas.
- Native display-scale events and per-frame DPI now reach egui point dimensions/native pixels-per-point. Added validated AppConfig::with_ui_scale accessibility multiplier; renderer continues applying FullOutput scale once. Real cross-monitor DPI changes remain hardware acceptance, distinct from automated 100/150% effective-size captures.


- Backend-neutral startup WindowSettings/WindowMode, RenderSettings/PresentPreference and CameraConfig validate before native creation. Window title, client size/resizability/mode, linear background clear and supported present mode reach real backends. Actual/requested presentation status is logged and exposed through optional GamePlugin::on_presentation_ready.
- Camera FOV/near/far, player-local third-person target/distance and top-down height reach all camera modes/presentation; default far plane is 500 m. Invalid surface extents now fail contextually before allocation at startup/resize. Only local engine_core dependency edges were added; no external package.


- Logging hygiene: examples install EnvFilter with info fallback; per-event/character/footstep/editor/frame/resize diagnostics are debug and raw input receipt is trace. Lifecycle/settings/save/load/warnings remain visible. Native scripts/reference benchmark explicitly opt in through a shared child environment; repeating fixture samples are gated. Added real default/invalid/diagnostic logging checks in both profiles. README public API example now uses HudModel and propagates runtime errors.


## Unreleased: Phase 3 assets (in progress)

- Added explicit/environment/executable/development asset-root selection, portable checked virtual paths and one legacy-prefix warning per root. Startup/dynamic/F9 models, runtime sound resources and UI fonts share the same root. Explicit filesystem scene documents remain distinct from root-relative scene assets.
- glTF imports parse once and preflight external image/buffer URIs before I/O; malformed percent-decoded UTF-8 and root escapes are contextual errors. Font data is bounded/validated before UI startup, with embedded default bootstrap for asset-free apps. Generated failure fixtures stay within an ignored test directory under the root.
- Added portable executable/cwd, reload/audio/font and invalid-choice native probes plus lexical/junction/URI/font tests. This is the root slice; the full asset pipeline remains incomplete.

- Added opaque OS-random 128-bit AssetId, bounded validated sidecars, read-only development ID/path registry and ube-asset new-meta (non-overwriting creation with human/JSON outcomes). Missing, malformed, orphan and duplicate metadata have contextual diagnostics; scanning rejects reparse entries.
- Scene v2 preserves model_id plus readable hint, reads legacy v1, and resolves known IDs before paths at startup/dynamic/F9. Registry reload failures retain the live scene; F5 enriches a saved clone. Bundled assets/scenes migrated; source callers using SceneEntity literals must add model_id. Typed async AssetServer and remaining full P3 pipeline are still incomplete.

- Added typed strong/weak asset leases, Pending/Ready/Failed and worker decoding with bounded channels, identity sharing, retention/failure cache limits, cancellation and owner-thread resumable commit contracts. Partial GPU allocations are counted; elapsed time/soft-deadline overruns and hard accounted byte limits are reported.
- Added incremental DX12 model upload and releasable monotonic model tokens, embedded checker-cube placeholder, CPU-only decode-probe CLI, and separate real native stream consumer. Normal runtime ModelRegistry replacement and full P3 async acceptance remain in progress.

- Replaced normal runtime ModelRegistry with persistent per-entity AssetServer leases, budgeted owner-thread commits and checker rendering for Pending/Failed models. Despawn/model changes release leases; default inactive cache controls residency.
- Added validated AppConfig service/upload controls and per-frame GamePlugin/inspector asset counters. F9 reads scenes/registry off-thread, stages candidate handles and preserves current scene/player on failure; manual reload retries repaired Failed assets with new attempts while retaining old leases until publication. Startup model failures are recoverable; structural/config/font and output-device initialization failures remain fatal. Real remaining typed loaders, content hot reload and ten-minute runtime churn remain incomplete.

- Added real AudioClip worker loading through AssetServer, shared PCM accounting, bounded decode construction, silent Pending/Failed requests and runtime voice leases/cap. Missing/invalid clips are recoverable; output-device creation stays on its owner thread.
- Added playback completion/cancellation and batched sample/nonzero/background counters, GamePlugin audio stats and inspector display. Actual native sound probes verify background nonzero source consumption and cached-failure silence in debug/release; no physical-speaker audibility claim. Texture/material loaders, Ogg cook support, hot reload and full P3 soak acceptance remain incomplete.

- Bounded development registry inventory by depth, enumerated entries, cumulative path bytes and aggregate sidecar input. Traversal now uses an explicit work list, avoiding the debug-build stack overflow exposed by a real depth-65 startup probe. Over-limit startup/new-meta report context; failed F9 registry refresh preserves the live scene and a repaired refresh succeeds. Existing per-sidecar/junction/identity guards remain.

- Static glTF import now selects the default/first scene, preserves an exact named affine hierarchy and shared primitive/image payloads, and skips unreferenced resources. Added transactional CPU node edits, explicit bake mode with inverse-transpose normals/reflected winding, bounded graph size and contextual unsupported/malformed checks.
- Renderer draws each graph instance from shared primitive buffers, with correct normal matrices and determinant-dependent culling. Native graph/bake, named authoring edit and deliberately wrong-normal comparison exercise actual incremental DX12 upload. High-level per-entity named poses, full materials/texture services, batching/cook/pack/watcher and original P3 soak acceptance remain incomplete.

- Bounded graph draw examination/staging before expansion, added validated AppConfig/renderer frame draw limits and reusable fallible draw/uniform scratch. Added post-render stats and once-per-pressure-episode diagnostics; GPU uniform growth remains usable near configured limits. A real repeated-graph probe checks bounded bytes, warm storage reuse, recovery and warning reset. This does not complete batching/culling or certify city performance.

- Added sparse independent runtime node poses over shared models, checked affine/name/source-index edits through GameContext/AssetView, explicit node-world queries, bounded resolved cache statistics and legacy fixed-update delegation exactly once.
- Scene v3 stores pose intent and reads v1/v2; strict staged reload validates poses before publication. Model replacement clears poses, same-asset identity enrichment preserves them, and visual edits do not move physics colliders. Static posing does not complete P6 skeletal animation or the remaining asset/world pipeline.

- Added shared glTF materials/images and UV0/UV1, optional texture/base factor, sampler wrapping/filtering, alpha cutout/blend/depth ordering, double-sided normals and emissive shading. PBR maps/factors are retained for later lighting; required unsupported extensions reject.
- Unified bootstrap/service uploads with unique image/sampler/material resources per model, accounted material-uniform payload writes and resource counters. TexturedMesh literals migrate to material and ModelVertex gains tex_coord_1. Cross-model caching, independent texture/material loaders, mips/compression and all remaining full P3 work remain open.

- Added standalone bounded PNG/JPEG TextureAsset and v1 MaterialAsset worker loaders with ID/root references, weak collision-checked CPU interning and shared CPU accounting. Direct image dependency uses the existing pinned PNG/JPEG build.
- Added cross-model weak GPU caches, concurrent partial-upload reuse/cancellation, per-server unique logical GPU accounting, explicit reused-byte acknowledgements and stable-frame accounting caches. Legacy zero-transfer no-call behavior remains unless a backend opts into reuse.
- Added low-level non-owning material overrides with checked model UV compatibility and checker fallback after release/incompatibility. TexturedMesh gains uv_sets and RenderItem gains material_override; normal Scene material integration and remaining full P3/P4-P8 work continue.


- Added normal Scene material references, strong asynchronous leases and independent whole-object overrides with cached model/UV compatibility and checker fallback. GameContext exposes committed material data/state and GamePlugin receives binding counters; visual material edits leave physics unchanged.
- Scene writer v4 stores material paths/IDs and reads v1-v3. F5 identity enrichment preserves poses/material intent; staged F9 rejects missing/incompatible materials before scene/registry publication. Rust source literals add two optional fields. Six focused CPU tests added; the prepared normal-runtime visual test remains NOT RUN until an idle desktop.


- Bounded built-in glTF document/selected-buffer reads and preflighted selected geometry/image output using the service's decoded-byte allowance. Model images now share the standalone bounded PNG/JPEG path, with header-time limits and one decode; unsupported higher-depth model images still reject.
- Added checked accessor ranges and strictly ordered/in-range sparse indices before iteration. Ten new CPU cases replace the old raw RGB conversion check with encoded-image coverage; ten headless debug/release CLI probes pass, including rejection of a tiny header declaring about 1 GB of pixels before upload. Native/visual acceptance remains pending an idle desktop.


- Added bounded worker-generated full RGBA8 mip chains, linear-light sRGB filtering, linear-data filtering and odd/narrow area coverage. Color and alpha remain independent for opaque/emissive compatibility. TextureData literals add an explicit mip list; CPU sharing/accounting includes both lower variants.
- Shared GPU textures now upload every level incrementally with exact byte/reuse accounting. Five CPU cases, six local Rust gates, ten real worker probes and both headless DX12 level-readback/cancellation/zero-write reuse tests pass. Windowed visual acceptance, BC compression/fallback/container cooking and full later engine work remain incomplete.


- Added a bounded DDS/DX10 RGBA8/BC4/BC5/BC7 parser and worker RGBA fallback, including material leaves and header color-space defaults. Added optional pinned native cook encoder with complete supplemental upstream notices; runtime-only selection excludes the encoder.
- Added cook-texture/check-texture CLI, full mip encoding/padded block edges and complete-file no-clobber/force publication. Seven new CPU/publication tests, six Rust gates, 42 actual CLI checks and both BC-disabled headless DX12 fallback proofs pass. Compressed GPU transfers/capability policy and full later engine work remain required.


## Unreleased: modular building kit

- Added the public engine facade export load_scene_from_asset_root, preserving runtime validation for loose and packed scene documents. Existing scene/file APIs are unchanged.
- Added an original deterministic modular GLB building/pavement kit and engine-modular-kit walkthrough. Game-owned E action changes named door poses and matching collider hinges; reload discovers fresh handles by relationships.
- Extended optional headless resource diagnostics with bounded camera/resolution captures and actual draw/triangle counters; individual uncull reference and all-collider checks verify the kit. No asset/pack format changes or new external dependencies. Visible/owner acceptance remains separate.


## Unreleased: audio device policy foundation

- Ordinary application audio is Optional: a missing/failing device produces silent output and retries without stopping the game. AppConfig::with_audio_output selects validated Optional/Required/Disabled settings; retry interval defaults to two seconds and accepts100ms..60s. Required initial failure remains contextual/fatal; invalid settings fail before opening assets/windows/devices.
- Device enumeration/open/close/retry and default-route checks now run on one owned service worker. Stream callbacks signal a generation-local atomic and wake the worker. Driver operations remain non-preemptible; no hard startup/shutdown latency bound is claimed. Shutdown wakes/joins ownership; lost-device transient voices cancel rather than replay. Playback consumption/cancellation counters remain cumulative across recovery.
- Added AudioOutputPolicy/Settings/SettingsError, AudioDeviceState/Stats and AudioOutputInfo through the public facade. AudioStats adds device and skipped_no_output; struct-literal callers should use ..Default::default(). F3 reports device state, attempts/losses and silent skips.
- without_audio clears bindings/disables output. Existing without_audio().with_sound_effect(...) or with_footstep_sound_path(...) patterns reenable Optional output; explicit with_audio_output(Disabled) remains disabled when bindings are added. Registered clips still use the existing workers/handles/pack data. Legacy AudioSystem API remains available internally.
- Positional/bus/controlled voice/streaming/persisted-volume work and physical-device/listening acceptance remain pending; this device foundation does not complete spatial audio.


## Unreleased: controlled short-sound voices

- Added engine-neutral VoiceHandle controls for gain/pitch/loop/pause and stop/fade, explicit end reasons, and stale-handle safety. New SoundRequest/GameFeedback.sound_requests and GamePlugin::on_voice_started expose admission results; legacy named effects/footsteps remain supported.
- Default64-voice priority/oldest stealing, per-asset cooldown/instance limits, bounded sound history and retained PCM budgets replace the runtime's128 reject-only cap. Aliases share policy; conflicting/invalid policy settings fail early. Existing asset reloads preserve the PCM version of already-playing voices.
- The same persistent voice mixer drives device output or deterministic offline48kHz stereo rendering. Silent/starting services advance clocks and cancel old transients on recovery. Retirement defers PCM destruction outside callback rendering. No new dependency or audio/cook/pack format.
- Added voice limits/settings/errors, OfflineVoiceMixer and controlled-only diagnostics through the facade. Full spatial/bus/streaming/persistence and actual Windows device/listening acceptance remain open.


## Unreleased: bus mixing and spatial short sounds

- Added Master/Music/Sfx/Ambient/Ui/Voice levels with validated Voice-side music ducking, pure mix feedback/results and live stats. Settings remain in memory pending P4 persistence.
- Added camera-relative equal-power stereo panning and declared Linear/InverseSquare min/max distance falloff. Coherent spatial handle updates reject invalid values; normal footsteps use world positions.
- Generic EmitterRequest sources follow entity/ancestor transforms and offsets, retain voice/asset policies, and stop on despawn/generation change or scene replacement. Existing non-spatial short-sound behavior remains available.
- The same bounded production mixer handles device/offline/silent clocks. No source/cook/pack format or dependency changes. Streaming, complete public demonstration and hardware/listening acceptance remain open.


## Unreleased: bounded streaming transport stage

- Added worker-owned WAV/Ogg streaming readers, bounded native-stereo queues and typed buffering/underflow/error/progress/accounting state, superseding seeks, loop controls and joined cancellation. PCM reads perform no file/codec operations.
- File sources retain their open version across path replacement; Ogg pages/packets/comments/codebook expansion validate before codec allocations. Shared views retain compressed backing separately from bounded PCM; arbitrary-reader backing is explicitly untracked.
- Added original cooked footstep fixture and actual long-file debug/release proof tooling. No external package or audio/cook/pack format change. Managed voice/bus/spatial/scoped asset/device integration is the next required stage; this transport does not complete P6c streaming.


## Unreleased: managed streaming mixer/service stage

- StreamAsset prepares pinned metadata/known duration without full PCM; streamed sources now share controlled voice admission,48kHz interpolation, bus/spatial mixing, handles, seek/loop/pause/fade and silent/device lifecycle behavior.
- Added validated StreamLimits (default4 resident streams/768MiB conservative reservation), bounded retirement worker and diagnostics. Decoder ownership/reservations survive until actual joined cleanup; frame/PCM paths do not join. Source failures isolate and retain bounded error details.
- Extended actual WAV/Ogg service/recovery proof tooling and sample/budget/blocked-cleanup tests. Typed scoped AppConfig/GameFeedback loose/packed registration, identity/version leases and full game acceptance remain required next; this stage does not close full streaming/P6c.

- Added scoped StreamAsset worker loading and AppConfig named streaming WAV/Ogg bindings using existing SoundRequest/EmitterRequest/on_voice_started controls. Source-free Audio packs account full retained mappings; loose sources pin input versions through reload. Added register_stream_loader and provider-declared shared retention APIs. RuntimeUploader handles stream resources without GPU upload. Duplicate/empty sound names now fail startup validation. No data-format/dependency change; see migration/phase-6c.md and creating-a-game.md.

- Added sandbox --audio-lab public-facade demonstration with original streamed music, positional moving beacon/footsteps/pulses, playback/mix controls, ducking, priority stress and safe scene-reload ownership. Added reproducible original audio assets and test-only paced callback allocation/timing/resource measurement. Scoped proofs now exercise production RuntimeUploader; no new runtime API/dependency/data format. Window/device/listening acceptance remains pending.

- Added engine::playtest CPU movement scenario/record/replay API and sandbox --playtest fixture/record/replay commands with protected JSON outputs, SHA256/build/scenario identity, bounded parsing and numerical divergence/assertion reports. Live/headless paths share the existing fixed player step. Character/camera settings and stance/mode gain serde traits. Initial stage does not run game plugins/assets/rendering or complete G12/P8; see migration/phase-8-replay.md.

## Unreleased: stack-safe scene transform evaluation

- Replaced recursive parent traversal with iterative root-first world-matrix composition. Ordinary paths through16 nodes use inline scratch; deeper valid hierarchies use overflow storage rather than consuming call stack. Exact matrix multiplication order is retained, and unexpected stale/broken links or internal cycles return None. No public API/scene format/dependency change; full P4 hierarchy caching/depth policy remains later work.
- Reproduced the prior stack overflow with a legal12000-parent CPU scenario. Added small-stack, exact-order and broken-link regression coverage. Windowed P3 acceptance remains pending; test startup can request ordinary activation once and optionally wait for manual foreground selection without bypassing focus/image guards.
