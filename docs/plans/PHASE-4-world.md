# Phase 4: world model, prefabs and transactional saves

Final status (2026-11-17): VERIFIED. The general native gate is68/68PASS with
23unchanged retained cases and45new cases. Independent native review checks
1277files, command/source/binary lineage and workspace restoration; the final
reconciliation covers38requirements,87named CPU tests,36local gates, explicit
native save/load and authored district restart. See the canonical checkpoint and
`artifacts/phase-4/exit-reconciliation/phase4-exit-postcommit.json` for the final
local boundary. Full P5-P8/asset/game/co-op scope remains. Entries below are the
original requirements and historical status updates.

Latest verification (2026-11-17): owner-confirmed native release/debug save/load
passes at a8af1aaa, independently checked in `native-input-diagnostic`. Depot Row
now passes complete loose/source-free-pack live and separate-process restoration
with12building/12prop instances and independent authored edits. The frozen
`district-final-00b19e3655fe480193b3b1be94b59f83` receipt has36passing local gates,
6CPU/10actual public cases per profile,24independently decoded district records
and48matching district PNGs. Current core/runtime/manifest sources are unchanged;
earlier native/writer-kill proofs retain their exact baseline. Gaps A-D from the
exit audit have scoped evidence; final exit reconciliation remains required.
Older status entries below are historical. Full P5-P8 remains in scope.

Status: ACTIVE / IMPLEMENTATION AUTHORIZED. P3 locally verified at7dfea2c with requirement-scoped receipt artifacts/phase-3/phase-exit/acceptance.json, complete68 native wrappers and supplemental visible watcher pass. The hierarchy stack-overflow correction also passed. This document is the Step0 rebaseline requested by UBE-AGENT-PLAN.md; P4 itself is not complete. Eddie already authorized the full upgrade; the reference brief's repeated approval pause does not add a new permission requirement.

## Outcome and decisions

A game can add typed data without editing engine internals, construct/reparent/remove entity trees correctly, refer to saved entities across sessions, instantiate reusable prefab trees with overrides, and recover a valid save after an interrupted write. The engine provides mechanisms; inventory, factions, clocks, corpses and other survival rules remain game-owned.

- D1 confirmed: single-player first; co-op later. Persistent IDs and ordered commands must permit a future server authority, without implementing networking.
- D4 implementation default from the supplied recommendation: persist all selected persistent entities and their registered persistent components, plus explicit game and engine-session payloads. Ephemeral components require an explicit runtime-only policy. Corpse lifetime and other game rules are not engine policy; no state category is silently omitted.
- D7 implementation default: hand-rolled generational sparse sets, preserving the existing Entity facade and focused dependency policy. No second engine/ECS dependency is needed for this plan.
- Retain both cameras/third-person priority and eventual32GB RAM/8GB GPU/Ryzen5 target. Neither those choices nor current-host timings certify a minimum machine.

## Current code, and corrections to the older brief

| Area | Authoritative current state | Required change |
|---|---|---|
| crates/engine_scene/src/lib.rs | Node owns hierarchy/local transform/persistent identity; typed sparse data retains four EngineOwned descriptors/write guards. Cached worlds, monotonic persistent allocation/counter, lookup and saved references are implemented. | Carry these invariants into prefab expansion and complete world/game/session transactions; retain engine-owned guards and builtin serialization adapters. |
| Hierarchy | Child vectors/borrowed children/depth access, Local/World reparenting and staged child detaches, recursive removal and whole-subtree depth64 validation now exist. Legacy set_parent/despawn keep local transforms. | Integrate per-axis scale with the explicit unrepresentable/shear policy, then persistent identity/prefab expansion and complete saves. |
| Transforms | Positive XYZ scale with uniform helpers and legacy numeric migration. Keep-world supports nonuniform TRS and rejects sheared locals. Static boxes use cuboids or actual-corner convex geometry for affine worlds. | Preserve these semantics through stable identity/prefabs/saves; measure large-district cost later. |
| World evaluation | Independently cloned/thread-safe generation-checked cache; coalesced root-first updates at physics/extraction and on-demand reads.100000-entity counted tests and real hierarchy game/PNG replay pass. Deep invalid documents reject on128KiB stacks. | Keep these invariants through scale/identity/prefab/save changes; measure large-district sorting/cache costs in P7. |
| crates/engine_scene/src/persistence.rs | Unreleased scene5 carries registered records, canonical persistent IDs/counter and local hierarchy aliases. Legacy1..4/metadata-free early5 migrate deterministically. Fallible snapshots validate identity/codecs before writing; IO is not yet atomic. | Finish prefab provenance/version5 migrations and transactional world/game/session publication; ordinary scene persistence is not the full save-game phase. |
| Runtime/facade | AppConfig owns typed settings, plugin, scene, asset roots; staged F9 already validates model/material readiness. Player/controller, simulation seed/tick and input settings are outside Scene. | Extend staging to complete world/game/session state, with explicit safe game-state preparation. Preserve resources/readiness/input/interpolation contracts. |
| Tooling | Cook/pack/metadata/root bounds, public CPU/native/headless replay, screenshots and ERROR-log assertions exist. | Add prefab assets and save tooling through those mechanisms; use persistent IDs for full G12 component/reference assertions after identity exists. |

## Files and sequence

Each implementation slice rechecks the named current symbols/importers before editing, updates CHANGELOG/migration/examples, preserves all prior formats and runs required local gates. New file names below are proposed implementation homes; no production P4 code is created by this brief.

1. **Typed components and registry.** Add engine_scene/src/component.rs, query.rs and registry.rs; integrate Scene/Node, engine_runtime configuration/game hooks and engine facade exports. Component:'static+Send+Sync+Clone with stable TYPE_NAME. Per-type storage has dense values/entities and a generation-checked sparse index. Expose insert/get/get_mut/remove/has and1..4-type queries. Read queries borrow; mutable queries must enforce disjoint type access without unchecked aliasing. Prefer a safe lending-iterator/for_each interface for random-index mutable joins; reject duplicate mutable types before storage access. Drive by the smallest dense set, with operation counters proving linear traversal of100000 entities. Registry owns serializer/deserializer/validator and backend-independent inspection descriptors. Reject duplicate type names and unknown persistent types contextually; do not discard unknown state. Migrate model, collider, material and pose mechanisms coherently; existing convenience APIs remain wrappers and still update physics/assets/presentation dirtiness. Despawn removes every component.

2. **Hierarchy and world cache.** Extend Scene with explicit KeepTransform and despawn_recursive, iterative dirty propagation and cached world matrices. Recompute affected subtrees at fixed update/extraction boundaries; reads must not recursively walk ancestors. Keep local/keep world are distinct. Preserve exact affine world transforms when reparenting/detaching: non-uniform rotated parents may produce shear that cannot be represented by TRS. The implementation must either retain validated affine-local backing with explicit accessors or reject an unrepresentable edit before mutation; never silently approximate while claiming keep-world. Recursive removal must remain available even for such a tree. Reconcile legacy local_transform accessors explicitly before selecting backing. Default depth64, checked across moved subtree and candidate parents before publication; cycles/stale parents/deep documents return errors. Counted tests cover dirty-only updates, generation reuse, both keep modes, descendant removal and no orphans. Existing child vectors/borrowed access need refinement, not replacement for its own sake.

3. **Per-axis scale.** Change public Transform scale to[float;3], retain uniform convenience construction, accept legacy numeric scales during migration and validate each axis. Preserve quaternion conventions. Reuse existing renderer normal matrices/bounds; carry decomposed scale into static physics and warn/report any explicitly approximated sheared collision shape. Test rotated/non-uniform/sheared hierarchies, mirrors according to the chosen scene validation policy, collider bounds and legacy scenes. No claim of P6 lighting acceptance from stored normals alone.

4. **Persistent IDs and references.** Add identity.rs with PersistentId(u64), nonzero monotonic world-local allocation/counter persistence and find_persistent. Serialize IDs as canonical strings so future JS tools cannot round64-bit values. Allocation/collision/exhaustion are contextual errors, never wrap/reuse. EntityRef stores persistent intent plus optional generation-checked runtime resolution; serialization never writes a runtime slot. Missing targets resolve to None with bounded diagnostics. Legacy1..4 scenes receive deterministic IDs from validated file-local IDs during migration, with next counter checked. Prefab child IDs derive from instance identity plus stable internal node paths; separate their namespace from monotonic ordinary IDs, detect collisions, and reject inconsistent expansion rather than silently remap. Friendly renames/vector ordering must not casually redefine those paths. Test three sessions, deletion/reuse, missing links, cross-reference order and counter preservation. Keep asset IDs and entity IDs distinct.

5. **Prefab assets.** Add engine_assets/src/prefab.rs and integrate existing loader/payload/cook/check/pack/metadata paths, runtime staged binding and public instantiate APIs. A prefab has its own AssetId, registered component tree and stable local node keys; nested dependencies are bounded, cycle checked and use captured/root-aware asset resolution. Expansion is staged and preserves persistent child identity. Store instance reference/root transform/ID plus validated diffs (field override, added/removed child), not expanded copies pretending to be instances. Development reload updates unoverridden fields and preserves overrides; invalid/missing dependencies keep the working instance. Missing initial prefab produces explicit error plus a defined placeholder. Orphaned overrides are reported and preserved/rejected by a documented policy, never silently lost. Test instantiate/edit/save/load/reload, deletion/rename/cycle/collision, source-free pack and failed replacement. Use the modular door/tree as the sample mechanism, without moving its game rules into engine crates.

6. **Version5 migration and scene transactions.** Extend persistence.rs and add migration.rs with a bounded explicit version chain. Preserve1/2/3/4 fixtures and asset/material/pose semantics; reject future versions before mutation. Validate unique IDs/registered components/hierarchy/limits/references/prefab diffs as one candidate. Introduce fallible document conversion where game serializers can fail; propagate errors through scene save, CLI/replay observation and staged reload rather than panic. Keep plain scene documents separate from save-game envelopes. Update cooker recipe identities only where content/schema changed; preserve old pack readers and exact asset identities. F5/F9 continue to use explicit developer scene paths and protected staged reload semantics.

7. **User data and save/load manager.** Add engine_runtime/src/user_data.rs, save_runtime.rs and save_fs.rs, plus public facade/config/plugin APIs. AppConfig::with_identity(studio,game) resolves a validated per-game roaming user-data root containing saves/settings/logs. Validate bounded safe path segments/slot names and preserve unrelated files/reparse boundaries; tests use explicit isolated artifact roots, never the owner's real profile. Review existing Windows facilities versus a focused permissive helper before adding dependencies; no dependency is added by this plan. Save envelope includes version/game identity/version/time/playtime, length/checksum, version5 scene, game payload and coherent engine session state (player/controller/camera, seed/executed tick). Omit transient input edges, interpolation history, live device/voice tokens and other explicitly ephemeral runtime state.

   Save snapshots occur at a defined completed fixed boundary. Bound and validate the complete immutable snapshot before IO. GamePlugin save_state/load_state hooks cannot make arbitrary in-place mutation transactional: prepare a fresh candidate plugin/state through a typed clone/factory/two-phase adapter, validate its payload against the candidate scene, and publish it with scene/player/resource state only after all preparation succeeds. Reject unsupported transactional game loaders rather than mutate active state then hope rollback succeeds. Any failed stage leaves active world/game/session/leases unchanged. On commit reset interpolation, resolve references, rebuild physics/leases and run the documented scene-replacement hooks in order. Untrusted external side effects in arbitrary game code are not rollback guarantees.

   SaveFs isolates every IO step. Use a slot writer lock, create_new unique same-directory temporary files, complete writes, sync_all, staged/verified backup rotation and one same-volume atomic primary replacement. Preserve a valid primary until replacement and at least two recovery generations; do not assume delete+rename is atomic. The old brief's simple rotation needs failure modeling on Windows before implementation. Load primary/bak1/bak2 with independent envelope/length/checksum/schema validation and report the selected generation. Fault injection covers each open/write/flush/copy/rotation/replace/read/migration point, disk full, access denial and malformed files. Do not change filesystem permissions to make failures pass. Power-loss durability/network volumes are separate from the required local process-kill certificate. Cleanup only transaction-owned temporary paths; do not glob-delete unknown profile files.

8. **Settings and public demonstrations.** Persist bindings, camera/input sensitivity, window/render/UI settings and supported audio-bus volumes through the same atomic writer into settings.toml. Parse/validate candidates before applying; corrupt settings retain usable defaults/current state with a diagnostic. Hardware output handles/desktop access/security options are not persisted. Add a public-facade persistence example with a game-defined container-like component, cross-entity references, two prefab buildings/door overrides and coherent player state. Add tools/save_torture.py: seeded separate writer/reader processes, an initial valid save,50 kill points per build profile, and a verified recoverable generation after every kill. Extend headless G12 with persistent entity/component/reference assertions. Native save/reload and the final15–20minute packaged survival loop retain their own acceptance gates.

## Existing/free asset compatibility requirement (owner request, 2026-11-16)

Outcome: a game author can use common third-party environment, prop, material, audio and character assets through a documented direct-import or offline-conversion route, without rebuilding those assets by hand. This requirement spans the existing P4/P6/P7/P8 plan; it does not replace the current prefab/save work or claim universal marketplace compatibility. Define support by tested features and representative packs, not a percentage of an unmeasured asset ecosystem.

| Asset category | Delivery route and acceptance requirement | Phase ownership |
| --- | --- | --- |
| Static environments, buildings, props and modular kits | Prefer glTF 2.0 `.gltf`/`.glb`; retain hierarchy, materials, texture dependencies and reusable geometry. Document the supported subset/extensions. Exercise both external-file glTF and self-contained GLB. | Existing P3 foundation; P4 prefab instances; P8 import workflow |
| FBX, OBJ/MTL and Blender source assets | Provide a documented, repeatable offline conversion route to the supported glTF subset. Evaluate Blender conversion with real samples before promising an automated converter. Keep source files intact; record converter/version/options, warn about unsupported features, and reimport deterministically. These formats are not promised as native runtime loaders. | P8 authoring/import tooling; earlier manual recipe where it unblocks samples |
| Textures and materials | Existing PNG/JPEG path; common base-color, normal, metallic/roughness, occlusion, emissive, cutout and double-sided materials must be tested for actual appearance. Plan explicit channel packing, color-space and normal-map convention conversion; unsupported source image formats need an offline conversion recipe. Stored material fields alone do not certify rendered PBR support. | P6 lighting/material rendering; P8 conversion |
| Characters and animation | Test skeleton/skin, multiple animation clips, interpolation and playback using a real freely reusable rigged asset. Define supported morph/retarget/root-motion behavior separately; unsupported features must be reported. Current static imports do not establish character support. | P6 animation, with P8 conversion/reimport integration |
| Sounds, UI and fonts | Retain existing WAV/Ogg Vorbis and PNG/JPEG paths and supported font handling. Document supported encodings, sprite/atlas workflow and any required conversions. Do not describe image loading alone as a complete sprite or UI authoring system. | Existing asset foundation; P8 authoring documentation |
| Engine-specific packs | Extract/export portable art when source format and license permit. Unity/Unreal scenes, prefabs, shaders, scripts and gameplay logic do not become UBE features by importing a mesh. Record which art transfers and which behavior must be authored in UBE. | P8 compatibility guide |

Implementation constraints:

- Preserve source node keys separately from display names so prefab child IDs and overrides survive a friendly rename or reordered export. Reimport must stage replacement, preserve overrides and diagnose orphaned mappings before publishing a candidate.
- Make unit scale, up/forward axes, pivots, negative/mirrored transforms, UV sets and material-slot mappings explicit. Imported model-internal affine/mirrored transforms already differ from positive-XYZ Scene transforms; conversion must preserve geometry or report the required bake rather than silently corrupt placement.
- Keep graphics separate from gameplay setup. Offer explicit collider/LOD/material mapping and prefab authoring steps; do not invent usable building collision, navigation, doors or survival behavior merely because the model loaded.
- Report unsupported required glTF extensions and missing dependencies with actionable conversion guidance. Optional-feature fallback must be documented and visible in the import report; never label a visibly incomplete import fully compatible.
- Keep original asset URL, author, license text/identifier, attribution requirements and conversion provenance with imported content. Test redistribution permission before committing third-party samples or shipping them in a pack. Free price alone does not establish redistribution rights.
- Fit conversions and runtime assets to measured budgets: texture size/mips/compression, mesh instances/triangles, LOD and memory. Preserve existing decoder/root/allocation limits; do not raise them globally to make a large pack pass. The 32GB RAM/8GB GPU/Ryzen5 target remains a measurement goal.

Acceptance additions (NOT RUN until receipts exist):

- Select at least three independently authored, freely reusable sample sources covering a modular city/building kit, a textured realistic prop/material set and a rigged character with animation; Kenney is a candidate source, not a compatibility certificate. Keep tiny redistributable fixtures and source/license hashes; do not download entire libraries to the engine repository.
- For each supported sample, exercise import/conversion, actual rendered inspection, scene save/reload, reusable prefab placement where applicable, reimport with a controlled source change, cook/check/pack and source-free packaged loading. Add collider interaction and animated playback to the samples that require them. Record supported features, visual differences and remaining conversion steps.
- Include negative controls for a missing texture, an unsupported required extension and an invalid reimport; each must produce a useful diagnostic and preserve the working asset/instance. Character and full-PBR cases remain pending their P6 implementation rather than being waved through by static mesh tests.
- Publish an evidence-backed format/feature matrix and short import recipes in the existing game-author guide. The next implementation action remains the P4 prefab slice, carrying these source-identity and reimport requirements; later animation/lighting/tooling phases retain their own gates.

Reference basis: [Khronos glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html) describes the portable runtime format, hierarchy, materials, skins, animation and required-extension semantics. [Kenney support](https://kenney.nl/support) describes the CC0 licensing of its asset-page game assets; verify each selected download's included license when choosing fixtures.

## Scoped environment interaction (owner decision, 2026-11-16)

The owner asked about affecting/destroying the environment and chose to stay small for the first survival version. Target authored breakable doors, windows, barricades and selected props, using intact/damaged/destroyed states. Whole-building collapse, arbitrary runtime mesh fracture and terrain destruction are deferred; they are not requirements for this first version.

P4 prefab identities/diffs and transactional game-state saves must support stable per-instance state; health, damage thresholds, loot and faction consequences remain game-owned. P5 supplies safe runtime spawn/remove/model/collider mutation and navigation invalidation mechanisms; later presentation/performance work supplies bounded debris/effects as needed. Existing art can be reused, but damaged variants/collision shapes require explicit authoring rather than an automatic-destruction claim.

Acceptance to add with the owning gameplay slice: break one door or barricade through a game action, observe the changed model/collision and game-owned drop event, verify another instance remains intact, save/restart/load with the destroyed state preserved, and verify affected navigation updates when that service exists. Bound debris count/lifetime and measure the cost on the actual test PC. This decision does not mark any destruction system implemented or tested and does not replace the current prefab/save milestones.

## Verification and completion receipts

- Keep current default/cook/watch/churn/headless fmt/check/strict Clippy/test/debug/release matrix; run standalone feature-only public commands and strict license notices/dependency review for additions. No GitHub Actions, workflows, push, deployment or paid services.
- Component tests: insert/remove/stale generations, complete1..4 joins, disjoint writes, registered game round trip, duplicate/unknown type behavior and counted100000-entity queries.
- Hierarchy tests: dirty-only counted recomputation, keep-world including non-uniform/shear policy, stale handles, recursive removal, depth/cycle rejection and legacy numerical/render behavior. Do not treat the corrective stack-safety test as the whole hierarchy gate.
- Identity/prefab tests: three-session IDs/counters/references, deletion/missing resolution, instance overrides and reload, dependency failure/cycles, raw/cooked/packed forms and no accidental ID overwrite.
- Save tests: every SaveFs failure point preserves a valid generation and active-session state, malformed envelopes/future versions/migrations reject, staged game failure cannot partially commit, settings share atomic/fallback semantics, and100 total native kill/recovery runs succeed. Distinguish process-crash tests from power-cut durability.
- Re-run relevant real asset/framebuffer, ordinary/native/headless state/PNG/log, PCM and scene-file regressions. Record actual source/binary hashes and PASS/FAIL/NOT RUN. Native input/focus acceptance is not established by offscreen results.
- Required exit: custom game component persists; recursive building removal is clean; references survive sessions; prefab district overrides survive; all kill-save cases recover; legacy1..4 scenes load. Full P5–P8 and separate co-op choice remain after this phase; no minimum-hardware or finished-game claim follows from P4.

Next implementation action, only after P3 closes: create phase-4-world from the verified checkpoint; recheck Scene/ComponentRegistry importers and implement the typed sparse-set/borrowed-access slice with a separately reviewable contract. Any unresolved affine/loader/dependency detail above must become a concrete tested choice in its owning slice, not a silent requirement reduction.


Keyed addition implementation contract (current P4 slice): expose atomic batches through the public Scene API, using disjoint added/<key> paths with no ordinary counter allocation. Save full instance-authored data with parent links and retain removed-key tombstones to prevent reference aliasing. Base plus added members share node/depth/ID budgets; borrowed payloads validate before clone, including deleted payload schema. Preserve existing entity handles/runtime-only components and external ordinary children. Acceptance: three-session source rename/reorder/default edits, added reparent/removal/tombstones, batch rollback, live-ID/count/depth/aggregate/deep-JSON negatives, registered reference negatives, and real source-free packaged startup/game edit/remove/replay in both profiles. Live source merging/readiness is the next independent requirement, not implied by successful addition publication.


Live merge mechanism contract (current P4 slice): update every instance of one prepared AssetId in a staged clone, capturing current edits at the update boundary. Validate desired source+diff state through the existing loader, map surviving owned IDs to the same runtime handles, stage only changed parent edges, replace persistent/builtin values through existing guards, and preserve runtime-only data/ordinary attachments. Reject orphaned intent or implicit loss of external children. Stable removal ordering must not depend on hash iteration. Actual acceptance includes repeated default changes/equal pins, source add/remove/reparent, cleared model/material/pose/collider/components, partial-batch rollback, world-ID/outer-depth conflicts and public packaged gameplay/replay using a ready mesh. This completes the CPU merge mechanism only; the next runtime slice must integrate dedicated prefab payload/load dependency tracking, watch/version notifications and resource-ready publication rebased on the latest scene. Missing initial placeholders and all transactional-save requirements stay mandatory.


Prefab asset-service contract (current P4 slice): explicit schema registration before manual requests, automatic AppConfig schema registration, tracked bounded worker reads of every nested definition/metadata and selected surface metadata, immutable CPU payloads with content versions, conservative decoded admission and ordinary last-good replacement semantics. Normalize dependency paths before matching Windows notifications; source/captured/packed reads retain existing root/ID/kind/schema/size guards. Do not duplicate mesh decoding or call CPU payload readiness graphics readiness. Acceptance includes actual OS notification/repair, metadata-only version changes, decoded rejection, shared ID/path requests, immutable retained blueprints, source-free package serving and production GPU-host zero-allocation commits/reloads. The next required coordinator consumes these versions, prepares current-scene merges, waits for model/material/pose readiness and rebases fresh game edits before publishing. Working scene/leases must survive every rejected candidate; missing placeholders and full save transactions remain mandatory.


The watched publication coordinator must bind a registry view consistent with its chosen payload version, discard superseded candidates, and rebase current game edits at the final owner-thread boundary. The existing generic server promotes Ready resource replacements under shared handles; acceptance must include same-ID model/pose changes and show that a rejected prefab candidate retains compatible working resources as well as CPU scene data. This is an open integration/design constraint, not a completed certificate from the definition-service milestone.


Resource isolation prerequisite: scoped requests must share within a candidate but never replace resources owned by a working scope, even when AssetIds match. Retain old Ready data/backend ownership during zero-budget candidate uploads and pose/source rejection; test actual framebuffer equality and final resource cleanup. Watch events signal invalidation instead of mutating scoped payloads. Bind a captured registry view, reject cross-server/stale/exhausted requests, bound owner tracking and retain lightweight monitors after publication so old inventories are released. Scope construction does not freeze file bytes. The next coordinator must combine these scopes with prefab version leases, model/material/pose readiness and fresh-scene rebasing; definition readiness or isolated resource success alone does not establish automatic world publication.


Settings slice status (2026-11-17): typed settings/startup atomic restoration and explicit configuration save/apply are implemented with focused actual native-filesystem/offscreen proofs; all36frozen gates, explicit per-profile settings/live save proofs,100protocol/session writer kills and pinned dependency/license review PASS in artifacts/phase-4/settings-final; see docs/phase-4-checkpoint.md. This does not complete P4 or provide a live native settings menu. Full coordinator crash certificate and standalone public two-prefab persistence game remain mandatory.


Public persistence deliverable status (2026-11-17): examples/persistence and its authored building prefab now have focused real input/game/physics/worker/GPU save/load acceptance for loose and source-free packed roots, plus exact interaction record/replay. A feature-gated windowless owner reuses EngineApplication/coordinator instead of substituting private CPU preparation for publication. Full frozen milestone verification is running; see docs/phase-4-checkpoint.md. Native desktop save/load, full coordinator-driven IO-fault/kill acceptance and the phase-exit audit remain required.


Public persistence milestone frozen verification PASS in artifacts/phase-4/persistence-final (36gates, per-profile4CPU+3actual public example cases, loose/pack exact frames, shared save/session regressions and dependency/license review). Native desktop save/load, full coordinator-driven IO-fault/100kill certificate, generic G12 persistent entity/component/reference assertions and phase-exit audit remain required P4 gates; the public game example does not replace them.


Coordinator gate status (2026-11-17): the real public game/coordinator now passes488before/after native IO failures, partial/zero/corrupt and damaged/future controls and100owned writer kills with fresh game/physics/GPU recovery. Independent complete payload/PNG evidence and36frozen gates are in artifacts/phase-4/coordinator-final. This replaces the previously pending coordinator-specific certificate; the older storage/private-session certificate remains separate. Native desktop save/load, generic stable G12 entity/component/reference assertions and the full phase-exit audit remain required before P4 completion.


Generic G12 gate PASS at assertions-final: shared native/headless stable-ID entity, persistent component and reference assertions, bounded validated plans, failed/unreached reporting, existing trace wire preservation, explicit CPU/actual record/replay controls and36frozen gates plus complete save/recovery regressions. Native desktop save/load and phase-exit audit remain required before P4 completion.

Exit review (2026-11-17): `docs/PHASE-4-EXIT-AUDIT.md` and `artifacts/phase-4/phase-exit-audit/acceptance.json` revalidate the current source,16binaries,36gate receipts and3895linked hashes. P4 remains incomplete. Beyond the prepared/not-run native desktop check, the review identifies three requirements needing explicit completion/evidence: counted deletion complexity (current sibling/global prefab scans contradict the original O(subtree) gate), positive game-payload version conversion through the real coordinator, and a named complete-save district demonstration beyond the two-building sample. These are P4 gates, not silent deferrals into P5/P7. Full later-phase scope remains unchanged.

Counted deletion contract: implement indexed sibling unlinking and per-identity
prefab/deferred cleanup. Child slices remain borrowed; unlink/reparent uses a
deterministic last-sibling swap, with no insertion-order promise. This deliberate
API behavior is documented in `docs/migration/phase-4.md`. Count actual traversal,
unlink, component-store and membership operations under scaled unrelated sibling,
prefab and deferred populations. Qualify the original shorthand O(subtree): fixed
component-catalog traversal is local; per-node type-store visits, hash-table expected
costs, ordered-map logarithmic entry costs and arbitrary game/authored-data drop
work are explicit. No whole-world/provenance scan is allowed. Preserve partial
anchor rejection, source/addition/missing/restore identities and failed-edit
atomicity. Focused CPU tests and strict full-feature Clippy pass; the full frozen
matrix/resource/save regressions remain required before a verified milestone.

Counted-removal milestone verification PASS: `artifacts/phase-4/removal-reviewed`
contains36passing matrix gates, both profiles' five actual counted/index-lifetime
cases, complete public/G12/resource/settings/live/session/storage regressions,
488coordinator IO faults,100coordinator writer kills plus the separate100storage
kills, dependency/license review and3871linked evidence hashes. Source and16binary
guards match; all owned jobs are terminal. This closes the counted locality gap
under the explicit contract above. Positive game-payload migration, named district
save/restart/load, native desktop acceptance and final exit review remain open.

Positive payload-migration contract: add a public versioned sample plugin/factory
that reads the existing demo's actual version1 counter payload and a version2
inventory-object payload, converts explicitly and validates scene references,
door intent, supply conservation and completed clock before returning a fresh
current plugin. Current writes use version2; the legacy sample remains available
as the real old producer. Verify three fresh production GameHost instances:
legacy save, migrated publication/current re-save, current-schema cold load.
Compare complete normalized snapshots at matching ticks, inspect actual framed
primary/two backups and real GPU frames, and retain state/pixels/held input/files
on malformed legacy, invalid legacy/current domain and unsupported future loads.
Assert intended error reasons. Request dispatch/re-save uses completed fixed
boundaries; the extra re-save tick may advance physics. This is not an OS restart,
native desktop or final district certificate. Focused acceptance passes; frozen
matrix/regressions/evidence review remain required before closing this gate.

Positive game-payload milestone verification PASS in `artifacts/phase-4/migration-final`:
36matrix gates,6CPU+8integrated public cases/profile, independent complete migration
payload/envelope/GPU/error review, prior removal/G12/settings/resource/save/coordinator
and storage regressions, dependency/license review and3959linked hashes. Source and
16binaries match. This closes the positive conversion gate; native desktop and named
district save/restart/load plus final exit reconciliation remain required. Eddie's
requested `.exe` native-test launcher is prepared and linked; owner execution/receipt
is a separate pending gate, not implied by build success.
