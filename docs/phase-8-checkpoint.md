# Phase 8 acceptance checkpoint

The [tools plan](plans/PHASE-8-tools.md) calls for three end-to-end demonstrations. Their latest verified results come from different engine revisions. Each evidence path below is relative to the integrated checkout.

## Current phase-exit demonstrations

The three software demonstrations in the original plan have passed on the integrated engine. The latest development-PC district timings passed at 720p and 1080p. The physical minimum-PC measurement remains open.

- An independent release game created district [0, 0] from an empty world, placed its first prefab, undid and redid the edit, and published it. Separate loose and packed launches reproduced the redone scene byte for byte. The packed launch had no loose source. The district anchor was 2 and the prefab anchor was 3. Evidence is in `artifacts/phase-8/first-district-integrated-1795118746725/windows/verified.json`.
- The 15-minute Depot Row survival recording and replay reached all 54,000 fixed ticks. They matched seven scene assertions, the recorded trace and all four screenshot files. A deliberately wrong scene expectation failed at tick 3. Changing the recording identity was rejected before the first tick.
- The portable package passed on clean accelerated and software-rendered Windows guests. The accelerated run changed the actual window size, fullscreen state, presentation policy and bindings across launches. The software run exercised silent saving, recovery of audio, graphics-startup failure and subsequent relaunch. Each retained the expected user data after removal. A new anti-aliasing row had moved the display test to the wrong menu item. The corrected driver anchors its selection at the first visible setting before choosing the display mode.

The diagnostics tests launched a disposable child that panicked and checked its
build information, backtrace and final 200 log lines. A separate test checked
the rolling log limit and independent log slots for simultaneous games. Both
passed in debug and release in the workspace logs under
`artifacts/phase-6b/clip-authoring-1795123195886/workspace`.

The consolidated receipt is `artifacts/phase-8/consumer-integration-1795113570024/phase-8-exit-evidence.json`. The earlier results below retain their original test scope.

## Create and reopen a district

The inspector at `5dc6b42` created a new district beside existing cells, placed a prefab, undid and redid the placement, moved it one metre and published it. Fresh processes reopened the loose world and the packed world with the loose source moved away. Picking returned the same prefab member, a physics ray hit its collider at 1.5 m, and the neighboring cell retained its original identity. Both debug and release passed. The keys, editor and renderer were real. This run used the offscreen game host. It started from a populated catalog.

Evidence: `artifacts/phase-8/district-create-1795085754867/verified.json`. The inspector regression is `inspector_creates_new_district_and_reopens_content` in `crates/engine_runtime/src/headless_game/inspector_tests/district.rs`. The separate native street check in `artifacts/phase-5/native-street-1795099279207` exercised the overlay and scene save. The separate native empty-catalog verification below now covers that workflow.

## Replay a survival session

The corrected movement build at `83a912c` recorded and replayed 54,000 fixed ticks of Depot Row, equivalent to 15 minutes at 60 Hz. It saved at tick 27,360, restored generation 1, checked seven named scene assertions and reproduced all four screenshot images. Record and replay reported the same trace SHA-256 and zero error events. Deliberately incorrect expectations have separate failure records.

Evidence: `artifacts/phase-4/persistence-demo-9b2acd65cc88db62aa63f07e90d331d5/{record,replay,broken,wrong-boundary}.json`. This measures game simulation and replay determinism. Use the [district performance checkpoint](plans/PHASE-7-scale.md) for wall-clock frame times.

## Run a packaged game on clean Windows

The portable Depot Row build at `fa787a6` found its adjacent asset pack on a clean Windows install, rendered 204 triangles and restored generation 1 in a new process, including the first-person camera, the open door and one carried supply. Separate runs exercised the Microsoft software renderer with the audio service stopped and checked that uninstall preserved settings, logs and saves. Supply Room independently built against the public engine and ran its own executable and packed game content on clean Windows.

Evidence under `artifacts/phase-8/`:

- `package-1795087217082/verified.json` identifies the package file hashes, graphics adapter and restored state.
- `depot-audio-1795089948360/verified.json` records silent operation, audio recovery and retained user files.
- `depot-settings-1795090902585/verified/guest`, `display-1795091366911/guest/guest`, `bindings-1795091880870/verified/guest` and `graphics-1795092818897/verified/guest` contain the individual settings, display, input and graphics runs.
- `game-consumer-1795098359179/verified-game.json` records both clean Supply Room runs, HUD region hashes captured before and after collection, and the shipped file hashes.

Full phase sign-off remains open pending reconciliation with current integrated engine output. Minimum-spec hardware and physical display and controller checks are tracked separately.

## Empty-world and prefab import follow-up

The external first-district fixture is in `artifacts/phase-8/first-district-native-1795110694906`. Its independent Cargo project resolves offline against the public engine. The native Windows check passed using the release executable. Starting with no cells, the inspector created grid [0, 0], placed a crate, undid and redid it, then published the district. A new process loaded the loose district. Another loaded the pack after the test moved the loose source aside. The redone and both reopened scene documents are identical, preserving district root 2 and prefab root 3. See `windows/verified.json`, `windows/asset-tool.log` and the per-step saved scenes and screenshots.

The release asset tool at this revision reproduced a separate import failure. Rebuilding a missing sidecar assigned an existing valid prefab a new ID. Package validation then rejected the mismatched file. The before-command outputs are in the same fixture directory. The corrected release tool preserved prefab ID `7db2a5ba3f05b2f3abe2ff85f17d5df3` from the same source, rebuilt both sidecars, packed the assets and passed `check-pack`. The original source file hashes remained identical. The clean-checkout asset suite passed 215 library tests, 10 additional tests and a compile-time documentation test. Strict Clippy passed. The source, package and command receipts are in `import-clean-retry/` in the fixture directory. Integrated local commits are `6b3a40c` for prefab identity recovery and `c041d02` for the fresh-checkout test directories.

## Independent game and survival replay recheck

The fresh Supply Room project built from the public guide, opened its packaged assets on a clean Windows guest, collected a supply and reproduced the earlier HUD pixels before and after collection. Its executable, dependency and asset hashes are in `artifacts/phase-8/consumer-integration-1795113570024/verified.json`. The current Depot Row integration also passed its 54,000-tick release replay. Compare `record.json` and `replay.json` under `artifacts/phase-4/persistence-demo-384e81e97fd76aba74bcb1a208d82c77`.

The refreshed Depot Row release package also passed a clean software-rendered Windows run. The test stopped the guest audio service, saved and restored with silent audio, restarted the service, and observed a gameplay footstep after output recovered. It then exercised the graphics-startup failure dialog, recovered with the same profile on relaunch, and verified the retained settings, logs and saves after portable removal. The combined check exposed an outdated expectation in the test driver, which tried to save silently again after it had already reopened audio. The corrected driver checks the actual audio state on graphics relaunch. Evidence is in `artifacts/phase-8/consumer-integration-1795113570024/software-recovery-fixed/guest`.

## Portable Integrated Street and player diagnostics

The original street package saved and reopened the character, camera and NPC
waypoint in a clean Windows guest, but left its profile log directory empty.
Integrated Street and Depot Row now use the same public opt-in logging setup.
It preserves console output, writes rolling files in the game profile and
installs the existing Rust panic hook when file logging is available.

The corrected street ZIP was unpacked and launched twice from a read-only game
directory in a separate Windows guest. The game found its adjacent asset pack,
rendered both characters, accepted movement and camera controls, exported its
street prefab and cold-restored generation 1 before saving generation 2. Both
launches left their console output in the player's current and previous logs.
A damaged pack produced a failure identifying the pack in the console and game
log. A further clean guest with an unavailable log file still played, saved,
and restored the valid game using console diagnostics.

The local archive is `artifacts/phase-8/street-portable-1795128286156/UBE-Integrated-Street.zip`.
Its eight file contents were checked against the extracted archive. SHA-256
`c9c2a64225d6da5e9ed44619cbd7a56e4fd209cb80a190f7aa44c231482ae352`.
`native-verified.json` beside the ZIP records the saved state and screenshot
hashes. The refreshed Depot Row package also passed the software-rendered
Windows check, including silent saving, audio recovery, the graphics failure
notice and relaunch. Its prior saves and settings survived both the failure
and portable removal. See `depot-clean/guest` and `depot-steps.json`.

The Windows regression test now launches the real street executable with an
invalid adjacent pack and an isolated profile. It verifies the persisted failure
and console fallback. Both full suites passed 983 tests with 138 opt-in tests
listed per profile. Formatting and strict all-target, all-feature Clippy passed.
The final workspace results are in `final-gates.json` beside the archive.

## Street controls at native window sizes

The previous portable game's 300-point HUD panel clipped the end of several
control hints. The renderer now measures visible title and line text with the
active font. A panel can grow within its column up to 560 logical points.
Narrow and compact layouts retain their clipping and overflow behavior.

The street uses the active input map for its hints and interaction prompts.
Its F2 menu restores saved settings on launch. The first native remapping run
found that changing the HUD alone left the shipped game using default bindings
and 100% UI scale. The corrected executable loaded the saved Q interact and F8
save bindings at 150%. The old F6 key produced no save in that profile.
F8 saved generation 1, and a second process restored it and saved generation 2.
Default controls completed the same sequence with F6.

Windows captures at 640 × 360, 800 × 600 and 1280 × 720 show all four control
rows under both profiles. Within each scale the foreground glyphs for the four
rows matched pixel-for-pixel across the three captures. At 640 × 360 and 150%
the lower status rows collapse to the overflow indicator. The two native HUD
regressions also passed in each build, including scale changes, timed notices,
inspector toggling and resize. Both complete suites passed 985 tests with 138
opt-in cases listed. Formatting and strict all-target, all-feature Clippy passed.

The current street archive and verification receipts are under
`artifacts/phase-8/readable-street-1795129095791/final`. The archive SHA-256 is
`8fd0a2b5ab2a5e17bad67263a4241fff20816ee67d202a3aee5f2372d3840898`.
`verified-street.json` identifies the six game-window captures and both save
round trips. `native-hud/results` contains the four native engine checks.
Physical monitor transitions, controller input, listening and minimum-hardware
performance remain separate checks.


## Linking game objects in the inspector

The registered component editor now accepts persistent entity references. In a
standalone game, a component on object 1 started with an empty destination. A
click on object 2 staged its ID in the field while object 1 remained selected.
Confirm and save recorded 2, undo restored an empty destination and redo
restored 2. A separate process in each profile first saved its original blank
component and then loaded the authored scene. The assigned, redone and restored
scene files matched byte for byte. All four processes ran in the private Windows
guest. The two textured boxes represented a trigger and a door.

The scene test also retained an unresolved persistent ID across serialization
after the original object was removed. Choosing an absent target or using an
outdated field value failed. The graphics tests exercised an invalid typed ID,
picking, Unicode text, undo and workspace reload in both builds. The first
graphics fixture opened the fields of the only modeled object, which had no
registered component. Giving the owner its own model made the intended selection
explicit. Earlier failed outputs remain in the evidence folder.

The game source, exact build inputs, both profiles’ screenshots and saved scene
files are under `artifacts/phase-8/inspector-entity-reference-1795138038488`
in the integrated checkout. See `tested-owner-native.json` and
`windows/verified.json`. Asset reference picking remains open.


The implementation is `78f847d`, integrated at `b9a77c7`. On the merged
tree, formatting, all-target/all-feature checking, strict lint, and ordinary
debug and release builds passed. The full workspace passed 993 tests in each
profile, with 140 opt-in cases listed. Both offscreen editor checks per profile
also passed when explicitly selected. The general 68-case desktop run recorded
under Phase 5 belongs to the preceding gameplay-audio integration.
The integrated gate receipts are in `integrated/gates.json` under the
entity-reference evidence directory above.


## Registered asset selection

The field editor now lists paths from the active asset registry and passes the
chosen ID through the game component's codec before installation. The field
compare-and-set and undo/redo use the same registry lookup. The new scene
regression covers rejected values, stale drafts, clearing and a missing ID.
All seven local checks passed, including 994 tests in each of debug and release
with 140 ignored in each run. An independent Windows game selected a footstep
by name, saved it, undid it, rejected a second edit and retained its redo.
Both profiles reopened the same 5,292-frame cue after its file and metadata
moved and a different cue took the old path. Both then reopened that cue in
fresh processes with only the packaged assets available. The pack hashes
matched across profiles. Receipts and scene comparisons are under
`artifacts/phase-8/asset-reference-1795139409157/windows`.

## Inspecting assigned and missing assets

The component editor displays an assigned asset's current registered path
alongside its stable ID. Empty fields display “No asset assigned”. When the
file is unavailable, the inspector shows the saved ID and identifies the
missing asset. A complete ID searches the registry by identity. Partial
names still search paths, including paths that happen to contain an ID.

The regression first reproduced an incorrect match against a different file
whose name contained the missing ID. In a separate native game, debug and
release both showed the renamed sound at `audio/interaction.wav` when reopening
a saved district from loose files and a source-free pack. Both decoded the
original 5,292-frame sound. The test then gave an unrelated asset a filename
containing the old ID, opened the saved scene, and pressed Enter on the missing
reference. The editor preserved the original ID when the scene was saved.
The field panels for empty, assigned, renamed, packed and missing assets
matched pixel for pixel between profiles. Screenshots, saved scenes and the
standalone game are under `artifacts/phase-8/asset-field-display-1795142646376`.

## Transform preview through a parent

Running the opt-in graphics suite exposed a mismatch when translating a
nonuniformly scaled child under a rotated parent. The old publication path
decomposed the local basis again and slightly changed all three scale values.
The release of the drag changed 66 pixels by one color level in a 320 × 240
capture. A subsequent rotation changed 67 pixels between preview and release.

A translation now reuses the original local rotation and scale when the world
basis is identical. Drag previews compose the proposed local pose through the
same hierarchy as the final edit, including descendants. Moving objects retain
their interpolated presentation during a drag. The new scene test applies
32 world translations below a rotated, nonuniform ancestor and checks the
authored local axes after each one. The viewport test requires identical
images for translation and rotation, as well as the original undo, redo,
collision and cancellation checks. Diagnostic logs and final test receipts
are in the asset-field evidence directory above.

The final integrated build passed all seven workspace gates with 998 tests
per profile. All eight opt-in inspector graphics tests also passed in each
profile, including new district creation, packaging, viewport picking, group
dragging, field editing and undo/redo. In both profiles the rotation preview
and committed image differed in zero pixels. See `integrated/gates.json` and
the two `integrated/*-editor-gpu.log` files. Two private desktop runs stopped
on window focus. The guest driver then waited for the verified game window
before each key. The same frozen game binaries completed the full native
asset checks in both profiles. See `windows-focus/verified.json` and the saved
scenes and field screenshots alongside it.

## Third-party asset notices in portable releases

Depot Row's explicit asset list reproduced a shipping defect. The old packager
published a game successfully while omitting three selected vendor files,
`LICENSE-MIT`, `LICENSE-APACHE` and `ATTRIBUTION.txt`. The corrected packager
copied all three byte for byte into `ASSET_NOTICES/models/`. Both distributions
went through the release builder, asset checker and dependency-notice generator
using the same disposable inputs. Every pre-existing distribution file,
including the executable and asset pack, had the same SHA-256 digest.

All 16 Python tooling tests passed. The new case covers versioned license names,
a custom notice in a nested `licenses/` directory, identity sidecars, similarly
named game assets and a credit deliberately left out of the selection. Two CLI
failure checks confirmed that an existing release refused replacement and a
missing listed asset left its new distribution parent empty. All ten files of
the prior release retained their digests.

Local evidence is in `artifacts/phase-8/package-notices-1795144151172/` under
`package-comparison.json` and `publish-checks.json`. This change is confined to
distribution tooling. Physical minimum-PC, display, controller and listening
qualification remain open.

## Mouse selection in the component asset list

The field editor filters registered assets, displays seven rows at a time and
draws only visible results. Scrolling browses the list without changing the
draft selection. Clicking selects a path, Enter applies it through the
component validator, and Escape discards it. Arrow navigation reveals its
selected result across the ends of the list.

A separate game had 14 audio choices in the native inspector. In debug and
release the guest scrolled from the first to the last page, clicked the
footstep, cancelled the first edit, repeated it and saved. Undo and redo
restored the expected scene documents. Both builds reopened the same stable
ID after the sound was renamed and again from a pack with loose sources
unavailable. The file decoded to 5,292 frames in each case.

The first guest driver sent keypad codes for the vertical arrows. Using the
extended keys ran the same game binaries successfully. The native receipts,
screenshots and saved scenes are under
`artifacts/phase-8/asset-pointer-1795144708734/windows-extended/`. Both profiles passed eight additional
inspector graphics checks. All seven workspace gates passed, including 998
tests in debug and 998 in release, with 140 opt-in cases skipped per profile.
The final debug and release builds exited successfully. The hashes of both
edited engine files match the frozen input record. The saved scene documents
also match across cancellation and undo, and across assignment and redo.
See `integrated/gates.json` and `integrated/inputs.json` in the same evidence
directory. Physical hardware qualification remains open.

## November 20, 2026 — package existing art as a folder

The portable packager accepts an asset-root-relative directory ending in a slash in an asset list. Nested files retain their relative paths. Individual file selections now carry the engine's same-stem .SOURCE.md credit convention. Shared licenses or dependencies outside a selected directory still need their own entries.

- Before the fix, a filtered Supply Room package silently omitted the selected model's adjacent source notice. Afterward it included the original notice byte for byte. The executable, asset pack and existing font notice were identical between builds.
- A separate Windows game used a glTF with external geometry and texture files in different subdirectories. Folder selection and the full-root reference produced byte-identical executables and asset packs. The selected model and font credits shipped. A credit outside the selected folders appeared only in the full-root reference.
- The asset checker decoded 12 triangles and one image. The independent runtime CPU probe opened the packaged model, reached Ready and released its retained bytes. Omitting the texture and buffer by listing only the model caused packaging to fail with a missing-file error and left no partial distribution.
- All 27 Python tooling tests passed, including seven packaging tests. The older sample's Cargo.lock needed an offline refresh before its frozen build could run. No physical test or display input was needed. The five physical checks remain pending.

Local evidence is under `artifacts/phase-8/selected-source-notices-1795200749647`. The handoff and builder guide now document file-versus-folder selection. The next hardware qualification remains the previously prepared physical session.
