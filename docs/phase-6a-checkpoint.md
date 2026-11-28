# Lighting and materials acceptance

This checkpoint maps the [Phase 6a design](plans/PHASE-6A-looks.md) to the development-PC evidence. The sample is `engine-lookdev`. It loads an authored street scene, starts the player outside an open door and toggles a camera-mounted flashlight with E.

| Requirement | What was observed | Local evidence |
| --- | --- | --- |
| Dusk doorway and lit interior | The native entry view shows the open door, glass panels and fence shadow. In the fixed-step walkthrough the player crossed the door at z = 1.784 m. The interior capture shows two window pairs, floor and ceiling with the beam on. Switching it off darkens the rear wall and leaves the windows visible. | `artifacts/phase-6a/native-dusk-1795105143807/door-release-packed/start.png` and `room-release/packed/{walked-inside,interior-on,interior-off}.png` under the same directory |
| Native flashlight and window resizing | The first four native runs exercised loose assets and a source-free pack in debug and release. Switching the flashlight off and on restored the initial frame. The original walk continued to the rear wall, where its close-up shows the beam but loses the room layout. | `artifacts/phase-6a/native-dusk-1795105143807/native-dusk-acceptance.json` |
| Shadow stability while moving | The offscreen study used 61 positions along a 2.4 m lateral walk. At the sampled shaded ground points the 99th-percentile frame-to-frame change fell from ten to three 8-bit red-channel levels. Bright pavement and tile joins were checked independently. This result applies to the tested camera path. | `artifacts/phase-6a/shadow-walk-1795055360875/{receivers/debug/loose,final/release/packed}/shadow-walk/measurements.json`. The final frame comparison is in `final/walk-evidence.json` |
| Material appearance | The chart shows ten spheres. The two rows distinguish nonmetal and metal, and the highlight changes from sharp to broad as roughness increases. All four source/pack and debug/release PNGs have identical bytes. The pack ran with the loose source offline. | `artifacts/phase-6a/material-study-1795048967839/cooked/results.json` and `release-pack.png` |
| Native edge smoothing | Off, FXAA and four-sample MSAA produced distinct native images at both tested sizes. Cancel restored the prior MSAA view, and a cold FXAA launch reproduced the saved view. | `artifacts/phase-6a/native-aa-1795105926396/native-aa-receipt.json` |
| Render cost | With 5,000 props, three sun cascades, a shadowed flashlight, eight fixed lights and MSAA4, both shadow-filter versions reached 162 draws. Across six alternating pairs, the median of the run p95s was 5.31 ms before and 5.25 ms after. With 20,000 props a separate shadow submission improvement reduced the corresponding p95 from 18.93 to 14.71 ms across four pairs. These offscreen stress cases used the RTX 4080 SUPER. | `artifacts/phase-6a/shadow-walk-1795055360875/cost/timing.json` and `artifacts/phase-7/pass-profile-1795056820895/final-accept/verified.json` |

## Native interior follow-up

The updated walkthrough advances in short steps and checks for the left and right rear windows, dark ceiling, floor and illuminated wall. It switches off the flashlight, verifies that the room is still recognizable, and restores the beam. A close-up of just the beam fails the check. The archived control set covers 28 lit, unlit, exterior and wall-close-up captures across debug/release and source/pack. The source-free pack passed in release and debug, with an exact central-wall restore in both. Loose release also restored exactly. Loose debug showed the correct room and light states but its first exact pixel comparison found a one-level difference at two of 53,400 wall pixels. A fresh run after a longer camera settle found the same one-level difference at one pixel. The final debug/loose run recorded its maximum channel difference and changed-pixel count, with a visual limit of one 8-bit step and at most 1% changed pixels. It restored all 53,400 wall pixels exactly and exited normally. All four accepted cases darkened every pixel in that central region by more than three levels when the beam was off. An independent pass checked the saved images against the room geometry and recorded their hashes in `independent.json`. The native records and preserved captures are under `artifacts/phase-6a/interior-walk-1795111580948`. The [minimum-PC performance gate](plans/PHASE-7-scale.md) retains its own status.

## Vertex-painted props and characters

The importer previously discarded glTF COLOR_0. It now reads the first color
set from float, normalized unsigned byte and normalized unsigned short RGB or
RGBA, checks its length and range, and preserves it through flat-normal
expansion, tangent seam processing, mesh optimization, baking and skinning.
The shader multiplies linear vertex color into the base material. Masking
uses painted alpha for shadow casting, picking and four-sample edge coverage.

The test asset with two skins rendered differently when painted. An archived
copy reproduced the painted loose model's bind and animated images byte for
byte after the source glTF and color buffer were removed. Known GPU color
and alpha factors matched the material-only reference within one 8-bit step
with antialiasing off and at MSAA4. The cooker produced matching v6 prop and
v7 character payloads in debug and release and reused their warm cache.
Unpainted meshes retain v3 geometry on disk. Runtime vertex storage grew
from 72 to 88 bytes. Both native resource tests measured 376 bytes per
four-vertex mesh with six u32 indices and reached zero retained asset CPU/GPU
bytes on release. The earlier district timing numbers apply to their recorded
binaries. See `artifacts/phase-6a/vertex-paint-1795130833129` for the checks and local evidence.

Each full workspace suite passed 989 tests with 140 opt-in cases listed. Five GPU cases ran explicitly per build. Formatting, strict lint, both native resource-sharing checks and both tangent-cooking regressions passed. The public CLI cache returned the same bytes on repeat cooks for both painted test assets.

The `f0ece53` district benchmark subsequently measured the vertex storage change
on the development adapter. Compared with the preceding measured release, the
same three model assets added 173,920 CPU bytes and 173,920 GPU bytes. Both
15-minute runs passed with 818 streaming changes each. At 1080p frame p99 was
5.27 ms and the longest crossing was 15.28 ms. The 720p run recorded 4.82 ms
and 16.05 ms respectively. See the [district measurements](plans/PHASE-7-scale.md)
and `artifacts/phase-7/painted-district-1795131775214/comparison.json`.

## Imported emissive strength

A textured box with a linear emissive color of [0.25, 0.5, 1] and strength 4
previously cooked as [0.25, 0.5, 1]. Declaring the same extension required
prevented the model from opening. The importer now produces [1, 2, 4] for
either declaration. It preserves zero strength and the default of one.
The model cooker changes its cache key so an existing source asset gets
recooked. A previously shipped pack needs rebuilding from its source.

The import regression exercises both declarations, the clip loader, cooked
model decoding, emissive textures and invalid source factors. All seven workspace checks passed, with 999 tests passing per build profile.
Two additional DirectX readback tests per profile verified exposure and color.
Both command-line builds reused the corrected cache entries and produced the
same package bytes. An independent game rendered the model through the asset
server from loose GLB and the published-format pack. Both frames matched
byte for byte at 240×180. Compared to the default strength of one, 12,961
pixels brightened by more than three 8-bit levels in at least one channel.
The fixture uses the existing textured box. The minimum-PC and physical
display gates are still open. Evidence for the integrated check is in `artifacts/phase-6a/emissive-strength-1795146281344`.
