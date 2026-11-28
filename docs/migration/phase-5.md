# Phase 5 migration: context-first gameplay

The current additive slice introduces `GameplayContext` while retaining the
existing resource-aware `GameContext` and legacy `GamePlugin` hooks. Keep an
existing game unchanged, or override:

```rust
fn fixed_update_gameplay(
    &mut self,
    context: &mut engine::GameplayContext<'_>,
) -> Option<engine::GameFeedback> {
    // Read action state, edit validated data and enqueue structural commands.
    Some(engine::GameFeedback::default())
}
```

Some selects the context-first path for that tick. The default None invokes the
old resource/action/player callback chain exactly once after the player motor.
Rust cannot overload the old `fixed_update` signature; the new hook makes the
transition explicit. The modern context sees the pre-motor player. Its clock
number/seed identify the logical fixed tick; elapsed is that tick's end time,
independent of presentation rate and wall time. Legacy player ordering is retained.

`spawn`, `despawn` and `instantiate` return runtime `CommandTicket`s. The scene
read during the callback is unchanged by queued structural work. Modern commands
commit before the player motor; their `GameEvent::CommandCompleted` outcomes arrive
on the next fixed step, before that step's update. Commands enqueued in an event
handler join the same bounded current-step queue. Hybrid legacy event handlers
commit after the legacy callback. Up to256requests are admitted per tick; excess
or exhausted identities return errors without admitting work. Execution rejects
bad content/stale targets through the correlated outcome. Each admitted request
is consumed once. A failed command does not roll back previously successful ones.

The context exposes a borrowed scene, committed asset reads, actions and validated
transform/model/component edits. `edit_component` clones one game component and
validates the edited value before replacement; it cannot roll back arbitrary
external side effects inside game Clone/edit code. Engine-owned fields retain
their dedicated setters and guards. `set_hud` supplies the current game's HUD.

Tickets, pending outcomes and HUD output belong to the active scene/session.
Successful debug scene reload or game-load publication clears them; rejected
loads retain the active services. Ticket identities cannot alias across that
reset. Persist game intent with stable `EntityRef`s and the game's explicit save
schema. Reconcile transient command state in the game factory/scene-replacement
hook; opaque tickets have no serialization API. The command sample uses this
ephemeral contract and has no game-save implementation. The existing persistence
sample continues to demonstrate complete saves.

Run the new public example with:

```powershell
cargo run -p engine-persistence --locked --offline -- --commands
```

E places a prefab building and R removes the last one after its completion event.
The existing default persistence mode and F6/F7 controls are unchanged. Full P5
dynamics/joints/events, multiple actor motors, navigation,
camera collision and the street/save scenario remain required by the phase plan.

## Collision profiles and read-only physics queries

`CollisionProfile { layers: CollisionLayers { member, collides_with }, sensor }`
belongs to each scene entity's collider. Absent profiles mean solid World/All,
preserving legacy scenes. Use `Scene::set_collision_profile`, or the context's
stable-reference setter, so edits dirty physics. Generic component mutation and
registration cannot bypass that guard. Profiles are builtin persistent component
records (`engine.collision_profile.v1`) in scene v5, prefab overrides and complete
scene snapshots. They add no separate file field or silent old-reader fallback;
older engines reject the unknown registered type. Codec replacement/removal also
notifies physics. Invalid masks/unknown profile fields reject before publication.

Seven reserved layers are World, Player, Npc, Prop, Trigger, Projectile and Debris.
`AppConfig::with_collision_layer(slot, name)` names one of16explicit game slots;
`context.collision_layer(name)` resolves reserved/custom names case-insensitively.
Names are bounded ASCII identifiers. Keep slot assignments stable across releases;
saved masks contain numeric intent, not the catalog. Replay settings fingerprint
the catalog and reject different mappings. The builtin character interacts as
Player/All using both sides' masks and never blocks on sensors. Trigger event
delivery and scene-backed actor motors still require subsequent P5 work.

`context.physics()` borrows a read-only view of the last synchronized collision
world. It exposes raycast/raycast_all, sphere/capsule shape_cast and overlap.
Queries during an event/update callback see its entry snapshot; mutations become
visible after publication/sync, including on the next tick. Hits carry EntityRef,
world-space point/normal and world-unit distance. Ray directions normalize safely;
solid rays starting inside report distance zero/zero normal. Capsule half-height
is the straight Y segment, with spherical caps; rotations use XYZW quaternions.
Sweeps translate to an endpoint without rotating, count initial overlap, and
report geometry on the target. Results sort by distance then persistent ID;
overlaps sort by persistent ID. The standalone player capsule has no scene entity
and is intentionally absent from these query results. Scene static/dynamic boxes, balls and capsules are query targets; static boxes
also retain their actual affine-derived convex geometry.

Each query takes membership mask, excluded stable entities and Exclude/Include/Only
sensor selection. Optional interaction groups additionally enforce bilateral
collision filtering; ordinary membership queries can inspect disabled sensors.
Input poses/extents must be finite and within scene bounds. Invalid/unsupported
geometry and explicit limits return Result errors. At most256exclusions,4096ray/
overlap hits and32768sweep candidates are accepted; overflow errors, not truncated
answers. Nearest-ray currently shares the all-hit bound. These are work/output
bounds, not frame-time or large-world precision guarantees. No raw Rapier handles
leak into game state. Body-backed targets are available through the dynamics services described below.
Physics events and impulse commands remain required.

## Dynamics working slice (focused proof; full phase remains incomplete)

RigidBody and BodyMotion are guarded builtin persistent scene-v5 components.
Use Scene::try_set_rigid_body/try_set_body_motion or the modern context's stable-
reference setters. The current real pipeline backs boxes, spheres and capsules with dynamic or
position-kinematic bodies; absent body intent retains legacy static geometry.
Static definitions may supply collider material properties. All Rapier handles
remain private. The runtime steps body dynamics before player movement, then
publishes pose and motion for interpolation, queries and immutable scene capture.
World gravity currently follows the validated character gravity setting.

Prefab preparation validates schema, numeric fields and required body/collider
relationships without assuming an instance transform. Spatial bounds and parent
constraints are checked on the final assembled world. The deferred path is private
to prefab normalization; ordinary Scene loads and live edits stay strict. Scaled
source bodies, body overrides, added nodes, updates and source-loss recovery retain
valid intent. An invalid final-world instance rejects before publication.

Moving bodies require a rigid/uniformly scaled parent world matrix, no world
shear and half-extents between 0.0001 and 10000. Ancestor/collider edits that break
these constraints reject. Mass/density is 0.0001..=1000000, damping 0..=1000,
gravity scale -100..=100, friction 0..=10 and restitution 0..=1. Motion must be finite,
linear speed bounded to 100000 and angular speed to 10000 per axis. Sleeping state
requires zero velocities; static motion is zero and position-kinematic bodies do
not sleep. The low-level solver accepts positive steps up to 100 ms; normal runtime
uses the existing fixed step. Body pose/motion publication preflights the entire requested hierarchy batch.
An invalid frame rejects all scene pose/motion writes in that batch and the solver
restores the last published body poses/motion. Contact warm-start caches and game
callback effects are not rewound; this does not promise whole-tick rollback.
Rejection warnings are emitted once per continuing rejection episode.

Scene::try_set_world_matrix is a validated world-to-local publication helper.
It rejects non-affine, non-finite, out-of-bounds or unrepresentable local matrices
before changing scene data. Ordinary publication does not mark a teleport.
Body motion persists through the existing component codec, rather than native
solver identities. Exact mid-flight scene reload and same-build replay are tested;
contact warm-start caches and a new game-save schema are not certified here.
The current checkpoint records full matrix/build verification and the
still-required joint/event/cooked-mesh/actor services.


## Rounded collider geometry

`ColliderShape` supplies Box { half_extents }, Sphere { radius } and
Capsule { radius, half_height }. Capsule half_height is the straight Y-axis
segment excluding its spherical caps; rotations follow the entity transform.
Use Scene::try_set_collider_shape or GameplayContext::set_collider_shape with a
stable EntityRef. Read Scene::collider_shape / has_collider for all geometry.
The legacy Scene::collider accessor intentionally returns only BoxCollider.
The legacy box setter also replaces/removes round geometry, subject to body
requirements. A live rigid body cannot lose its required collider.

Boxes retain the existing scene/prefab wire field. Round shapes use protected
persistent `engine.collider_shape.v1` records, including prefab capture, overrides,
source updates and scene reloads. Legacy box and registered shape records on the
same entity reject together before publication. Generic component mutations cannot
bypass geometry validation. Setters and component replacement/removal dirty physics;
unchanged intent does not. Old readers reject the unknown component explicitly.

Balls and capsules are actual Rapier primitives for simulation, queries and
character collision, rather than bounds approximations. Round world transforms
require finite positive uniform scale without shear/reflection. World position
and static half-extents are bounded to the scene limit (1000000); round half-
extents must also be at least0.0001. Moving-body half-extents retain their stricter
0.0001..=10000 bound. Invalid ancestor edits or a prospective body publication
batch reject before any scene writes. Prefab schema checks defer instance-space
constraints until the full world is assembled. Live source changes stage geometry
replacement before transform edits and validate the complete candidate.

Box derived-geometry checks now bound the resulting physical geometry instead of
rejecting a safe box solely because a composed axis exceeds the local scale cap.
Finite axis/determinant/extent and convex-topology guards remain. Local transform
limits remain unchanged. Spheres/capsules do not enable nonuniform ellipsoids.

The public primitive acceptance uses existing cube models as visual proxies; it
certifies rounded collision, real rendered motion, cold scene/motion restoration,
exact same-build replay and managed-resource cleanup. It does not introduce new
sphere/capsule art, certify arbitrary contact-rich save continuation, or provide
cooked mesh colliders. Convex/trimesh cooking, resource identity/readiness/reload,
joints, physics commands/events, actors/navigation/camera and the full street
scenario remain required Phase5 work.


## Cooked geometry preparation (internal integration foundation)

The physics crate can prepare actual native convex/triangle geometry from a
validated cooked model and MeshColliderSelection (source-index/name node plus
primitive ordinal and CookedMeshKind). Graph transforms and reflection winding
are applied explicitly. prepare validates world geometry/body policy; triangle
meshes reject Dynamic, while static affine and position-kinematic triangles are
supported. Convex preparation validates native positive finite mass/inertia.
Missing, stale or disabled cook data reject without bounds/hull fallback.

These types are not a new public engine facade scene-binding API. They neither
load/pin an asset revision nor install a collider into a game by themselves.
Scene geometry still has the existing box/sphere/capsule public contract until
mesh resource ownership/publication is integrated. ModelPose is visual state;
preparation currently uses the authored model graph. Keep the forthcoming asset,
reload, prefab/save/pack and actual public game acceptance as required work.


## First public cooked mesh path

ColliderShape::CookedMesh { source: MeshColliderReference } is now exported through
engine, with CookedMeshKind and MeshColliderSelection. Source references carry a
path/optional AssetId and select a primitive ordinal within an actual named or
source-index model node. A glTF root node often has no primitive: select the real
mesh node. The authored graph transform is applied; visual ModelPose changes do
not implicitly change collision. Use cooked data; missing/stale cooks reject
without a bounds replacement or runtime hull generator.

Author scene intent before startup, or use the resource-aware GameplayContext
setter for a committed/prepared asset. A new unknown live asset returns an error
and leaves the current shape intact; predeclare/load it through a resource stage.
Live raw Scene setters also require prepared geometry. Static triangle and dynamic
convex paths are covered by the packed public case. Dynamic triangle meshes reject.
Prepared runtime bindings are never serialized: loads resolve references again.
Collision-only references own model leases even without a scene render model.
These leases currently reuse model CPU/GPU residency; source preparation buffers
have a separate64MiB shared-cache cap. Native geometry/solver memory is not included
in that counter. The later native-preparation contract below adds separate
charged retained-data accounting; full memory/performance acceptance remains.

Saved-session coordination resolves candidate assets, rebuilds real collision and
validates the saved motor before one publication. Low-level asset-free snapshot
preparation cannot complete unresolved mesh scenes and returns an explicit error.
Prefab ID enrichment preserves the source baseline; live mesh-prefab placement
still needs resource-aware command preparation. The checkpoint preserves required
loose/reload/replay/fresh-process/native/budget work; this first packed path is not
a claim that the full mesh lifecycle or Phase5 is complete.

## Resource-aware prefab and collider commands

`GameplayContext::instantiate` now prepares model/material/pose/mesh dependencies
before publishing a prefab. `request_collider_shape(target, shape)` is the deferred
alternative to the immediate checked setter: it can request a previously unloaded
model resource and resolve its cooked collision data. The immediate setter keeps
its existing prepared-resource contract. This does not import arbitrary files or
fetch network URLs; resources belong to the configured root/metadata view and
mesh data must be cooked (pack or enabled development cooking).

Admission returns a runtime-only CommandTicket. Keep the working collider/world
until CommandCompleted reports success or error. Handle the new
`CommandOutcome::ColliderChanged { target }` case in exhaustive outcome matches.
Prefab success remains Spawned(root). `completed_tick` is the actual publication
boundary; delivery is the next logical tick, not necessarily the tick after the
request was admitted.

The256-request limit includes waiting work. Only one waiting resource attempt is
prepared at once; simple spawn/despawn commands can complete while it waits.
Resource completions therefore need not have admission order relative to those
simple commands. Re-resolve stable targets/parents at publication. Pending work is
rebased on the latest scene and retains working asset versions, so a later game
edit or reused entity slot cannot be overwritten by an old candidate. Invalid
resources, geometry or final hierarchy reject without publishing partial content.

Ordinary games continue ticking during private resource IO. Controlled record/
replay waits before advancing the next logical tick or consuming input until the
active resource attempt has loaded (or failed). This makes completion boundaries
reproducible without making worker completion time part of deterministic state.
Owner poll paths still perform bounded worker/upload progress.

Pending commands, tickets and private resource ownership are not saved game state.
A successful session replacement resets those services; rejected loads preserve
them. Reconstruct any game-owned pending intent explicitly in its save factory.
Native/GameHost/headless shutdown drops pending command ownership before clearing
asset owners. This slice retains the existing per-owner source-buffer budget;
it is not a total native-memory/frame-time certification. The checkpoint records
which integrated proofs have passed and what lifecycle coverage remains.

## Native mesh preparation reuse and retained-data accounting

Immutable selected mesh sources retain up to four native linear-transform
variants. Translation and moving-body rotation remain independent poses; static
rotation and exact scale changes may require another variant. Every preparation,
including a cache hit, still validates body policy, moving bounds and every
original vertex against world-coordinate limits. No approximate collision shape
or scale quantization is introduced.

Runtime mesh leases share a MeshPreparationBudget per binding owner, defaulting
to256MiB charged retained native data and4096 live shapes. Weak allocation records
track installed shapes after source-cache eviction without pinning their owners.
An evicted but still-live matching shape can be reused. Exhaustion returns a
contextual error before scene publication; existing geometry and queries remain.
The64MiB source-buffer budget remains separate.

These internal physics diagnostics are not new game-facade APIs or exact process
memory measurements. Triangle charges use upstream capacity/BVH estimates;
convex charges conservatively expand exposed buffers. Construction scratch/peak,
separate active/staged binding owners and frame-time limits remain uncertified.
Immediate checked geometry edits still build cache misses synchronously. Staged
resource preparation now uses the worker path below. Both-profile tests
prove repeated translation reuse, eviction/last-owner release, concurrent reuse,
coordinate/mode rejection and atomic preservation on budget failure.


## Cold preparation workers and immutable CPU revisions

Startup/live bindings, deferred collider/prefab commands, complete saved-session
loads and watched/developer scene reloads now wait for worker-prepared source and
native geometry. One lazy worker belongs to RuntimeAssets, with eight admitted
tickets and an eight-slot queue. Source selection/hash validation/copy and native
construction read an immutable ready CPU revision without cloning model buffers
on the game thread. The assets crate counts pinned old revisions after reload or
clear, deduplicates shared allocations and bounds distinct pins by its decoded
byte limit and4096 records. These are declared-data counters, not measured RSS.

Cached-only owner probes return pending for a missing or contended variant.
Cold misses use a separate builder lock so existing variants remain readable.
Warm ownership persists through publication, including more than four scales of
one source. Source keys include a monotonic process-local CPU revision; old jobs
cannot satisfy a newer revision with an unchanged graph. Rebase still uses the
latest live scene, and errors retain working content. Canceled tickets publish
nothing. Owner shutdown joins mesh workers before draining asset workers.

Ordinary gameplay can continue while preparation waits. Controlled replay gates
logical time/input while the current worker result is outstanding. The additional
worker stage can change command completion ticks versus older engine builds;
correlation and next-tick delivery remain. The current16-tick proof requires exact
phase/event sequences in both profiles and exact recorded/replayed images. Do
not persist worker tickets or process-local CPU revision IDs. Immediate checked
scene/gameplay setters retain synchronous validation; use deferred resource
commands for potentially cold large geometry. Large-worker frame impact, native
scratch/peak and aggregate active/staged owner memory remain uncertified.

Diagnostic log capture also probes the active ERROR-span path at begin, health
checks and finish. Retaining a subscriber object alone cannot certify coverage;
a lost path remains unhealthy for that session even if reinstalled. Fresh probe
nonces do not add fake ERROR events. Poison, missing/filtered/duplicate layers,
worker errors, bounded floods and in-flight formatting guards remain enforced.


## Mesh commands across saved-session replacement and partial uploads

Explicit GameHost acceptance now covers shutdown during a real partial GPU upload,
successful whole-session loading while that upload is private, and rejection of a
saved candidate while the original upload remains pending. The old scene document,
real collision queries and rendered PNG/RGBA remain usable; successful loads
restore the exact complete snapshot and produce no stale command publication or
receipt over64 continued ticks. Rejected loads retain the complete active snapshot
and let the original request publish once, with real queries against its new mesh.

Two additional cases hold an actual successful native result immediately before
normal delivery. Successful loads discard that late result; rejected loads retain
its original ticket and accept one completion after release. A cfg(test)-only
barrier changes delivery timing without replacing loaders, native construction,
GPU ownership, command publication or save coordination. It is released on unwind
so host teardown can join its worker. All five cases pass in debug and release,
alongside the existing worker tests. No production behavior or public API changed.

SaveHandle requests start at a fixed boundary: enqueue, advance a game tick, then
poll for the matching request event. Polling alone does not admit a queued request.
The proof retains raw complete snapshots, working documents, actual partial-upload
statistics and image bytes. These are32K-triangle lifecycle cases; they do not
certify arbitrary device faults, repeated large-mesh churn or all revision races.


## Loose cooked collision save restoration and replay

The public mesh example now accepts a source path while preserving its existing
packed default. A second fixture uses a separate loose root containing an actual
portable collision-only UBEM, ordinary visible GLB and prefab files. The offline
cook pack and original collision GLB are outside the configured runtime root.
No runtime cooking, new dependency or internal engine binding API is required.
A collision asset ID is preserved only because the original file is absent from
that root; do not create duplicate IDs when retaining both source and cooked files.

Both builds restore byte-equal complete snapshots and rendered images in the
same owner, a cold owner and an actual new OS process. The new process continues
one tick of body motion and callback queries with equal payload and pixels.
Independent60-tick loose replays retain real changing surface distances, game
state and exact recorded/replayed PNGs. The four packed mesh scenarios also pass
in each build after the fixture refactor. The child reader is bounded and its
PID/exit/log evidence retained. This adds acceptance, not production behavior or
public API. Live raw-source mutation/revision races and broader lifecycle/native
presentation requirements remain separate.

## Unchanged-graph CPU revision race acceptance

Both debug and release now exercise a changed CPU payload with the same asset
handle and reused graph metadata/layout token while an old completed native
result awaits delivery. A valid replacement must publish its new real query
geometry. A replacement missing required convex data must report its error and
preserve the working scene, resolved collider identity and old query geometry.
All four existing worker controls also pass in both profiles; cleanup verifies
zero retained charged-native/asset/CPU/job ownership. These lower-layer tests use
a custom loader and zero-upload backend, so they do not extend public GPU,
watcher or arbitrary-race acceptance. No production behavior or API changed.

## Repeated larger mesh ownership acceptance

One windowless production-GPU host now completes four replacement/rejection/
save-cancellation cycles in each build, alternating294,912/524,288 triangles.
Ordinary public collider requests install new real query geometry and restore
the original primitive. Missing convex data rejects while preserving working
content. Complete save loads cancel genuinely partial uploads without late
publication/receipts, restore exact snapshot bytes and preserve visible pixels.
Managed asset counters return to baseline and monitored native shape charges
return to zero after every round. The five prior lifecycle controls and six
worker/revision controls also pass in both profiles. Test-only budget observers
add no public API or production behavior. Process memory samples do not certify
exact allocator/scratch bounds, and this does not extend native presentation
acceptance. See the latest checkpoint and its source-bound proof.

## Public collision-command presentation example

`engine_persistence::mesh_commands` demonstrates one correlated deferred
collider request, game-owned pending/error/recovery HUD state and an explicit
return to the original primitive. Its CLI mode is `--mesh-commands`; optional
`--mesh-source` and `--mesh-node` select collision-only resources in a cooked
root. Both-profile production-GPU GameHost tests run the shipped game callbacks
and verify HUD model text, unchanged pending/rejected content, real query
distances, held-input behavior, valid retry and managed cleanup. The core engine
API/behavior is unchanged. Native HUD visual checks are queued separately;
neither these tests nor their scene captures prove native HUD pixels.

## Deferred body operations

`BodyCommand` and `BodyCommandError` are re-exported by the public facade.
`GameplayContext::request_body_command(target, command)` uses the existing
bounded session queue. Handle admission failure and correlate its later result
by ticket. `CommandOutcome::BodyChanged { target }` is a new variant: update
exhaustive matches. Callback query snapshots remain unchanged until commit.

Supported operations are world-space impulse/force (optional world-space point),
torque impulse/one-step torque, velocity, teleport, sleep and wake. Operations
other than teleport require Dynamic. Teleport also supports static colliders and
position-kinematic bodies, preserves world scale, checks world/local TRS and
marks affected interpolation history. Quaternion order is x/y/z/w. Resetting
velocity also clears accumulated force/torque; sleep clears both velocity and
those accumulators. Nonzero impulses/forces wake bodies; velocity explicitly
wakes. Force/torque lasts through the first solver step after commit, then clears.
Sustained forces belong in game state. Accumulators and queued commands are not
serialized; persisted body motion remains the existing authoritative schema.

Invalid numeric values reject before queue admission. Stale or unsupported
targets and unsafe native effects reject at commit. A targeted native body is
staged and actual mass/inertia-derived motion preflighted before transactional
scene publication; failed teleports/impulses retain working state. Force effects
are conservatively checked over the maximum100ms solver step. This does not
certify all future contacts, joints/events or a new complete game save schema.
See the current checkpoint for source-bound matrix and rendered replay evidence.

## Persistent fixed/hinge joints

The public facade exports `JointDefinition`, `JointFrame`, `JointKind`,
`HingeMotor`, `JointStatus`, `JointStats` and `MAX_PHYSICS_JOINTS`.
Joint definitions are protected persistent `engine.joint.v1` components on
separate entities. `Scene::try_set_joint` and `GameplayContext::set_joint` own
validated edits. Native status/stats reflect the current physics boundary.
Body endpoints use stable references, require explicit rigid bodies/colliders
and at least one Dynamic body. An unavailable endpoint suspends saved intent;
body destruction/slot reuse cannot retarget it. Removing intent drops the native
constraint. Native changes are ordered by persistent joint-owner identity.

Frames use body-local metres independent of visual scale, with x/y/z/w unit
quaternions. Hinge X is the free angular axis. Limits are radians within -PI..=PI;
force-based motors have bounded angle/velocity/gains/torque. Connected-body
contacts default off. Unsupported endpoint world shear rejects a live edit;
static cooked geometry's baked rotation is compensated internally.

Explicit Static rigid bodies now own fixed native bodies so joints/contact
policy can bind them. Implicit static colliders are unchanged. Fixed bodies are
excluded from moving-body counts and solver pose publication. A moving-body
index keeps solver pose and force iteration over moving bodies. Mode changes clear native
force/torque accumulators before reactivation.

Scene format v5 is retained: the existing registered-component wire stores joint
intent and old registries reject its unknown type. Runtime handles and solver
contact/constraint warm caches are not serialized. Live and registered component
edits enforce the4096 definition limit and notify physics, including removal.
Complete saved-session restoration preserves definitions, body motion, game
payload and pixels; the checkpoint records exact source/profile evidence. This
does not certify arbitrary cold-contact trajectories, cross-process joints,
contact-event delivery or native HUD presentation.


## Collision/trigger/contact-force history and session v2

The public facade exports PhysicsEvent/Kind/Pair/Config/State/Error and limits.
GameEvent gains Physics; exhaustive command destructures must handle or ignore
other events. Previous-step events arrive before game update, after receipts.
Deleted EntityRefs remain meaningful and sensors include static/kinematic pairs.
Force reports are opt-in through checked, staged context configuration.

SESSION_FORMAT_VERSION is 2; SessionState requires physics_events. Captures retain
actual pending events and overlaps. Strict v1 input migrates empty history and
encodes as v2; v1 with v2 fields and v2 missing/invalid history reject. Saved mesh
preparation preserves history when replacing provisional physics. Scene stays v5,
UBESAVE framing v1 and game-owned payloads retain their independent versions.
The native persistence probe expects session v2 without changing scene/game/framing
assertions. Historical certificates and artifact-only launchers keep old scope.

Pair/output capacity fails explicitly, retaining old history without rolling back
a completed dynamics step. No native handles or solver warm caches are saved.
The legacy player has no entity collider; general actor work remains required.
See the game-builder guide for units, ordering and queue-consumption obligations.


## Entity-backed NPC controller services (verified milestone)

ActorDefinition/ActorMotorState are protected engine.actor.v1/engine.actor_motor.v1
scene components. CharacterConfig and PlayerStance now originate in Scene to
share authoring/motor data without a dependency cycle; public physics/runtime
paths and serialized settings remain compatible. No new dependency or manifest.

The engine facade exports actor definitions, drive/error/status/stats, limits and
ActorMotorFrame. Context setters and request_actor_drive use the existing bounded
command ledger; ActorDriven is a new CommandOutcome variant. Update exhaustive
matches explicitly. Drives last one fixed step, with same-actor last-write wins.
Queries remain at entry, and receipts arrive next tick. Native status can suspend
retained incompatible intent. Source pose edits and actor-aware teleport resets
publish through checked atomic frames, preserving state on rejected tilted poses.

NPC body/motor data persists in Scene v5; saved-session version stays2 because
these use its existing registered-component payload. Input requests are transient.
A future authoritative player binding may require another explicit session
migration. The player adapter, complete actor/native street and later upgrade
requirements are not covered by the NPC milestone. Read the checkpoint/guide.

NPC final27-gate feature/profile matrix and chained raw-evidence review pass.
See the checkpoint for source-bound proof and the accepted local commit receipt;
the selected-player integration contract remains pending and is separate.


## Selected player and session v3 (verified milestone)

SessionState gains player_actor: Option<EntityRef>; set None in legacy struct
literals. Full snapshots write format3 and require the field explicitly (null or
stable reference). v1/v2 snapshots retain their original absence of this field;
typed migration preserves strict duplicate/presence/event-history checks. Existing
scene5/game payload formats are unchanged. The desktop save verifier now expects
current v3 output; old native passes retain their historical schema/source scope.

GameplayContext gains player_actor and request_player_actor. Match the new
CommandOutcome::PlayerSelected explicitly. Runtime input owns selected player
drives, with one solver step and the existing PlayerSnapshot read adapter.
PhysicsWorld selection/candidate APIs keep native handles private and expose
explicit failure for invalid or missing targets. The full29-gate matrix and independent raw state/image review pass. The checkpoint
owns source-bound proof, the accepted commit receipt and remaining navigation,
camera recovery and native-street work.


## Static navigation kernel (verified; runtime integration pending)

The new local engine_navigation package uses existing pinned dependencies only.
Physics exposes owned synchronized static-geometry snapshots; LayeredNavMesh
provides layered build, bounded find_path/is_walkable and native-checked smoothing.
No scene/session wire format changes. Geometry keys/graphs/paths are transient
native-owned data, never save payloads. The checked worker client returns an actual
mesh after dropping the source owner, but runtime publication and regional/agent
APIs remain pending; consult the checkpoint before targeting a gameplay service.

## Regional/search/worker navigation core (runtime integration pending)

NavBuildStats adds sampled_columns; NavSettings supports exact equality and
NavGeometryError adds Cancelled. Exhaustive matches must include NavError::Busy
and the new geometry error. NavWorkBudget optionally carries a NavCancelToken.
No new external dependencies or scene/session format changes are introduced.

NavProvider is implemented for LayeredNavMesh. update_region requires full
old/new changed-bounds coverage, resamples affected columns, recomputes all
connectivity and atomically adopts success. A failed update preserves the old
mesh/path identity. A no-change update retains identity and does no resampling.
NavSearch retains incremental state across shared frame budgets; find_path uses
that same algorithm synchronously. Its stats now include header/reconstruction/
reversal operations, so historical exact work counts should not be reused.

NavOwner/keys/tickets/paths/jobs are transient, never serialized. NavBuildWorker
must be polled against current state before gameplay access; poll_unavailable
handles missing authoritative collision source without inventing an empty key.
Owner reset hides/releases caches; cancellation/shutdown joins real threads.
This is a core service, not yet wired to Runtime or GameplayContext. Dynamic
obstacles, live-agent budgets/persistence/debug and the street flow remain pending.
See the checkpoint for current full-matrix verification and local commit status.

## Authored navigation obstacles (runtime integration pending)

NavObstacle/MAX_NAV_OBSTACLES are exported through engine. engine.nav_obstacle.v1
uses the existing protected persistent component codec in scene5; older scenes
without it remain unchanged. Live and registered writes validate data/budget/world
bounds; prefab normalized validation defers world projection until instantiation.
There is no save/session version change and no new dependency. Games choose the
doorway anchor, volume, collision layers and enabled state through the Scene setter.
It has no automatic physical-body or door-gameplay coupling.

Physics snapshots add with_scene_obstacles for a complete navigation-only overlay.
Capture keeps source limits and exact native shapes; logical cuboids compare by
values and never contribute floor samples. Old/new overlay bounds participate in
regional invalidation. Apply at the same committed step as native synchronization.
The runtime and GameplayContext do not yet schedule these sources/agents; do not
treat the direct-kernel door control as integrated street/session acceptance.

## Persistent navigation profile and agent intent (runtime steering pending)

NavSettings is now defined in engine_scene and reexported at its original
engine_navigation path. It adds serde with strict unknown-field rejection and
NavSettingsError/public validation. Kernel conversion retains NavError Invalid/
Limit behavior. Zero walk speed and insufficient connection reach reject before
surface work. No new external dependency or scene/session version is introduced.

engine.nav_world.v1 and engine.nav_agent.v1 use protected persistent codecs.
World profile slots are explicit0..3 with unique ownership, not entity IDs; agent
goals/configuration persist while all derived navigation state remains transient.
Four world profiles/256 intents are hard limits. Missing actor/profile intent can
remain saved for explicit runtime suspension. Actor admission requires the enabled
standing profile with exact character settings and speed within its walk speed.

engine exports NavSettings/NavSettingsError/NavWorldDefinition/NavAgent and the
limits. GameplayContext gains generation-checked authoring setters for world,
agent and obstacle intent. Runtime build/search/motor scheduling, events/debug,
replay and complete street/session acceptance remain required. The checkpoint
records current source-bound verification; authoring is not steering acceptance.

## Ordinary runtime navigation (CPU integration; wider acceptance pending)

engine_runtime adds the existing local engine_navigation dependency only. Its
GameplayServices owns transient meshes/jobs/paths and clears them on successful
reset. Saved profile/goal intent still uses scene5; no session version changes.
GameEvent gains Navigation {completed_tick,event}; exhaustive internal matches
must handle it. The unauthored physics-event fixture rejects unexpected events.
engine exports NavigationAgentStatus/ProfileStatus/Stats/Event, NAV_* limits and
ActorSnapshot. Context readers expose status/stats/native state and grid/path data.

An active NavAgent goal owns NPC drive; clear it before request_actor_drive.
Admission and commit reject conflicts. Selected player input remains owner.
Standing config/speed and bilateral layers must match; mask selects source groups.
NoPath can become Pending on scheduled retry. Missing owners suspend, not substitute.
Native snapshots return actual positions with0.0001m parent recomposition tolerance.

Focused proof includes ordinary callbacks/file replay,50 actual native actors and
SceneData cold-owner continuation. Extraction is not GPU drawing; cold SceneData
is not complete-session/factory/fresh-process acceptance. Check the checkpoint for
the live full-matrix owner, source-bound proof and remaining street/render/session
controls. Historical GPU/native proofs retain their prior source scope.


The public facade-only offscreen supplement verifies complete version3 hot/cold
SaveHandle/game-factory restores, exact saved bytes/pixels, rejected candidate
rollback, resumed native goals and zero model-asset counts at shutdown in both
profiles. No product schema change was needed. This is same-process/primitive
collision; cooked collision/fresh-process/hinged street/debug-line presentation
remain outside that proof. See the current checkpoint.


Earlier kernel/obstacle/intent sections describe their historical introduction;
the ordinary runtime section supersedes their pending-wiring wording. The current
live runtime consumes those records and drives real actors. The checkpoint owns
current source/verification boundaries; section titles are not acceptance proofs.

## Bounded navigation debug presentation

engine reexports DebugLine, MAX_DEBUG_LINES (65536), NavigationDebugOptions,
NavigationDebugStats and NavigationDebugGeometry. GameplayContext.navigation_debug
returns presentation-only current geometry or an explicit invalid-options error.
Cells and paths default OFF; profile=None selects all current profiles. Defaults
allow2048 cells/16384 lines with0.03m lift. Bounds are65536 cells/65536 lines,
profile0..3 and finite height0..1m. Zero line/cell budgets are valid and report
omitted counts. Paths take priority, then sampled plane cell edges. Cell markers
are not exact polygon tessellation or new physical collision. No saved schema,
clock/input, graph polling or navigation ownership changes occur in extraction.
Unsynchronized physics and changed source/profile/obstacle geometry hide old data.

Native F3 inspector now offers Navigation cells and NPC routes checkboxes. Shared
world lines use the existing geometry depth buffer, unlit alpha color and no depth
writes; the UI draws afterward. Normal renderer/capture APIs pass no lines.
Headless GameHost.capture_navigation_view takes the usual inspection camera and
NavigationDebugOptions, returning NavigationCapture {frame,debug}. Invalid values
reject explicitly; empty/zero drawing preserves pixels. Public both-profile
GPU/depth checks pass; native inspector clicking is NOT RUN. See checkpoint for
current source-bound CPU matrix and the precise acceptance scope.


## Camera obstruction working API (current verification in checkpoint)

CameraConfig adds collision:CameraCollisionConfig. Old serialized payloads missing
that field explicitly get defaults; unknown nested fields/invalid values reject.
Full Rust struct literals must add collision or use ..Default::default(). No new
session version is needed for this defaulted optional policy. Defaults use World/
Prop membership, radius0.15m, swept margin0.2m and0.35s outward recovery. Core mask
bits are validated against the stable23-bit layer catalog. The independent public
camera_obstruction module takes real PhysicsQueries plus CameraProbe and explicit
selected-actor exclusions. No Rapier handles are exposed.

GameplayContext.camera_obstruction/error return last-complete fixed-state data at
stable aspect1. Native actual-viewport data arrives through the defaulted
GamePlugin.on_camera_obstruction callback; don't use render timing for game rules
or saved/replay state. Fade is0opaque..1hidden; this phase does not apply it to an
avatar. Actual near_plane/projection_fallback identify temporary safe head views;
original config/mode stay saved and are revalidated/recomputed after load. Native
source/view failure suppresses3D and reports status while controls/UI keep running.
Headless capture rejects unavailable/unsynchronized third-person geometry; complete
a real boundary after a source edit. Native-window interaction remains unverified.


## Neighboring-cell endpoint recovery

Navigation keeps own-column preference, but a free continuous position can now
attach to a nearby valid node when its own sampled column is blocked. Candidate
columns/nodes and real directional walking consume the shared geometry budget;
exhaustion stays an explicit limit/Pending outcome, not a false NoPath. Horizontal
reach is max(endpoint_snap,cell_size); vertical tolerance stays endpoint_snap.
Source bounds, occupied capsules, one-way elevation and walls still reject through
real geometry. No saved schema or actor teleport is introduced. This fixes the
recorded doorway-corner stall; exact current matrix/session status is in checkpoint.

## Play a sound from a gameplay event

A game can call `ctx.play_sound(SoundRequest { .. })` from `on_game_event` or
`fixed_update_gameplay`. Use `ctx.play_emitter(request)` for a voice attached to an
entity. Construct an authored emitter with `EmitterRequest::from_scene` as usual.
Register the sound or stream name when configuring the game. For a silent
integration test that still loads assets, set the output policy to
`AudioOutputPolicy::Disabled` with `with_audio_output` and register the clip.
Its playback callback receives `VoiceError::Unavailable` once the clip is ready.

The two methods share up to `MAX_GAMEPLAY_COMMANDS` audio requests per fixed
tick. A full queue returns `CommandError::QueueFull` immediately. The audio
system processes accepted requests in call order after that tick’s scene
commands commit and before the returned feedback’s sounds. Removing an emitter
during the same tick can therefore return `VoiceError::Attachment`.

Use a game-assigned request ID to match the result in `on_voice_started`.
Admission returns the existing `VoiceHandle` or the original audio error.
A game can retain the handle to pause, adjust or stop its voice. The same path
runs when a game handles events in the modern context and still returns its
usual feedback from a legacy fixed update.
