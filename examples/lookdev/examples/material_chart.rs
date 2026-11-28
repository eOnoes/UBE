//! Render the same glTF material chart from an asset directory or cooked pack.
use engine::{
    AppConfig, AssetRoot, AssetServerConfig, ModelReference, RenderSettings, Scene, SceneLight,
    Transform, headless_game::GameHost,
};
use std::{error::Error, fs::File, io::BufWriter, path::Path, time::Duration};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (root, output, model, diffuse_bands) = match args.as_slice() {
        [root, output] => (root, output, "models/MaterialSpheres.glb", 0),
        [root, output, flag] if flag == "--maps" => (root, output, "models/MaterialMaps.glb", 0),
        [root, output, flag] if flag == "--ramp" => (root, output, "models/MaterialSpheres.glb", 4),
        _ => return Err("usage: material_chart ASSET_DIR_OR_PACK NEW_PNG [--maps|--ramp]".into()),
    };
    let root = AssetRoot::discover(Some(Path::new(root)))?;
    let mut scene = Scene::new();
    let chart = scene.spawn(Transform::default());
    scene.set_model(chart, Some(ModelReference::new(model)?));
    let sun = scene.spawn(Transform::default().with_rotation_y(-0.35));
    scene.try_set_light(
        sun,
        Some(SceneLight::Directional {
            color: [1.; 3],
            intensity: 0.8,
        }),
    )?;
    let env = scene.spawn(Transform::default());
    scene.try_set_light(
        env,
        Some(SceneLight::Environment {
            sky: [0.16, 0.19, 0.24],
            ground: [0.018, 0.015, 0.013],
            fog_color: [0.; 3],
            fog_density: 0.,
            height_falloff: 0.,
        }),
    )?;
    let config = AppConfig::new("UBE material spheres")
        .with_scene(scene)
        .with_asset_root(root.path())
        .with_asset_server_config(AssetServerConfig {
            development_cook_cache: None,
            ..Default::default()
        })
        .with_render_settings(RenderSettings {
            diffuse_bands,
            clear_color: [0.025, 0.032, 0.045, 1.],
            ..Default::default()
        })
        .without_audio();
    let eye = [0., 1.325, 6.];
    let mut host = GameHost::new(config, eye)?;
    host.wait_ready(Duration::from_secs(60))?;
    let frame = host.capture_view(eye, [0., 1.325, 0.], 960, 480)?;
    if frame.triangles != 39_680 {
        return Err(format!(
            "expected ten authored spheres, received {} triangles",
            frame.triangles
        )
        .into());
    }
    let image =
        image::RgbaImage::from_raw(960, 480, frame.rgba8).ok_or("unexpected frame length")?;
    image.write_to(
        &mut BufWriter::new(File::create_new(output)?),
        image::ImageFormat::Png,
    )?;
    println!(
        "Rendered ten spheres, {} triangles and {} draws",
        frame.triangles, frame.draw_calls
    );
    Ok(())
}
