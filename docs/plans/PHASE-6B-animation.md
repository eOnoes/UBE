# Character animation and visible avatars

## Clip-authored animation events

A glTF or GLB animation can carry its own event list in `extras.ube_markers`.
Both independently paced actors receive the same clip's cues on their own fixed
clock. A nonempty playback marker list replaces the asset's list. For a
synchronized speed blend, the dominant clip supplies cues and the higher-speed
clip wins a tie. The existing base, crossfade and joint-layer delivery rules apply.
The named public event is `GameEvent::AnimationMarker`.

Marked rigs use UBEM v5 to preserve each normalized phase as a 64-bit value.
Unmarked rigs keep v4. The importer checks marker names, order, uniqueness,
limits and clip duration. Both formats share the runtime pose decoder.
The [authoring guide](../UBE-GAME-BUILDER-GUIDE.md) includes the JSON field.

Both debug and release delivered the authored event through the game's public
callback from a source-free pack. Two actors playing the same two-second clip
at 1× and 2× emitted once each, seven to eight fixed ticks apart. Loose and packed
playback also agreed on exact cue times over a loop and a saved clock restore.
The importer rejected unordered, duplicate and invalid cues. A frozen 3,209-byte
UBEM v4 character from the earlier release cooker completed its original Reach
animation. Strict workspace lint and both full suites passed (982 tests each).
The integrated receipt and raw logs are under
`artifacts/phase-6b/clip-authoring-1795123195886`.

## Street character acceptance on the development PC

| Check | Result | Reproducible evidence |
| --- | --- | --- |
| Walk, run, attack and death | The game drives the player and NPC separately. Debug and release captured all four actions from real game windows. The offscreen action tests also checked completion and terminal poses using both original and packed assets. | `artifacts/phase-6b/street-native-actions-1795113309687/capture-hashes.json` and `street-actions-1795044459706-south-portraits-final` under the same phase directory |
| NPC locomotion | The actor followed its street waypoint for 5.396 m. Maximum planted-foot excursion across both feet, profiles and asset layouts was 3.19 cm horizontally and 2.28 cm vertically at 2.00 m/s. | `street-native-actions-1795113309687/navigation-ready/{debug,release}.log` |
| Wall collision and animation-driven travel | The extracted root and motor stopped together at 2.082 m against the wall. Clear-path travel reached 4.500 m. The raw animation control moved its joint while its body stayed still. | `native-root-motion-1795113800340/verified.json` |
| Camera, hand-held props and a second character | Native captures checked the obstructed owner's fade, the attached prop and independent visibility of a second worker in first and third person. | `native-subject-1795106385132/camera-final-receipt.json` |
| Playback state | The asset and runtime tests cover cubic quaternion sampling, independent skin palettes, queued fades, subtree masks, ordered track markers and a mid-fade restore in a new process. The spatial footstep test checks both event timing and offline audio output. | `artifacts/phase-7/integrated-memory-profile-1795113591377/workspace-{debug,release}-file-links.log` and `artifacts/phase-6b/footstep-checks-d178606c4f394350ab8e015014f6657b` |

Paths without an `artifacts/` prefix in this table are under `artifacts/phase-6b/`. Character-count performance on the proposed minimum PC is tracked separately in the [scale plan](PHASE-7-scale.md).

## Native camera visibility and capsule stability, 2026-11-19

A standalone Rust game using the public engine crate placed the selected character and a second character beside a camera-blocking wall. Both use the shipped worker rig. The selected character carries a joint-attached textured box. The comparison holds animation at an authored pose and captures actual windows in isolated Windows guests. Release used a source-free archive and debug used loose assets.

The initial captures exposed a five-tick vertical cycle on a flat box floor even with no movement input. The capsule moved between y=0.8985644 and 0.9179902 metres. Sampling only every twentieth tick missed the cycle. The shared capsule motor retains ground snapping for descent. It applies gravity normally during vertical-only movement. When a level static surface already supports the intended step, the motor suppresses both the downward part of the request and the redundant snap. This prevents a walking worker from entering the floor and losing its navigation path on a broad street. The [district checkpoint](../phase-5-checkpoint.md) records the native reproduction. The level-walk regression covers the specified travel distance, idle height, step descent and a fall after support removal. The recorded replay walked 4.499996 m in a 90-tick, 3 m/s replay on the flat floor in the integrated regression (target 4.5 m).

After the change the stationary capsule's native height range was 0.00000014 m across 270 sampled ticks in release and 269 in debug on a floor with an explicit static rigid body. In each build seven of the 16 screen-door samples showed the character and held item through the wall-obstructed view. For the 800 × 600 frame, three release pixels and four debug pixels differed from the independently composed reference by more than one RGB level. The next closest incorrect mask mismatched over 8,100 pixels. Removing the second character changed over 24,000 third-person pixels and 48,000 first-person pixels. Looking down with an intentionally visible positive control produced over 174,000 different pixels; opting into owner hiding reproduced the empty-owner reference. V cycled the actual window through top-down, first-person and back to third-person.

Local measurements, executable hashes and the comparison image are under `artifacts/phase-6b/native-subject-1795106385132/` in `camera-final-receipt.json` and `native-character-cameras.png`. The per-tick trace records a real stationary character. Independent window captures can differ at a small number of silhouette pixels between presentation times. The fixed-tick offscreen reference below uses exact pixel equality.


The street player and NPC should use the same rigged character asset, move independently, and blend from idle through walk and run at motor speed. The game controls actions such as attack and death. Both camera modes must work, with third person taking priority.

## Starting point

The engine asset server can stream an `Arc<AnimatedModel>` on a worker and upload its geometry, materials and joint weights over multiple frames. Instantiate a character from the resident model token, then apply that actor's pose. Each instance has its own palette. A rejected replacement preserves the visible actors. Clearing the server retires its template and dependent actors. The GPU test uses the same loader and uploader for loose GLB and a source-free UBEM pack, then compares each render with the direct character upload. A scene entity with an Animator selects this loader automatically. Ordinary play advances each bound actor during the fixed tick. DirectX 12 session checks compare exact state and rendered pixels after saving mid-transition and reopening in a fresh game host.

The playback API now supports per-actor clocks, synchronized speed blends, queued crossfades, a weighted joint-subtree layer and completion events. A fresh-process scene test checks a mid-fade restore. A full session test compares 60 subsequent ticks, interpolated hand transforms and completion events after restoring. The sample street worker has five authored clips on a four-part CC0 character. Each clip has rendered through the cooked asset path on DirectX 12. The street player and NPC now share that asset and receive separate fixed-step poses. Measured foot planting and footstep markers are covered below. Optional root motion now drives the same actor motor. The street now selects attack and death clips from gameplay actions.

The animation branch starts at `06f47e7`. The street example at that revision has working character motors, a physical door, a navigation goal and save support. Characters use box proxies. Static glTF loading already handles the selected scene, shared geometry, materials and node transforms. It rejects skins and animations. The renderer and model codec require new support for animated models. Phase 5 street changes are being verified on the gameplay branch.

The first animation change provides `engine_assets::animation::load_gltf_clips` for source files. A channel identifies its original document node and samples a translation, rotation or scale at a time in seconds. It uses the model loader's asset-root resolution, selected buffer loading, sparse accessor checks and byte budgets. The first fixture exercises embedded data, an external buffer and a GLB. This covers CPU clip import and sampling. Rendering a character requires the following work.

## Delivery sequence

The source rig importer now loads selected-scene geometry, skins and clips together through `engine_assets::rig::load_animated_gltf`. A game can sample independent poses and query a model-space joint palette for each mesh node. The loader supports up to 128 joints per skin, four weights per vertex, and meshes with omitted indices or normals. It checks skin bindings and preserves per-corner weights when generating flat normals.

Local compatibility checks applied the imported weights to the original vertices at eight times per clip. All five clips moved vertices on the CPU across [Rigged Simple](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/RiggedSimple), [Fox](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/Fox), and [Cesium Man](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/CesiumMan). The upstream files were used locally. The checked-in fixtures are original engine test assets. The same three assets now pass an optimized UBEM v4 cook and reload. All 16,308 indexed corners retained the same bind positions, joint indices and weights. At 25 times per clip, the largest source-to-cooked vertex position differences were 0.000178 model units for Rigged Simple, 0.007793 for Fox and 0.000079 for Cesium Man. Model units depend on the asset. A separate automated two-skin fixture loads from a release pack after its sources are removed and compares both palettes and all node transforms in debug and release. The renderer now binds a joint-weight vertex stream and independent actor palettes in the ordinary textured pass. It shares geometry between actors, transforms rigid attachments with their node, computes conservative animated bounds and reuses CPU pose staging. Offscreen DirectX 12 tests compare both actors against independently deformed reference meshes in three views and exercise rotated, non-uniformly scaled joints. A cooked Fox asset produced 40 distinct offscreen frames each for Survey, Walk and Run. Fixed-step playback, transitions, scene persistence, locomotion and street integration follow.

1. **Rig and mesh import.** Extend the selected-scene importer to preserve the mesh instance's skin, original node identities and intervening non-joint parents. Read inverse bind matrices, defaulting to identity where absent. Preserve each skin's local joint order and up to four joint indices and weights per vertex. Validate finite matrices and weights, index ranges, normalized sums and the 128-joint rendering limit. Keep rigid primitives and shared meshes usable. Include fixtures with nonidentity mesh transforms, multiple skins, normalized integer weights and a shared mesh on two instances.
2. **Cook and load.** Carry skeletons, skin weights, and clips through the model codec, dependency collection, budgets, cache revisions and packed assets. Sample clips at a configurable rate and record the duration and final sample. Bound the allocation before expanding duration by sample rate. Preserve authored step changes. Read older static cooked assets and reject malformed or unsupported data with a useful error. Compare loose and source-free packed results.
3. **Play and blend.** Add per-instance Animator state with looping and one-shot playback, speed, crossfades, a one-dimensional speed blend and joint masks. Sample local poses at the fixed step, interpolate render poses, and compose the existing model hierarchy. Give games stable clip references and commands through the public engine facade. Persist active clips, timing and transitions through the scene and save path. Keep root motion disabled by default. Optional extraction feeds the motor's requested velocity so collisions remain authoritative.
4. **Draw and attach props.** Upload a bounded joint-matrix palette per visible instance, with a skinned vertex shader and consistent normal handling. Preserve rigid rendering and batching. Resolve named joint attachments through the animated world transform and authored offset. Exercise first-person visibility and the existing third-person obstruction fade on the avatar.
5. **Events and street integration.** Deliver clip markers as animation events on the simulation clock, including loops and crossfades. Connect footstep markers to audio. Add a rigged CC0 or CC-BY character with recorded provenance and idle, walk, run, attack and death clips. Two characters sharing the asset must play different poses. Game code selects clips and gameplay consequences.

## Character-count measurement

A windowless DX12 benchmark draws workers sharing one model. Each worker advances an independent, speed-blended gait at 60 Hz and renders at half-step interpolation. Each row uses 30 warm-up frames and 120 measured frames in release. Times include animation sampling, pose submission, draw preparation, encoding and waiting for the GPU. Pixel readback and asset loading take place outside the timed frames.

| Visible workers | Skinned triangles | Sampling and interpolation p95 | Joint uploads per frame | Frame p95 before | Frame p95 after |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 5,240 | 0.009 ms | 3,136 B | 0.26 ms | 0.22 ms |
| 8 | 41,920 | 0.069 ms | 25,088 B | 0.70 ms | 0.57 ms |
| 32 | 167,680 | 0.248 ms | 100,352 B | 2.15 ms | 1.70 ms |
| 64 | 335,360 | 0.549 ms | 200,704 B | 4.55 ms | 2.76 ms |

The table uses the cooked pack at 1280×720 on a Ryzen 9 7900X and RTX 4080 SUPER with 127.14 GiB of system RAM visible to Windows. The larger street suite was running concurrently. The test renders the characters against a cleared background. A district with lighting, scenery, game logic and navigation has a different frame cost. The Ryzen 5 and 8 GB GPU minimum still needs its own run.

Each of the worker's four skins has identical ordered joints and inverse bind transforms. The renderer now shares a palette across those meshes, with a separate pose for each actor. Distinct joint order or inverse bind transforms keep independent palettes. Joint uploads for 64 workers fell from 802,816 to 200,704 bytes per frame and per-actor palette allocations fell from 32,768 to 8,192 bytes. Every tested crowd frame matched its pre-change capture byte for byte in debug with the pack and release with both asset formats.

Run `cargo test -p engine_render --release --features headless,stress --locked measure_visible_street_worker_crowds -- --ignored --nocapture` to repeat. Set `UBE_CROWD_ASSETS` to a prepared street pack to measure cooked assets, and `UBE_CROWD_REPORT` to a JSON file in an existing directory to save the measurements and RGBA captures.

## Acceptance

When a third-person camera is pushed toward the selected player, the runtime applies its resolved fade to the opted-in body mesh and joint-attached props. A windowless DirectX test compared every pixel of the obstructed view with opaque and hidden reference frames. The wall left seven of sixteen screen samples visible. A nearby animated NPC remained visible at every fade level. The recorded and replayed frames matched exactly in debug and release. The native window comparison is recorded above under “Native camera visibility and capsule stability.”

The street action regression drives real input and captures the resulting walk, run, attack, fall and terminal pose in the street. Holding attack completes one strike. A downed NPC clears its current route and ignores new navigation orders until recovery. In both profiles, loose GLBs and a source-free pack each reproduced two simultaneous mid-action poses and the later down pose after a cold load. The comparison uses the entire offscreen frame for each view.

Optional horizontal root motion passed the windowless DirectX game-host check in debug and release. It uses a real skinned worker with an authored two-metre stride, a rotated mesh below a capsule and a physical wall. The actor stopped at x = 2.0819 m, reproduced the same frame after cold load, and advanced 0.0333 m on the first tick after the wall was removed. The selected player could jump during the stride. The street uses in-place locomotion. The subsequent native-window fixture below verified extracted root motion against the wall in both profiles. The character-count results above cover offscreen drawing on the development PC.

The street now uses the worker model for both motors. The opt-in `foot_plant` integration test drives the real player on the level street, samples both ankle joints after each fixed tick, transforms them into world space and measures the largest separation within each complete sampled support interval. The test covers four speeds in debug and release on both original GLBs and a source-free cooked archive. The highest horizontal excursions across those runs were 1.82 cm at 2 m/s, 0.30 cm at 3 m/s, 0.61 cm at 4.05 m/s and 0.16 cm at 5.1 m/s. The largest vertical excursion was 2.85 cm. Slopes, stairs and turning remain outside this measurement.

- Import valid source rigs in glTF and GLB, compare representative cooked poses, and load the same street from a source-free pack. Verify that rejected rig assets cannot displace an already loaded working version.
- Compare reference positions against CPU and GPU skinning at bind pose, at key times, and between keys. Check non-uniform transforms and two differently posed instances of one mesh.
- Exercise blend speed, one-shot completion, joint masks, attachments, root motion against a wall and exactly-once footstep markers. Save mid-blend, restore in a fresh process, and compare state and a rendered frame.
- In both debug and release, drive the player in first and third person and let the NPC navigate the street. Record foot drift in metres over planted walk intervals against the motor's measured speed. Capture walk, run, attack and death in the game. Offscreen rendering and native presentation have separate results.

The target machine remains a Ryzen 5 with 32 GB RAM and an 8 GB GPU. Repeat the character-count benchmark on that configuration before establishing a minimum hardware rating. The independent district-scale performance milestone will cover the complete game workload.

The interchange reference for transform interpolation and skinning is the [Khronos glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html).

Fixed-step props can now query a named joint's animated world transform, apply a local grip offset and write the result to a scene entity. The runtime regression renders a held prop, isolates its pixels, saves and restores the binding through the game factory, then compares transforms and whole frames after ten more ticks. It exercises the shipping worker rig in debug and release.

Scene authors can also persist an `AttachToJoint` component on the prop. Native rendering, headless inspection and replay screenshots combine the same presented joint pose with the visible owner's transform and grip. A moving-owner test checks the composed matrix at one third of a tick against an independently sampled rig. A cold save/load test compares the whole frame. The recording and replay matched pixel for pixel in debug and release. Detaching the prop changed 322 pixels in each build.

Named track markers now cross loop boundaries, one-shots, queued fades and joint layers in fixed-step time order. A track admits up to 64 markers. A single actor step that would publish more than 256 hits fails before changing its clock. The windowless street regression saves during a walk, builds a fresh game host, restores that save and compares subsequent player foot contacts by name, tick, sub-tick offset and world position. It also checks one spatial sound request at each contact and renders the actual footstep sample through the offline mixer.

The integrated street test measures both ankles of a navigating NPC after the route becomes available. In debug and release, the actor walked 5.396 m toward its street waypoint at a median 2.00 m/s with both loose and packed assets. The same test covers four player speeds. The per-contact measurements are recorded in each profile log under the navigation-ready check.

The native root-motion fixture drives the public animation and character APIs through four scenes. It checks 146 fixed-tick poses, compares actual game-window pixels with an empty scene, and repeats each capture after the pose settles. In the raw-motion control the joint animated while the body stayed put. Extracted root motion moved the free body to 4.500 m. A wall stopped the body at 2.082 m, and the rendered character stayed aligned with it. Debug with loose source and release with only a packed asset file both passed. Evidence is in `artifacts/phase-6b/native-root-motion-1795113800340/verified.json`.
