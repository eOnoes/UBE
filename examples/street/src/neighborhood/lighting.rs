use super::*;

const LAMP_Z: [f32; 4] = [-21., -7., 7., 21.];

#[derive(Default, Serialize)]
pub(super) struct ShadowDraws {
    sun_cascades: [usize; 3],
    flashlight: usize,
}

impl ShadowDraws {
    pub(super) fn observe(&mut self, sun: [usize; 3], beam: usize) {
        for (peak, draws) in self.sun_cascades.iter_mut().zip(sun) {
            *peak = (*peak).max(draws);
        }
        self.flashlight = self.flashlight.max(beam);
    }

    pub(super) fn complete(&self) -> bool {
        self.sun_cascades.iter().all(|&draws| draws > 0) && self.flashlight > 0
    }
}

pub(super) fn configure(config: AppConfig) -> AppConfig {
    config
        .with_render_settings(RenderSettings {
            present_mode: PresentPreference::Uncapped,
            gradient_sky: true,
            sun_shadow: Some(SunShadowSettings {
                cascades: true,
                distance: 96.,
                ..Default::default()
            }),
            flashlight_shadow: true,
            ..Default::default()
        })
        .with_frame_draw_limits(FrameDrawLimits {
            // Share staging across the color view and four shadow maps at peak density.
            staging_bytes: 32 * 1024 * 1024,
            ..Default::default()
        })
}

pub(super) fn author(scene: &mut Scene, districts: Option<[Entity; 2]>) -> Result<(), String> {
    let environment = scene.spawn(Transform::default());
    scene
        .try_set_light(
            environment,
            Some(SceneLight::Environment {
                sky: [0.07, 0.10, 0.18],
                ground: [0.015, 0.019, 0.027],
                fog_color: [0.09, 0.12, 0.19],
                fog_density: 0.008,
                height_falloff: 0.10,
            }),
        )
        .map_err(string)?;
    let (sin, cos) = (-0.24_f32).sin_cos();
    let sun = scene.spawn(Transform {
        rotation: [sin, 0., 0., cos],
        ..Default::default()
    });
    scene
        .try_set_light(
            sun,
            Some(SceneLight::Directional {
                color: [1., 0.62, 0.38],
                intensity: 0.6,
            }),
        )
        .map_err(string)?;
    let beam = scene.spawn(Transform::default());
    scene
        .try_set_light(
            beam,
            Some(SceneLight::Spot {
                color: [1., 0.94, 0.84],
                intensity: 18.,
                range: 48.,
                inner_degrees: 12.,
                outer_degrees: 24.,
                camera_relative: true,
            }),
        )
        .map_err(string)?;
    for (side, x) in [-9., 9.].into_iter().enumerate() {
        for z in LAMP_Z {
            let lamp = scene.spawn(Transform::default().with_translation([x, 3.5, z]));
            scene
                .try_set_light(
                    lamp,
                    Some(SceneLight::Point {
                        color: [1., 0.53, 0.22],
                        intensity: 9.,
                        range: 11.,
                    }),
                )
                .map_err(string)?;
            if let Some(roots) = districts {
                scene.set_parent(lamp, Some(roots[side])).map_err(string)?;
            }
        }
    }
    Ok(())
}

pub(super) fn verify_resident(scene: &Scene, resident: [bool; 2]) -> Result<[usize; 2], String> {
    let mut lamps = [0; 2];
    let mut global = [0; 3];
    for (entity, light) in scene.lights() {
        match light {
            SceneLight::Environment { .. } => global[0] += 1,
            SceneLight::Directional { .. } => global[1] += 1,
            SceneLight::Spot {
                camera_relative: true,
                ..
            } => global[2] += 1,
            SceneLight::Point { .. } => {
                let world = scene
                    .world_matrix(entity)
                    .ok_or("street lamp missing transform")?;
                lamps[usize::from(world[3][0] > 0.)] += 1;
            }
            _ => return Err("unexpected district light".into()),
        }
    }
    if global != [1; 3] || lamps != resident.map(|present| usize::from(present) * LAMP_Z.len()) {
        return Err(format!(
            "district lighting disagrees with {resident:?}: globals {global:?}, street lamps {lamps:?}"
        ));
    }
    Ok(lamps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "compare both streamed curbs on a DirectX adapter"]
    fn resident_street_lamps_brighten_the_rendered_district() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let out = repo
            .join("artifacts/phase-7")
            .join(format!("lamp-pixels-{stamp}"));
        for (side, x) in [(0, -1.5), (1, 1.5)] {
            let render = |enabled: bool| {
                let folder = out.join(format!("{side}-{enabled}"));
                fs::create_dir_all(&folder).unwrap();
                let mut scene = Scene::with_component_registry(registry().unwrap());
                let roots = std::array::from_fn(|_| scene.spawn(Transform::default()));
                let markers = roots.map(|e| scene.entity_ref(e).unwrap());
                neighborhood(&mut scene, 0, 100, Some(roots)).unwrap();
                if !enabled {
                    let lamps: Vec<_> = scene
                        .lights()
                        .filter_map(|(e, light)| {
                            matches!(light, SceneLight::Point { .. }).then_some(e)
                        })
                        .collect();
                    assert_eq!(lamps.len(), 8);
                    for lamp in lamps {
                        scene.try_set_light(lamp, None).unwrap();
                    }
                }
                let (assets, _) =
                    crossing::prepare(&repo.join("assets"), &folder, &mut scene, roots).unwrap();
                let config = configure(AppConfig::new("District lamp check"))
                    .with_identity("UBEExamples", "DistrictLampCheck")
                    .unwrap()
                    .with_asset_root(assets)
                    .with_user_data_base(&folder)
                    .with_scene(scene)
                    .without_audio();
                let mut host = GameHost::new(config, [x, 1., crossing::PLAYER_START[2]]).unwrap();
                host.wait_ready(Duration::from_secs(30)).unwrap();
                for _ in 0..3 {
                    host.tick().unwrap();
                    host.wait_ready(Duration::from_secs(30)).unwrap();
                }
                let resident = markers
                    .each_ref()
                    .map(|r| r.resolved(host.scene()).is_some());
                assert_eq!(resident, [side == 0, side == 1]);
                if enabled {
                    verify_resident(host.scene(), resident).unwrap();
                }
                let shot = host
                    .capture_view([0., 14., 21.], [0., 0., -8.], 480, 270)
                    .unwrap();
                assert!(shot.sun_shadow.cascade_draw_calls.iter().all(|n| *n > 0));
                assert!(shot.flashlight_shadow.draw_calls > 0);
                host.shutdown().unwrap();
                shot
            };
            let off = render(false);
            let on = render(true);
            assert_eq!(
                (off.draw_calls, off.triangles),
                (on.draw_calls, on.triangles)
            );
            assert_eq!(off.rgba8.len(), 480 * 270 * 4);
            assert_eq!(on.rgba8.len(), off.rgba8.len());
            let brightened = off
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(on.rgba8.as_chunks::<4>().0)
                .filter(|(off, on)| on[0].saturating_sub(off[0]) > 3)
                .count();
            println!("district {side}: {brightened} pixels brightened with its lamps");
            assert!(brightened > 100);
        }
    }
}
