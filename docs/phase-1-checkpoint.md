# Phase 1 acceptance checkpoint

Implementation complete and locally verified, 2026-11-14. Owner acceptance is not recorded. The full engine upgrade remains ACTIVE; this closes only the crash-safety milestone.

Base: 8f651b3effca69d426998ec1d97240e4ba9659c9. Verified implementation: a95159acc5312ef824f492d37bfcda18a568b99d. Branch: phase-1-crash-fixes. The final documentation commit is recorded separately in artifacts/phase-1/acceptance-receipt.json to avoid a self-referential commit hash. No source changed after the acceptance builds.

## Delivered behavior

- Dynamic instance buffers/bind groups grow within GPU limits. Runtime models cache successes and failures, warn once on a failed request and omit unavailable draws. Required startup asset errors remain fatal. No game process crash is hidden.
- HUD and inspector use one atlas context, and texture set/free changes are consumed even when presentation is skipped. Three inspector toggles plus minimize/restore retain identical HUD pixels in each profile.
- Scene replacement keeps the application callback, invokes on_scene_replaced and supports empty scenes. The sandbox composes animation from fresh transforms, preserving reloaded root translation/scale even with reused numeric handles.
- Local transforms, mutation APIs and serialized colliders share validation. Derived hierarchy transforms/shape extents are checked before entering Rapier. Rejected try_* mutations leave previous state unchanged; legacy spawn substitutes identity and warns.
- GPU callbacks latch/report errors; runtime upload validation failures are recoverable; texture size errors include asset/device context. Intentional device destruction is ignored; real device failure stops cleanly rather than promising automatic recovery.
- CCW/backface geometry culling; hold-right-mouse look; left primary-use without capture; OS repeat filtering; inspector blocks gameplay actions.

## Evidence and local gates

Artifacts are local ignored files under artifacts/phase-1. Earlier failed runs remain intact and are not acceptance evidence.

All six gates PASS in final-rust-recheck/results.json: fmt --check; workspace/all-target cargo check; strict all-target Clippy; workspace tests; debug build; release build. Locked/offline mode used. 85 regular Rust tests pass, zero fail; one hardware-dependent test remains ignored by the ordinary suite and is explicitly executed separately below.

Native acceptance: final-reload-native/results.json, 38/38 checks PASS. Each child process closed cleanly; scripts ran sequentially. A previous complete 38-check pass is retained as final-native/results.json; the final rerun adds the root-transform regression.

| Native check | Debug | Release |
| --- | --- | --- |
| render_smoke | PASS | PASS |
| input_smoke | PASS | PASS |
| camera_smoke | PASS | PASS |
| movement_smoke | PASS | PASS |
| collision_smoke | PASS | PASS |
| audio_smoke | PASS | PASS |
| debug_smoke | PASS | PASS |
| gallery_smoke | PASS | PASS |
| scene_smoke | PASS | PASS |
| startup_failure_smoke | PASS | PASS |
| hud_toggle_smoke | PASS | PASS |
| action_smoke | PASS | PASS |
| mutation:spawn | PASS | PASS |
| mutation:swap-model | PASS | PASS |
| mutation:missing-model | PASS | PASS |
| mutation:churn | PASS | PASS |
| mutation:invalid-input | PASS | PASS |
| mutation:reload | PASS | PASS |
| mutation:oversized-texture | PASS | PASS |

Additional evidence:
- PASS: explicit ignored DX12 test uncaptured_validation_error_is_reported_without_a_panic, final-device-validation.log. Injects a real backend validation error and checks reporting without panic.
- PASS: oversized startup texture rejected contextually, expected exit 1 without panic, task-5-native/debug-startup.log and release-startup.log. Runtime oversized requests are in the final matrix.
- PASS: visual inspection of final release inspector capture: coherent textured cube faces and readable inspector, no missing surfaces. HUD crop mean difference after toggles/minimize is 0.0 in each profile.
- Before-fix failures: before-mutation contains original debug UI panic and release instance/model-registry assertion/key failures. Original audit evidence remains in ../UBE-audit/validation and deliverables/VALIDATION.json.
- NOT RUN: destructive driver disconnect/reset or genuine hardware device-loss injection. No automatic GPU recovery claim.
- NOT RUN: GitHub Actions, remote CI, pushes, public deployment, target-minimum hardware acceptance. No model loaded for this work.

## Reference measurement

Latest final-reload-benchmark/results.json: 119.966 aggregate FPS; 119.949 minimum complete-interval FPS; 8.336 ms weighted average; 8.890 ms worst recorded frame over 360 frames and 3.001 seconds. Release, Windows 11, NVIDIA RTX 4080 SUPER / DX12, exact 1280x720 client, AutoVsync, three-second warmup, three complete one-second intervals. Two textured cubes, one uploaded model, three static colliders, idle first-person character, inspector hidden, 60 Hz demo animation. This is a small reference-scene frame-loop measurement, not GPU timings, a city benchmark, uncapped throughput or a minimum-hardware guarantee. Full machine/method/executable SHA256 are in the artifact.

## Dependencies and licenses

No new external Rust package was added. engine_physics now directly uses the already-resolved tracing package (MIT). Other pinned dependencies stay unchanged. The public consumer is another workspace example. Test tooling uses Pillow 13 in the isolated venv (HPND family license), with supported range >=12.1,<14; system Python packages were not replaced. Tinted BoxTextured fixture retains CC BY 4.0 source attribution in assets/models/BoxTexturedTinted.SOURCE.md. Existing MIT engine, IBM Plex OFL and model attribution remain. Notices are regenerated against the final lockfile; see the receipt for its actual result.

## Public API migration

Use Scene::try_spawn, try_set_local_transform and Transform::try_with_scale for external/generated data; handle contextual errors. Legacy setters remain compatible but their fallback/rejection behavior is explicit. GamePlugin::on_scene_replaced is optional and must reacquire scene handles; identity is not persistent across replacement even when numbers match. Scene callbacks are retained and must not cache stale handles/transforms. Internal renderer upload functions now return Result. Runtime failed paths are cached for the session; replacing the same file does not hot-reload it yet.

## Carried limitations and next step

Actor-preserving collider sync, render/player interpolation, curb/stair settings, genuine eye-height separation, generic actions/HUD and DPI support belong to Phase 2. Full scene replacement currently rebuilds physics and resets actor movement state. Asset resolution is synchronous; budgeted async assets/eviction/hot reload are Phase 3. Scene save remains a debug scene operation, without transactional full-game persistence (Phase 4). Third-person avatar animation and camera obstruction remain P5/P6b, prioritized over optional effects. Maximum input bounds do not imply district precision.

Next: docs/plans/PHASE-2-feel.md, beginning with interpolation after this milestone commit. Single-player first/co-op later; both cameras/third-person priority; 32 GB RAM, 8 GB GPU and Ryzen 5 class is the target to measure. Co-op is not part of initial shipping acceptance.
