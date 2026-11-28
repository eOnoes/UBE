# Phase 5: public gameplay, physics, actors and navigation

Status: the integrated street gameplay scenario is verified in both builds. The two high-refresh desktop captures remain open. See the [current evidence](../phase-5-checkpoint.md) for the 68-case run on `abe4d81` and its physical-display follow-up.

November 19 audit. Both native street profiles exercised F3 navigation, F5 workspace save, and F6/F7 cold restore. The fresh general desktop run passed 66 of 68 cases, with both high-refresh movement cases limited by the guest's 32 Hz capture. The room, stairs and sidewalk now load from the registered street prefab at `2e4c272`. Both profiles restored saves from the previous hard-coded layout. New native saves preserved the prefab across a separate-process restore. See the [current checkpoint](../phase-5-checkpoint.md).

The integrated all-feature build passed 978 Rust tests in each profile, with 135 ignored in each. The corridor test checked the camera's near-plane corners against real geometry. Other checks covered the hinge limits, a fast body hitting a five-centimetre wall, 50 separated motors and next-step event commands. In the cooked street, both profiles produced one trigger entry, one exit and one collected supply. The NPC reached its follow radius and then climbed the stairs to within the configured 0.15 m target. Closing the door changed its route. Each cold restore reproduced the full saved scene, session and game. All five replay screenshots matched. The exact results are in `artifacts/phase-5/street-prefab-1795114649881/integrated-final/gameplay-reconciliation.json`.

Historical reconciliation: source-bound release checks now prove all three street
asset variants (original/cooked-loose/packed), exact configured arrival, follow
standoff/stop, real closing-hinge rerouting, separate-process complete save/pixel
restore and600-tick scene/game replay with five exact frame matches per variant.
Debug verification is running; the canonical checkpoint owns its process/evidence.
The current direct E/proximity R controls do not yet meet camera-ray interaction
and HUD-prompt acceptance below. Older version1 follow saves also require explicit
compatibility/migration before the stronger rules are finalized. These are open
requirements, alongside native exit and final workspace gates, not accepted scope
reductions. Historical current-status paragraphs below retain their old scope.

Current continuation has a both-profile loose/primitive integrated street proof:
real hinge, crate pushing, trigger enter/exit, game-owned storage, other-room and
twelve-step NPC routes, and exact complete snapshot/pixel restoration in a separate
OS process. It exposed and corrected short-tread sampling that rejected routes the
native motor could walk. The full source-bound workspace matrix is still active;
the checkpoint owns exact evidence and its scope. Current route checks reach0.4m,
so configured0.15m Arrived, follow/closed-door rerouting, nondefault camera policy,
source-free cooked street, replay and native exit remain before Phase5 completion.
Historical remaining-camera/nav wording below is superseded by current receipts,
without removing those wider integrated acceptance obligations.

Current navigation runtime and bounded offscreen debug drawing are verified in
both profiles, with real50-agent steering, ordinary CPU replay, source/profile/
obstacle guards and public GPU cells/routes. The13-gate navigation-debug proof and
local receipt are in the checkpoint. Earlier milestone summaries below retain
historical scope; their pending-runtime wording is superseded by this status.
Complete-session navigation has a separate d980 same-process/primitive proof.
Actual hinged street/fresh-process/cooked integration, camera obstruction and
native phase exit remain required; P6b/P6a/P7/P8 are still mandatory afterward.

Verified implementation now includes context-first callbacks/commands, collision
layers/queries, primitive/cooked dynamics, bounded mesh workers and ownership,
resource-aware commands, body operations, fixed/hinge joints, next-tick collision/
trigger/contact-force events, NPC motors and selected-player input/camera/sprint/
posture/jump/respawn over one solver. Complete session format3 preserves selected
stable actor identity with explicit v1/v2 migration and invalid-candidate guards.
Both-profile offscreen saved-session/cold-owner and actual-camera/replay controls
pass, including loose/source-free packaged collision-only mesh preparation.

The canonical checkpoint owns exact commits, source/binary/evidence hashes and
scope. Current player proof has29 local gates and44 GPU invocations (21 distinct
cases/profile). Historical native collision-update presentation passes retain
their committed source scope; this is not a fresh full Phase5 native certificate.
Remaining: layered navigation, dynamic obstacles/agents, third-person obstruction
recovery/fade, integrated restored street and full native exit acceptance. Later
P6b/P6a/P7/P8 and the co-op gate remain required. The upgrade is already authorized;
the source brief's repeated approval pause is not an additional approval gate.

Static navigation source/grid/search now has a separately verified kernel:
immutable owned native geometry, layered0.25–0.5m standing cells, actual P2 walking
links, counted octile A*, checked smoothing and real wall/stair/sealed-room tests.
The complete graph also crosses a worker boundary in both profiles. Runtime
publication, regional updates, obstacles/agents and the public street flow remain
mandatory below;50 kernel path queries are not50 running agents.

The active continuation adds transactional region resampling (global connectivity
refresh), incremental paged searches and real single-thread build publication
guarded by owner/settings/geometry, including missing-source cancellation/join.
The checkpoint records the live verification owner and proof status. These core
contracts do not yet fulfill runtime obstacles, agent scheduling/persistent goals,
public gameplay/debug interfaces or the integrated closing-door street scenario.

Authored NavObstacle intent now has a protected persistent scene component and
an exact native-source overlay kernel. Game-owned doorway anchors/enable rules
avoid using continuously jittering dynamic hinges as navigation versions. Direct
kernel rerouting/scene and prefab restore controls are recorded in the checkpoint;
the ordinary gameplay owner still needs to schedule builds/agents and prove the
complete closing-door street flow. No phase exit is implied by this scoped slice.

Persistent profile/goal intent is now implemented with shared NavSettings,
protected scene5 codecs, explicit unique profile slots and bounded agent records.
Modern context setters author that intent. Refer to the checkpoint for the live
verification owner/proof status. Runtime scheduling/steering and integrated public
acceptance are still required; no derived mesh/path/job state belongs in saves.

The current continuation wires guarded builds, bounded search/admission, native
motor steering/separation/stall retry and next-tick events into ordinary callbacks.
Focused controls include50 actual native actors, closing logical blocker reroute,
source cleanup, selected-player/manual ownership,350-tick CPU file replay and
SceneData cold-owner goals. Exact matrix/commit status is in the checkpoint.
Grid/path extraction is implemented; GPU drawing, complete-session/asset-owner
controls and the actual hinged street/native presentation remain before Phase5 exit.

## Observable outcome and decisions

A game using only the public `engine` facade can push a crate, operate a hinged
door, receive one trigger enter/exit, steer an NPC through a multi-floor route,
re-route when a door closes, keep both cameras usable and save/reopen the complete
scenario. The third-person camera stays outside corridor walls. This is the exit
scenario for `examples/street`, rather than a collection of isolated algorithms.

Single-player first; both cameras with third-person priority. A visible animated
avatar remains P6b and takes priority over P6a. The eventual32GB RAM/8GB GPU/Ryzen5
target is recorded, not certified. Online co-op remains its separate decision
gate. Health, loot, factions, survival needs and NPC decisions stay game-owned.
Small authored breakables may use these services; building/terrain fracture is
outside the agreed scope.

## Historical authoritative starting point (Phase 5 entry)

- Engine district source milestone13ab1f9, with native-probe corrections committed
  ineb75dae and now fully accepted. The final P4 local checkpoint commit is in
  `artifacts/phase-4/exit-reconciliation/phase4-exit-postcommit.json`; copy that
  exact identity into the P5 checkpoint before editing implementation.
- `engine_runtime/src/game.rs`: the old player-snapshot hook, action-aware hook
  and resource-aware hook form an exactly-once compatibility chain. Save factories
  already stage independent plugins; that transactional boundary must remain.
- `resources.rs::GameContext` exposes player, actions, committed assets and the
  deterministic `SimulationTick`. It does not expose the requested gameplay
  physics, actors, navigation, deferred structural commands or event services.
- `gameplay_step.rs` is shared by native/GameHost/live replay. It currently
  synchronizes collision and moves the player before calling the game hook,
  then synchronizes game edits/respawn at completion. This is the actual old
  order; introducing the new order needs explicit compatibility acceptance.
- `engine_physics/src/lib.rs::PhysicsWorld` owns static colliders and one capsule
  controller. It owns Rapier sets/query support internally, but no general
  dynamics pipeline, public query/event API or multi-actor service is implemented.
- No public `CollisionLayers`, `HingeJoint`, `CharacterMotor`, `NavProvider` or
  `NavAgent` implementation was found in the source search. These need creation;
  existing static collision and a variable named `bodies` do not establish them.
- P4 provides registered components, stable IDs/references, prefab differences,
  staged resources, complete saves, startup settings and scene migrations. P3
  provides cooked mesh collision data. Reuse these mechanisms.

## Delivery sequence and acceptance

1. **Context, clock and deferred commands.** Introduce a mutable gameplay service
   context with validated scene/component access, action state, deterministic
   clock, typed asset requests, committed asset reads, HUD output and bounded structural commands.
   Spawn/despawn/prefab commands have correlation tickets and owned results;
   stale handles/invalid content reject contextually, never panic. Structural
   edits use the queue; component/transform access must not bypass validation.
   Physics/audio/actor/nav services are added when backed by real mechanisms;
   do not ship success-shaped stubs for unavailable services. Preserve the old
   hook chain for one phase. Rust cannot overload the existing `fixed_update`
   name with a new signature: use a transitional context-first hook such as
   `fixed_update_gameplay(&mut self, &mut GameplayContext)` and document the
   relationship to legacy `GameContext`. A modern plugin runs once, not once
   through each adapter. Verify order, exact-once commands, errors, event-handler
   commands, bounded queues, lifetime safety and unchanged legacy behavior.

2. **Layers and public queries.** Engine layers are World, Player, Npc, Prop,
   Trigger, Projectile and Debris, plus up to16named game layers. Every collider
   has membership/interactions; every query explicitly filters masks, excluded
   entities and sensors. Provide nearest/all ray hits, sphere/capsule casts and
   overlaps using plain engine types and stable identity. Define distance/normal,
   tie ordering, initial-overlap and invalid-input behavior. Compare known layouts,
   every filter option and missing/stale targets against actual Rapier queries.

3. **Dynamic bodies and joints.** Add validated Static/Dynamic/KinematicPosition
   descriptors, mass/density, damping, gravity scale, CCD, friction/restitution
   and sensor shape descriptors: box, sphere, capsule, cooked convex hull/trimesh.
   Keep Rapier types private. Reject unsupported body/shape/scale combinations
   before mutation; document dynamic trimesh and nonuniform primitive policies.
   Static/kinematic edits flow into physics, dynamic world poses flow back into
   representable parent-local transforms. Invalid/sheared parent conversions must
   preserve the usable state, not silently approximate or drop the body. Add
   interpolation and teleport handling. Hinge limits/motor and fixed joints use
   persistent references. Expose impulse/force/velocity/teleport/sleep/wake.
   Actual tests: falling/resting box, ten-box stack, hinge limits, CCD through a
   5cm wall, parented writeback and identical same-build/same-machine input runs.

4. **Events and lifecycle.** Deliver CollisionStarted/Ended and TriggerEntered/
   Exited on the next fixed step, including configured contact-force thresholds.
   Stable ordering and deleted-target semantics are explicit. A trigger crossing
   emits one enter and one exit, not repeated contact-frame notifications. Source
   reload, despawn, teleport, body-mode changes and failed edits must update
   collider/joint/event ownership without stale native handles or partial leaks.

5. **Actor motors.** Generalize P2 character behavior to generation-checked actors:
   player input and game/NavAgent requests supply velocity, jump and stance.
   Retain gravity, step/slope, feet/eye-height, ceilings and dirty-collider behavior.
   Support actor-to-actor collision and configurable dynamic-prop pushing. Modern
   gameplay gets a player actor handle; legacy PlayerSnapshot survives only in
   the documented adapter. Test50motors without overlap, NPC stair climbing,
   stale/reused handles, spawning/removal and all prior P2 trajectories.

6. **Navigation.** Implement the full initial layered2.5D provider contract:
   build/find_path/update_region/is_walkable. Use0.25–0.5m cells, several surfaces
   per column, static geometry sampling, radius inflation, height clearance,
   character step/slope limits and validated neighbor connectivity. A* uses an
   octile heuristic and clearance-aware smoothing. NavObstacle changes invalidate
   affected paths; bounded NavAgent updates steer motors with separation and
   repath timing. Build snapshots off-thread and reject stale geometry versions
   at owner-thread publication. Draw grid/paths for inspection. Verify a wall
   detour, stairs to another floor, explicit sealed-room failure, a closing-door
   re-route and50agents under an actual counted node/work budget.

7. **Camera collision.** Sphere-cast from the actor head to desired third-person
   position, with configurable margin (default0.2m), fast pull-in/slow recovery,
   near-plane safety and player-fade output. Collision filters exclude the actor
   and select relevant world/props. Test a grid of corridor positions, ceilings,
   corners, recovery timing, first/third-person switching and teleport/load reset.

8. **Integrated street and persistence.** Author curbs, stairs, two-room interior,
   hinged door, pushable crates, trigger and a registered game-owned container.
   Game code chooses NPC follow/interaction/loot rules through public queries,
   actors and navigation. Camera-ray interaction supplies the HUD prompt.
   Save while bodies, door, NPC and trigger have non-default state, reopen into a
   fresh process and compare the complete playable scenario. Run loose and
   source-free packaged assets, record/replay behavior and real graphics, and
   owner native checks in both build profiles.

## Fixed-step and transactional integration contracts

The full modern path consumes input, delivers ordered previous-step events,
updates the game, commits structural commands, synchronizes static/kinematic
geometry, prepares actor targets, steps the single dynamics pipeline, publishes
dynamic/actor state and queues next-step events. Then it completes the tick,
observes/replays and captures any requested immutable save. This reconciles the
brief's shorthand physics/motor ordering with kinematic targets needing to enter
the same Rapier step. Lock the exact ordering in integrated tests before adoption.
Keep the legacy P2 path compatible until the modern path passes its trajectories.

New authoritative state includes body pose/linear/angular velocity and sleep,
actor motor state, joint intent, nav target/obstacle state and any event/overlap
history required to prevent duplicate or lost trigger notifications after load.
Serialize stable intent, never Rapier handles, worker tickets or resource tokens.
Stage fresh body/actor/nav/resource ownership before P4's one publication point.
An invalid body/joint/navigation candidate preserves the active game, input,
physics and rendered frame. Bound worker output, queued commands/events and
geometry versions. Avoid promising rollback of arbitrary game-side effects.

Extend the explicit scene/session migration framework when new persisted fields
require a format change; retain v1–v5 inputs and the existing old-format game
payload example. Review *all* native output-schema assertions together before a
format bump, preserving intentional legacy input fixtures and other codec formats.

## Verification and first implementation boundary

After the final P4 native gate passes: record its final local commit and create
`phase-5-gameplay`. Start with the real context/clock/deferred-command vertical
slice and one public example. Update facade/migration/creating-a-game/checkpoint
documentation alongside it. Do not add navigation, actors or full dynamics merely
to populate context fields in that first slice; all remain mandatory later P5
work above. Existing Rapier is the starting dependency; any added dependency needs
the focused permissive-license/shipping review, not another engine dependency.

Run focused semantic tests and the existing local six-configuration fmt/check/
strict-Clippy/test/debug/release matrix at verified source boundaries. Preserve
native/headless shared execution, existing G12 assertions, scope/resource and
save-failure guarantees. At phase end run the full general native suite plus the
street scenario in both profiles, maintaining exact-source/binary evidence and
retaining failed attempts. Same-machine deterministic results do not certify
cross-machine networking, minimum-PC performance or a finished survival game.
P6–P8, broad third-party asset compatibility and the later co-op choice remain
required after this phase.


## Next collider boundary: cooked geometry ownership

Primitive geometry is implemented; its current matrix/proof status is recorded in
the Phase5 checkpoint. Mesh collision remains required by step3, not implied by
successful primitive tests. The asset pipeline already provides validated
StaticModel::collision_mesh with primitive-local triangle/convex data and a source
hash check; reuse it rather than introducing runtime hull generation or serializing
vertex arrays into scene components. The committed AssetView / SceneLeases path is
the existing resource-readiness and identity boundary.

The mesh slice must define persistent asset/primitive/type intent, transform it
through the model graph into collider space, and own prepared runtime geometry by
committed asset revision. A visual model must not be required just to own collision.
Pending, failed, stale or unsupported replacement geometry must preserve usable
committed state and report a real error; it must not silently replace collision
with bounds or remove it. Existing staged scene/reload and source-free pack paths
must include collision-only references. Dynamic concave triangle meshes must be
rejected explicitly; valid convex dynamic and static triangle-mesh paths must use
actual native geometry. Acceptance includes real rays/motor collision, dynamic
convex motion, graph/instance scale policy, asset readiness/reload/removal/cleanup,
scene/prefab/save/pack restoration and the public game path. This boundary adds no
placeholder API that reports successful unsupported physics.


Cooked native preparation is now verified separately from runtime integration.
See the latest checkpoint and its mesh-kernel proof for exact source/build scope.
It consumes validated cooked topology and authored graph transforms, supports
static/kinematic triangle geometry and real dynamic convex contact, and rejects
unsafe/unsupported candidates. It does not yet install mesh intent through the
public engine facade. Complete collision-only asset ownership/publication and
all mesh scene/save/pack/reload acceptance above before claiming mesh support.
Future caches must key by committed asset revision/selection/linear transform;
source_bytes is only shared input-buffer accounting, not total native allocation.


The first public packed mesh path is now verified: typed persistent references,
collision-only model ownership/readiness, live edit guards, native body/query
publication and exact complete saved-session restoration in a fresh GameHost.
See the checkpoint for source-bound counts and limits. Keep the remaining mesh
lifecycle, command/prefab, loose, replay, fresh-process, native-memory and native
presentation checks mandatory; this is not full mesh/P5 exit. Specifically cover
new geometry bounds during private source updates without reusing stale derived
bindings for intermediate validation.


Public offscreen supplements now verify basic rendered navigation and complete
version3 hot/cold owner save/load with failed-factory rollback, resumed goals and
zero model-asset drain. Exact scope/hashes are in the checkpoint. This does not
close cooked-collision/fresh-process, GPU grid/path drawing or hinged native street
acceptance; Phase5 remains ACTIVE.


Bounded navigation debug presentation now has both-profile public production GPU
and real depth/invalid-input/empty-input evidence, independently reviewed raw
pixels and unchanged scene/session state. Paths have line-budget priority; stale
sources hide old markers; F3 opt-in controls are implemented but not clicked in a
native window. This closes only the offscreen debug-presentation scope. The source-bound13-gate matrix has now passed; retain
actual hinged street/native general-suite/camera and wider Phase5 exit checks.


## Next slice contract: third-person obstruction

After the current navigation proof/commit, implement the existing step7 rather
than adding game rules. Reuse the real bounded PhysicsWorld sphere sweep and
stable EntityRef filter; World/Prop are default collision groups, sensors excluded
and the selected actor is explicitly excluded. A stale/missing selected actor may
not make the query accidentally hit its own capsule. Cast from the actor head to
the desired camera, including offset shoulders; handle initial overlap explicitly.

The safety volume must cover the actual near-plane corners at the current FOV,
near plane and viewport aspect, not just the eye point or a fixed16:9 assumption.
Use configurable radius/margin (default margin0.2m), immediate inward clamp and
bounded elapsed-time outward recovery. Recheck the final interpolated/native view
against current synchronized geometry; a cached distance alone is unsafe around
corners and moving props. Invalid/failed queries must report failure rather than
silently selecting an untested desired pose. Return bounded fade/obstruction output;
P6b applies it to a real avatar. Do not claim implemented avatar fading now.

Keep fixed authoritative gameplay/capture camera and presentation smoothing
explicit, as existing eye-height smoothing already does. Save/load and teleports
must reset stale obstruction history, and loaded snapshots must validate restored
settings. Any compatible new config fields require explicit default/migration
coverage for older session/settings payloads; any changed required format needs
proper migration. Rejected load leaves current camera/source state untouched.

Acceptance: actual corridor-position grid, ceilings/corners/shoulder offset,
initial overlap, camera-owner exclusion, sensors/layer filters, dynamic props,
finite invalid parameters, narrow/wide aspect near-corner clearance, immediate
pull-in and measured recovery at different update rates, first/third switching,
teleport/load reset, ordinary shared gameplay and deterministic replay/capture.
Then both-profile public production GPU views and complete restored-session
controls; native clicking remains deferred under the prior Escape stop. Preserve
all navigation/source/resource acceptance and finish normal required local gates.


Final camera review reproduced and corrected a wide-FOV tight-room head-volume
failure. Temporary near-plane retraction must preserve saved config/FOV, report
actual projection/fade, and retain gameplay/controls when no safe view is possible.
The combined camera/session run also exposed a real NoPath corner attachment bug:
a clear actor stood in a cell whose sampled center was blocked. Neighbor attachment
now uses counted inspections and real directional walk connections, with recorded
kernel/native-agent regressions. Close the issue only after the complete current
public saved-session, GPU, replay and full matrix pass; keep street/native/P6–P8
requirements. The checkpoint owns the exact verifier and evidence boundaries.
