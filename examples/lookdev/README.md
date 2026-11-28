# Dusk street

To export the material reference chart, run `cargo run --release -p engine-lookdev --example material_chart -- assets material-chart.png` with an unused output filename. A cooked pack containing `models/MaterialSpheres.glb` also works as the first argument. Both rows share the same copper-colored base. The upper row is paint, the lower row is metal, and roughness increases from left to right through 0.12, 0.26, 0.44, 0.68 and 1.0. The original glTF asset can be regenerated with `python tools/generate_material_spheres.py`.

To preview four diffuse bands, run `cargo run --release -p engine-lookdev --example material_chart -- assets banded-chart.png --ramp`. Compare the reflected highlights and the boundary between light and shade on the upper row.

To check texture channels, use `cargo run --release -p engine-lookdev --example material_chart -- assets material-maps.png --maps`. The chart uses `models/MaterialMaps.glb`. Each upper sphere is a control for the sphere below it. From left to right the lower row shows metallic-roughness, normals on UV0, normals on UV1, occlusion and the combined material. A pack containing that model can replace the assets directory.

From the workspace root, run `cargo run --release -p engine-lookdev`. To use a packed scene, add `-- --root PATH_TO_PACK`. Use WASD to walk, hold the right mouse button to look, press E for the flashlight and V to switch cameras. The buildings have open doors and a lamp over each entrance. The short chain-link panel between them uses an alpha mask. The building windows use blended glass.

The dusk example uses three overlapping sun shadow maps out to 96 metres. Its offscreen check closes both building doors and compares captures with shadowing enabled and disabled. It measures changes on surfaces that remain visible in both door positions. The evidence directory contains the four `door-*.png` sun references. The camera-mounted flashlight uses a separate 1024² shadow map. The four `flash-door-*.png` views show open and closed doors with the beam on, including matching controls with its shadows disabled.

The editable scene lives at `assets/scenes/lookdev.scene.json`. Its directional light sets the sunset. Its environment component controls ambient sky, ground color and fog. The camera-mounted spot provides the flashlight. The scene reuses the original UBE modular kit. To generate a fresh copy from that kit, run `cargo run -p engine-lookdev --example author_scene -- NEW_FILE.scene.json` with an unused destination.

The offscreen walkthrough uses game input to enter a building, switches the light, saves and reopens the scene, then records and replays a flashlight toggle. It repeats the checks from a cooked pack after taking its source files offline. Run `cargo test --release -p engine-lookdev authored_dusk -- --ignored --nocapture`. Set `UBE_LOOKDEV_EVIDENCE` to a new directory to retain the images, recordings and pack.

The skyline uses the scene’s sky, ground and fog colors and its directional light. The offscreen walkthrough writes `dusk-skyline.png` from a second exterior viewpoint.

The dusk street requests four-sample MSAA. Its offscreen walkthrough captures the same rooflines and chain-link fence in all three modes while the scene stays loaded. Compare `edges-off.png`, `edges-fxaa.png` and `edges-msaa4.png`, then the corresponding `fence-*.png` files under `loose` or `packed`. On adapters without four-sample HDR resolve support, the MSAA request uses FXAA. To measure your own district on the same PC, use the stress example's `--aa off`, `--aa fxaa` or `--aa msaa4` and inspect the reported active mode.

The same offscreen check moves a level inspection camera 2.4 m across the fence and saves 61 frames under each build's `shadow-walk` directory. `walk-000.png` through `walk-060.png` are the complete 30 fps sequence. The midpoint also has a sun-disabled view and two pavement-only references. `measurements.json` records frame-to-frame shade changes at fixed locations on the pavement. It reports exposed tile faces and tile seams separately. Set `UBE_LOOKDEV_EVIDENCE` to retain the sequence.
