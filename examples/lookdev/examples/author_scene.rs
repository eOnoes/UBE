//! Rebuild the editable lighting study from the original modular building kit.
use engine::{BoxCollider, ModelReference, SceneLight, Transform};
use std::{error::Error, path::PathBuf};
fn main() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("supply a new scene file path")?,
    );
    if path.exists() {
        return Err("output scene already exists".into());
    }
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let mut scene = engine::load_scene(assets.join(engine_modular_kit::SCENE_PATH))?;
    let mut doors = engine_modular_kit::KitDoors::bind(&scene).map_err(std::io::Error::other)?;
    doors
        .set_open(&mut scene, true)
        .map_err(std::io::Error::other)?;
    let mut lamp = |t, light| {
        let e = scene.spawn(t);
        scene.try_set_light(e, Some(light))
    };
    lamp(
        Transform::default(),
        SceneLight::Environment {
            sky: [0.04, 0.055, 0.11],
            ground: [0.003, 0.004, 0.009],
            fog_color: [0.045, 0.07, 0.13],
            fog_density: 0.013,
            height_falloff: 0.17,
        },
    )?;
    let mut sunset = Transform::default().with_rotation_y(0.85);
    // Tilt the sun down toward the street.
    let [x, y, z, w] = sunset.rotation;
    let (s, c) = (-0.22f32).sin_cos();
    sunset.rotation = [w * s + x * c, y * c + z * s, z * c - y * s, w * c - x * s];
    lamp(
        sunset,
        SceneLight::Directional {
            color: [1., 0.49, 0.25],
            intensity: 0.28,
        },
    )?;
    for pos in [[-4., 2.55, 3.65], [4., 2.55, 3.65]] {
        lamp(
            Transform::default().with_translation(pos),
            SceneLight::Point {
                color: [1., 0.46, 0.16],
                intensity: 7.,
                range: 5.,
            },
        )?;
    }
    lamp(
        Transform::default().with_translation([0.08, -0.06, 0.]),
        SceneLight::Spot {
            color: [1., 0.93, 0.80],
            intensity: 18.,
            range: 14.,
            inner_degrees: 12.,
            outer_degrees: 24.,
            camera_relative: true,
        },
    )?;
    let fence = scene.spawn(Transform::default().with_translation([0., 0.9, 4.2]));
    scene.set_model(
        fence,
        Some(ModelReference::new("models/ChainLinkFence.glb")?),
    );
    scene.try_set_collider(fence, Some(BoxCollider::new([1.25, 0.9, 0.04])?))?;
    engine::save_scene(path, &scene)?;
    Ok(())
}
