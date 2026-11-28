# Lighting an urban district

The [lighting acceptance checkpoint](../phase-6a-checkpoint.md) links the latest measured results and native walkthrough status. The design and earlier experimental results below record the progression of the lighting work.

## Live graphics settings on Windows, 2026-11-19

The dusk example offers the engine settings menu on F2. The anti-aliasing row cycles through Off, FXAA and 4× MSAA. Applying a draft updates the live renderer after the preferences write succeeds. The saved request survives a restart. The menu identifies the FXAA fallback on adapters without four-sample HDR support.

An isolated Windows guest ran the packaged release game, and a second ran debug with loose assets. Each switched modes while viewing the same lit doorway, resized from 800 × 600 to 680 × 520, then closed and reopened the game. With the HUD and border excluded, Off versus FXAA changed 5,721 pixels by more than three RGB levels at 800 × 600. Off versus 4× MSAA changed 9,850. After resizing the counts were 4,531 and 5,251. Both profiles produced the same counts. Cancelling an edit, returning to 4× MSAA, and restoring FXAA at startup reproduced their respective reference pixels exactly. The native guest supported 4× MSAA; the forced fallback has separate renderer-test coverage.

The local receipt is `artifacts/phase-6a/native-aa-1795105926396/native-aa-receipt.json`. The `keys-*` folders include the rendered frames and menu drafts. The earlier `door-*` runs opened the menu but did not select the row because their synthesized Windows arrow keys lacked the extended-key flag. Their images were excluded from acceptance. The target-hardware cost measurement remains open.

## Native dusk walkthrough, 2026-11-19

The interactive example previously started at the default camera facing a chain-link fence. Its windowless regression placed the player directly in front of the doorway. Both paths now use the scene example's configured capsule center of `[-4, 0.91, 8]` and face negative Z. The controls fit on two lines in the default HUD.

Separate Windows guests ran four combinations of debug/release and loose assets/source-free pack. Each game presented the doorway, toggled its flashlight off and back on, walked forward into the building, and repeated the toggle after a resize from 800 × 600 to 680 × 520. In the stationary doorway comparisons across all four cases, every measured scene pixel matched the release loose-source frame within six RGB levels per channel. The test excludes the HUD and border from this comparison. The beam brightened 58% of the measured doorway pixels and 72% of the measured interior pixels by more than eight levels of mean RGB intensity. The latter figures are rounded. The controls and open doorway are visible in the captured frames.

Local receipt and screenshots: `artifacts/phase-6a/native-dusk-1795105143807/native-dusk-acceptance.json` and `dusk-walkthrough.png` in the same directory. The native receipt covers presentation and resizing at the authored startup AA setting. Forced-mode live transitions, high-refresh movement and minimum-hardware cost retain their individual verification scope.


At baseline `dee2934`, the native scene draws into the presentation surface. Offscreen captures draw directly into an eight-bit texture. Both use one fixed diffuse direction plus ambient and emissive terms. This clips bright values before they can affect exposure. The street action reference contains 36 frames across the two build profiles and loose and packed assets.

1. Draw geometry, transparency and world debug lines into a linear RGBA16 float target. Apply manual exposure in stops and the Narkowicz ACES filmic fit in one fullscreen pass. Draw the HUD afterward. Use the same pass for game captures, replay and the stress scene. Verify a neutral card, a highlight brighter than one, background alpha and multiple exposures against independent numerical expectations. [Curve specification](https://knarkowicz.wordpress.com/2016/01/06/aces-filmic-tone-mapping-curve/)
2. Give scenes a directional sun, hemisphere ambient, fog and up to 64 point or spot lights. Extract world transforms for lights, including a flashlight attached to the active view. Save and cook authored lights. Compare source and packed captures as the player enters a dark interior.
3. Shade opaque, masked and blended materials with Lambert diffuse and GGX specular. Support a stylized ramp, emissive, linear roughness/metallic/occlusion and tangent-space normal maps. Check each channel independently with material spheres and textured cards.
4. Fit a 2048² sun shadow to the near view, then extend it to three texel-snapped cascades. Use 3×3 PCF and adjustable bias. Give one flashlight a 1024² shadow. Exercise animated casters, masked fences, door motion and camera motion across cascade boundaries.
5. Add gradient sky, sun disc and height fog. Games set time of day. Offer four-sample MSAA when the GPU supports the HDR resolve and FXAA as the fallback. Exercise resize and settings changes in both render paths.
6. Build the dusk street and interior look-development example. Record reference frames, walking stability, readability and draw/frame costs with and without each effect. Measure the supplied Ryzen 5, 32 GB RAM and 8 GB GPU hardware class separately from the development PC. Native visual acceptance and minimum-spec measurements stay open until exercised.

## Color pipeline verification

The DX12 offscreen renderer produced the intended exposure at −2, 0 and +2 stops across two aspect ratios. Diffuse and emissive textures decoded sRGB before their light contributions were added. Alpha passed through the resolve. A game screenshot and a recorded and replayed screenshot with nondefault exposure returned identical RGBA bytes. The fixed-time character obstruction check and the 36 street captures passed across both profiles. The normal, metallic-roughness and occlusion texture probes belong with the material implementation in step 3. Native HUD ordering is wired and awaits a windowed check.

## Authored lighting and the dusk street

The material reference example now imports ten original glTF spheres. Both rows share a copper-colored base, with paint above metal and roughness increasing across the columns. Direct lights use Lambert diffuse, GGX distribution, correlated Smith visibility and Schlick Fresnel. Eight quantitative card probes cover the two endpoint materials, an intermediate metalness, off-axis illumination and a moving camera. The diffuse and specular equations follow Appendix B of the [glTF specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#appendix-b-brdf-implementation). The chart exporter and reproduction commands are in `examples/lookdev/README.md`. The texture channels and stylized option in step 3 remain open.

The engine now supports one sun, one environment and 64 active local lights per camera, including camera-mounted spots. The first look-development scene reuses the two modular buildings and their colliders. It has open doors, a warm point light over each entrance, a low sun, hemisphere ambient, height fog and a flashlight that can be switched on and off.

An offscreen first-person walkthrough moved 6.22 metres through the doorway in 132 movement ticks. The centered flashlight changed 112,480 of 230,400 pixels in an interior reference view. Switching it off, saving the scene, reopening it and switching it back on reproduced the two views exactly. The same journey and toggle also ran from a cooked pack with its source directory offline. Recorded and replayed on/off screenshots matched in both builds. Separate GPU probes isolated the sun direction, hemisphere colors, point range, inherited spot orientation and fog contribution.

On the RTX 4080 SUPER, a 5,000-prop stress scene at 1280×720 measured median p95 frame times of 1.35 ms with zero local lights, 1.51 ms with eight and 1.97 ms with 64. Each setting had three 60-frame samples after warmup. The camera path, geometry and 41 draws were identical. The sparse prop grid changed 15,309 pixels with all lights enabled. Dense interior fill cost, native presentation and minimum-spec hardware remain to measure. Shadows remain for subsequent lighting work.

## Texture-driven materials

The shader samples glTF metallic-roughness, normal and occlusion maps alongside base color and emissive. Texture uploads distinguish sRGB from linear data. The selected normal UV set supplies a tangent frame, including mirrored handedness and nonuniform joint transforms. BC5 normals recover their third component before normal scale is applied. Cook-enabled glTF import generates missing frames for normal-mapped primitives and charges seam expansion against the asset budget. The player can derive a frame from world-position and UV gradients for loose glTF, material overrides and older packs without stored tangents. The cooker prepares available UV sets for later material overrides.

The `material_chart --maps` example pairs each mapped sphere with a control. Separate pixel tests compare data channels with scalar controls, RGB and BC5 normals with explicit surface normals, and posed GPU vertices with a CPU-skinned reference.

## Stylized diffuse shading

A game can select two to eight evenly spaced diffuse levels in its startup render settings. Each direct light rounds the Lambert term to the nearest level. Specular highlights, ambient, emission and distance attenuation stay continuous. Zero selects smooth shading and preserves the existing settings serialization. The game and offscreen renderer use the same camera uniform and shader paths.

At 960×480 the four-band chart changed 39,318 pixels on the painted row and zero on the metallic row. Loose and packed assets, debug and release all matched. The default chart also matched the earlier smooth reference byte for byte. Independent test cards measured eight light angles across three alpha modes in both smooth and four-band settings. Raise or lower the band count in `engine-stress` with `--diffuse-bands` to compare the same scene and camera path.

The dusk street includes a two-sided chain-link panel with a box collider beside the original glazed buildings. The graphics check compares the panel with an otherwise identical street after removing its model. Each of 24 interior patches must contain visible wire and matching background pixels. A separate probe measures the mask cutoff and the linear-HDR composite of a half-transparent pane over a colored wall under both shading styles.

Four alternating runs per style on the RTX 4080 SUPER at 1280×720, with 5,000 props, eight lights and 41 draws, measured 1.41 ms smooth and 1.38 ms four-band median p95 frame time. Each run included 20 warmup and 60 measured frames. Samples overlap.

## Sun shadow implementation and acceptance

The current color pass prepares a bounded list of visible instances for one camera. A building outside that list can cast a shadow into the street. Gather casters from the submitted scene against each light volume, with their own admission statistics. Prepare instance records for the color pass and shadow passes in distinct GPU ranges. This keeps queue writes for one view from replacing another view's transforms before submission.

Start with the near sun shadow and a receiver plane. Render solid geometry, skin palettes and alpha-tested casters to a 2048-square depth texture. Use each masked material’s base alpha, UV set and cutoff in the depth pass. Apply the filtered shadow only to direct sunlight. Check a solid occluder outside the camera view, the chain-link panel's holes, a turning door and a moving character. Record a disabled-shadow reference for each. Then extend the fitted projection to three overlapping, texel-snapped cascades, test camera movement across each split and add the single flashlight map. Compare native and offscreen paths and charge texture memory and submissions to the measured frame budget.

## Fitted near sun shadow

The native color renderer and the offscreen renderer share the sun depth pass. Games opt in; the dusk example enables it. The projection fits the camera slice, aligns its light-space origin to the texture grid and extends toward the sun to include upstream casters. The default slice ends at 32 metres. Nine comparison taps filter the 2048² map. Each comparison evaluates the receiving triangle at the depth texel's center. A grazing-angle floor test caught visible stripes with a single depth value shared by all nine taps. The corrected flat receiver matches the shadow-disabled capture at both tested views within one display value.

The caster pass uses separate bounded staging and transform buffers, the original mesh and joint palette, and each material's UV selection, base alpha and cutoff. It excludes blended geometry. Both views share the configured total draw and instance budgets. The caster view reports examined and culled instances, submitted draws and triangles, retained host storage and GPU bytes. A full 2048² depth image takes 16 MiB.

The source-free packed dusk walkthrough and the loose scene each completed save/load and recorded/replayed flashlight checks. A closed/open door comparison found 21,500 pixels on other surfaces whose sun shadow changed while the unshadowed color was identical. An off-camera opaque panel obscured direct sunlight while preserving the local light, ambient and emission. The fence cast both wire and openings. A walking worker produced 9,894 shadow pixels and a falling worker produced 6,604. Both silhouettes matched independently CPU-posed geometry. The next step extends this map to three stable cascades with transition tests, followed by the flashlight shadow.

Loose and packed captures were pixel-identical within each build for eight reference views. Comparing debug with release, 86 pixels in the open-door view differed. All 86 also differed in the shadow-disabled comparison. Save/restore and replay comparisons are performed within the same build. Native-window presentation and the minimum-spec GPU remain unverified for this pass.

On the RTX 4080 SUPER, 5,000 props with eight local lights at 1280×720 measured median p95 frame times of 1.40 ms with shadows disabled, 1.91 ms at 32 metres and 2.73 ms at 192 metres. Three rotated-order runs per setting used 20 warmup and 60 measured frames each. Peak total draws were 41, 42 and 81 respectively. The elevated stress camera saw zero changed pixels at the sampled frame at 32 metres and 1,745 at 192 metres. At 192 metres the depth image, view uniform and caster transforms used 17,417,344 bytes. The door and worker probes exercise near-range images at gameplay height.

## Three sun shadow ranges

The dusk street uses three 2048-square depth layers covering 96 metres. Each layer fits its own camera slice and snaps to its own texel grid. The next layer includes the preceding range's final 10% so the fragment shader can blend both samples there. Blended glass is excluded from each caster pass. Per-layer transform buffers keep each draw bound to its own matrices through submission. The frame reuses one CPU caster list. Games can still request the original single range or disable shadows.

A GPU probe moved a wall's viewing distance through 6.085 and 16.858 metres with a 40-metre test setting. The shadowed center stayed at display value 59 across both boundaries, while the exposed control stayed at 204. Across the final fade it read 59, 132, 169, 191 and 204. These measurements cover an opaque patch. They do not quantify moving silhouettes on fine fences at the transitions. The 96-metre street example is verified separately with the actual building doors and fence.

The next lighting step is one 1024-square shadow map for the active camera-mounted flashlight. Use the resolved spot position, axis, range and outer cone after camera transforms. Apply visibility only to that light's contribution. Preserve other local lights, sun, ambient and emission when it switches off. Verify an opaque door, fence holes, a second independent light and replay after save/load.

## Camera-mounted flashlight shadow

The first active, camera-relative spot in the existing light ordering receives a 1024-square perspective depth map when enabled. Its outer cone bounds the shadow pass. Opaque, masked and skinned geometry share the caster path with the directional light. Both lights report draw counts and buffer use separately, and share one bounded CPU staging list. Each PCF tap uses a perspective depth adjustment derived from the receiving triangle. The near plane is 1% of the light range, capped at 4 cm. Surfaces closer to the mount than that plane fall outside the map.

In the dusk doorway, opening the actual door restored the beam on 534 pixels of surfaces with identical unshadowed colors. The walking and fallen character shadows were compared against independent CPU-deformed meshes. On a back wall behind a chain-link fence, a red flashlight produced lit holes and shaded wires. Blocking it left the green sun and blue fixed spotlight contributions unchanged. The next shared renderer work is a gradient sky with a game-directed sun disc and horizon fog color, followed by multisample or post-process anti-aliasing.

## HDR sky and sun disc

Enabling the sky adds one fullscreen triangle before the geometry pass. Each view reconstructs world directions from its camera projection, including the current aspect and field of view. Camera translation leaves the sky fixed. The horizon uses the same linear color used by height fog, blending toward the environment's sky above and ground below. The directional light sets the sun disc's direction, intensity and color. Pixel derivatives soften its half-degree diameter at the output resolution. Geometry, sky and disc go through the same exposure and tone mapping. The default clear-color path still supports transparent backgrounds.

The offscreen sky probe compares translated cameras byte for byte, checks the upper and lower hemispheres, compares a fully fogged surface to the horizon, and moves the directional light into and out of the camera's view. The packed and loose dusk scene adds an exterior skyline capture to its doorway and replay checks.

## Anti-aliasing

Both render paths share Off, four-sample HDR MSAA and post-process FXAA. Geometry, scene depth and world debug lines use the selected sample count. Texture-masked materials evaluate alpha coverage at four projected sample positions in the MSAA path. The display pass reads a single resolved HDR image. HUD and shadow maps remain single-sampled.

The offscreen diagonal probe compares coverage to a reference with 64 samples per pixel. The chain-link probe measures the interior of the fence against a frame drawn at eight times the width and height. The adapter fallback and live mode changes have dedicated regression checks. Native presentation and minimum-hardware performance still need direct measurement.

## Sun shadows under camera motion

The dusk street check follows a 2.4 m lateral camera path in 61 frames, with the sun, flashlight state and geometry fixed. Four synchronized views distinguish cast shadows, the unshadowed scene and isolated pavement with and without sun shadows. Each measurement follows a fixed ground position through the image and excludes samples where either of the two interpolation pixels lands on a fence wire or another object. The reported percentiles measure changes in the red-channel shadow contribution, on a 0–255 scale.

On the development adapter the original filter's 99th-percentile change was 10. Blending the entering and exiting texels of the three-texel-wide PCF footprint reduced that to 3. Each tap still compares at its own depth on the receiver plane. Flat pavement and the narrow region at tile joins have separate checks because a join can expose a vertical face. The clip shows the near fence and doorway at dusk. Native presentation and the minimum-spec GPU remain separate acceptance work.
