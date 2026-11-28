//! Explicit native diagnostic, not an ordinary test or a visible-window acceptance.
use crate::{asset_runtime::RuntimeAssets, audio_runtime::RuntimeUploader};
use engine_assets::{AssetRegistry, AssetRoot, AssetServerConfig, AssetState, CommitBudget};
use engine_render::{Camera, HeadlessAssetHost, RenderItem};
use engine_scene::{Entity, Scene};
use glam::{Mat4, Vec3};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn draw(
    assets: &RuntimeAssets,
    host: &mut HeadlessAssetHost,
    scene: &Scene,
    camera: &Camera,
    batched: bool,
) -> Vec<u8> {
    let items = scene
        .entities()
        .into_iter()
        .filter(|e| scene.model(*e).is_some())
        .map(|e| RenderItem {
            model_index: assets.live.index(e, &assets.server, 0),
            material_override: None,
            pose: assets.live.pose(e, &assets.server),
            transform: scene.world_matrix(e).unwrap(),
        })
        .collect::<Vec<_>>();
    host.capture(&items, camera, 960, 640, batched).unwrap()
}
fn reference(
    assets: &RuntimeAssets,
    host: &mut HeadlessAssetHost,
    scene: &Scene,
    camera: &Camera,
) -> (Vec<u8>, engine_render::FrameDrawStats) {
    let pixels = draw(assets, host, scene, camera, true);
    let stats = host.frame_stats();
    assert!(!stats.truncated && !stats.allocation_failed);
    assert_eq!(stats.invalid_instances, 0);
    let expected = draw(assets, host, scene, camera, false);
    assert_eq!(pixels.len(), expected.len());
    assert!(
        pixels
            .iter()
            .zip(&expected)
            .all(|(a, b)| a.abs_diff(*b) <= 1)
    );
    (pixels, stats)
}
fn collision_alignment(
    scene: &Scene,
    roots: &[Entity],
    model: &engine_assets::StaticModel,
) -> Result<(), String> {
    type Part = ([f32; 3], [f32; 3]);
    // Independent authored box inventory, including every nested glass panel.
    let parts: &[&[Part]] = &[
        &[([0., -0.08, 0.], [1., 0.08, 1.])],
        &[([0., 1.6, 0.], [1., 1.6, 0.09])],
        &[
            ([-0.8, 1.2, 0.], [0.2, 1.2, 0.09]),
            ([0.8, 1.2, 0.], [0.2, 1.2, 0.09]),
            ([0., 2.8, 0.], [1., 0.4, 0.09]),
        ],
        &[
            ([-0.8, 1.6, 0.], [0.2, 0.8, 0.09]),
            ([0.8, 1.6, 0.], [0.2, 0.8, 0.09]),
            ([0., 0.4, 0.], [1., 0.4, 0.09]),
            ([0., 2.8, 0.], [1., 0.4, 0.09]),
            ([0., 1.6, 0.02], [0.025, 0.8, 0.12]),
        ],
        &[([0., 1.6, 0.], [0.6, 0.8, 0.025])],
        &[([0.55, 1.15, 0.], [0.55, 1.15, 0.04])],
        &[([0., 0.25, 0.], [1., 0.25, 0.12])],
    ];
    fn bounds(matrix: Mat4, center: [f32; 3], half: [f32; 3]) -> (Vec3, Vec3) {
        let center = matrix.transform_point3(Vec3::from(center));
        let half = matrix.x_axis.truncate().abs() * half[0]
            + matrix.y_axis.truncate().abs() * half[1]
            + matrix.z_axis.truncate().abs() * half[2];
        (center - half, center + half)
    }
    let mut expected = vec![(Vec3::new(-10., -0.32, -10.), Vec3::new(10., -0.16, 10.))];
    for root in roots {
        let entity = Mat4::from_cols_array_2d(&scene.world_matrix(*root).unwrap());
        for instance in model.graph.instances() {
            let matrix = entity * Mat4::from_cols_array_2d(&instance.transform);
            for (center, half) in parts[instance.primitive] {
                expected.push(bounds(matrix, *center, *half));
            }
        }
    }
    for entity in scene.entities() {
        if let Some(collider) = scene.collider(entity) {
            let matrix = Mat4::from_cols_array_2d(&scene.world_matrix(entity).unwrap());
            let actual = bounds(matrix, [0.; 3], collider.half_extents());
            let Some(index) = expected.iter().position(|(min, max)| {
                (actual.0 - min).abs().max_element() < 1e-4
                    && (actual.1 - max).abs().max_element() < 1e-4
            }) else {
                return Err(format!("Unmatched collider {entity:?}: {actual:?}"));
            };
            expected.swap_remove(index);
        }
    }
    if expected.is_empty() {
        Ok(())
    } else {
        Err("Visible boxes lack matching collision".into())
    }
}
fn walk(scene: &Scene, x: f32) -> [f32; 3] {
    let mut physics = engine_physics::PhysicsWorld::from_scene(scene, [x, 0.91, 4.5]);
    assert_eq!(physics.static_collider_count(), 343);
    for _ in 0..120 {
        physics.move_character([0., 0., -2.5], Duration::from_secs_f32(1. / 60.));
    }
    physics.position()
}

#[test]
#[ignore = "explicit DX12 modular-kit proof; UBE_KIT_ROOT and UBE_KIT_OUT required"]
fn modular_kit_workers_pixels_and_collision() {
    let path = PathBuf::from(std::env::var_os("UBE_KIT_ROOT").expect("kit root"));
    let out = PathBuf::from(std::env::var_os("UBE_KIT_OUT").expect("kit evidence"));
    std::fs::create_dir(&out).unwrap();
    let root = AssetRoot::discover(Some(&path)).unwrap();
    let packed = root.is_packed();
    let mut scene =
        crate::load_scene_from_asset_root(&root, "scenes/modular-kit.scene.json").unwrap();
    assert_eq!(scene.entities().len(), 348);
    let registry = AssetRegistry::scan(&root).unwrap();
    let mut assets = RuntimeAssets::new(root, registry, AssetServerConfig::default()).unwrap();
    let mut host = HeadlessAssetHost::new().unwrap();
    let baseline = host.stats(0).pool_live;
    assert!(host.capture(&[], &Camera::default(), 0, 640, true).is_err());
    assert!(
        host.capture(&[], &Camera::default(), 4097, 640, true)
            .is_err()
    );
    let roots: Vec<Entity> = scene
        .entities()
        .into_iter()
        .filter(|e| {
            scene
                .model(*e)
                .is_some_and(|m| m.as_str().contains("ModularBuilding"))
        })
        .collect();
    assert_eq!(roots.len(), 2);
    assets.live.sync(&scene, &mut assets.server);
    let first = assets.live.entry_handle(roots[0]).unwrap();
    let alias = assets.live.entry_handle(roots[1]).unwrap();
    assert_eq!(first.key(), alias.key());
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        assets.server.commit(
            CommitBudget {
                bytes: 2048,
                time: Duration::from_millis(3),
            },
            &mut RuntimeUploader {
                renderer: &mut host,
            },
        );
        if assets.server.stats().pending == 0 {
            break;
        }
        assert!(Instant::now() < deadline, "{:?}", assets.server.stats());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(assets.server.state(&first), Some(AssetState::Ready));
    assert_eq!(assets.server.stats().ready, 2);
    let cpu = assets.server.with_ready(&first, Clone::clone).unwrap();
    assert_eq!(cpu.meshes.len(), 7);
    assert_eq!(cpu.graph.nodes().len(), 87);
    assert_eq!(cpu.graph.instances().len(), 85);
    // Independent authored landmarks, counts and bounds (not the generator's output).
    for (name, position) in [
        ("floor_2_2_-2", [2., 6.4, -2.]),
        ("right_1_-2", [3., 3.2, 2.]),
        ("glass_right_1_-2", [3., 3.2, 2.]),
        ("door_hinge", [-0.55, 0.05, 3.]),
    ] {
        let node = cpu.graph.node_named(name).unwrap();
        let matrix = cpu.graph.node_world(node).unwrap();
        for i in 0..3 {
            assert!((matrix[3][i] - position[i]).abs() < 1e-5);
        }
    }
    let mut counts = [0usize; 7];
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for instance in cpu.graph.instances() {
        counts[instance.primitive] += 1;
        let matrix = Mat4::from_cols_array_2d(&instance.transform);
        for v in &cpu.meshes[instance.primitive].vertices {
            let p = matrix.transform_point3(Vec3::from(v.position));
            min = min.min(p);
            max = max.max(p);
        }
    }
    assert_eq!(counts, [27, 2, 1, 21, 21, 1, 12]);
    collision_alignment(&scene, &roots, &cpu).unwrap();
    let mut misplaced = scene.clone();
    let glass = misplaced
        .entities()
        .into_iter()
        .find(|e| {
            misplaced
                .collider(*e)
                .is_some_and(|c| c.half_extents() == [0.6, 0.8, 0.025])
        })
        .unwrap();
    let mut moved = misplaced.local_transform(glass).unwrap();
    moved.translation[0] += 0.25;
    misplaced.try_set_local_transform(glass, moved).unwrap();
    assert!(collision_alignment(&misplaced, &roots, &cpu).is_err());
    let edge = 3.0 + 0.02 + 0.12; // Facade plus projecting window mullion, in metres.
    assert!((min - Vec3::new(-edge, -0.16, -edge)).abs().max_element() < 1e-4);
    assert!((max - Vec3::new(edge, 6.9, edge)).abs().max_element() < 1e-4);
    let weak = std::sync::Arc::downgrade(&cpu.meshes[0].material);
    drop(cpu);

    let overview = Camera::new([16., 15., 24.], [0., 2.2, 0.]).with_settings(
        engine_core::CameraConfig {
            vertical_fov_degrees: 60.,
            ..Default::default()
        }
        .try_into()
        .unwrap(),
    );
    let close = Camera::new([-4., 1.3, 6.], [-4., 1.3, 2.5]);
    let (closed, stats) = reference(&assets, &mut host, &scene, &overview);
    assert_eq!(stats.draw_calls, 49);
    assert_eq!(stats.triangles, 5304);
    assert_eq!(stats.examined_instances, 270);
    assert_eq!(stats.staged_draws, 270);
    assert!(
        closed
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[..3] != [0, 0, 0])
            .count()
            > 10000
    );
    let (door_closed, _) = reference(&assets, &mut host, &scene, &close);
    let closed_position = walk(&scene, -4.);
    assert!(
        closed_position[2] > 3.2 && closed_position[1] > 0.7,
        "{closed_position:?}"
    );
    let hinge = scene
        .entities()
        .into_iter()
        .find(|e| scene.parent(*e) == Some(roots[0]) && scene.collider(*e).is_none())
        .unwrap();
    let angle = -std::f32::consts::FRAC_PI_2;
    let pose_matrix =
        Mat4::from_translation(Vec3::new(-0.55, 0.05, 0.)) * Mat4::from_rotation_y(angle);
    let mut pose = engine_core::ModelPose::new();
    pose.set_local("door_hinge", pose_matrix.to_cols_array_2d())
        .unwrap();
    scene.try_set_model_pose(roots[0], pose).unwrap();
    scene
        .try_set_local_transform(
            hinge,
            engine_scene::Transform::default()
                .with_translation([-0.55, 0.05, 3.])
                .with_rotation_y(angle),
        )
        .unwrap();
    assets.refresh_live_poses(&scene);
    assert_eq!(assets.live.pose_stats().resolved, 1);
    let (opened, _) = reference(&assets, &mut host, &scene, &overview);
    let (door_opened, _) = reference(&assets, &mut host, &scene, &close);
    assert!(
        door_closed
            .as_chunks::<4>()
            .0
            .iter()
            .zip(door_opened.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count()
            > 100
    );
    let open_position = walk(&scene, -4.);
    assert!(
        open_position[2] < 2.5 && open_position[1] > 0.7,
        "{open_position:?}"
    );
    let glass_position = walk(&scene, -6.);
    assert!(
        glass_position[2] > 3.2,
        "window collision {glass_position:?}"
    );
    for (name, pixels) in [
        ("overview-closed", &closed),
        ("overview-open", &opened),
        ("door-closed", &door_closed),
        ("door-open", &door_opened),
    ] {
        std::fs::write(out.join(format!("{name}.rgba")), pixels).unwrap();
    }
    let server_id = first.key().server_id();
    drop((first, alias));
    assets.clear(&mut RuntimeUploader {
        renderer: &mut host,
    });
    host.wait().unwrap();
    assert_eq!(
        assets.server.stats().cpu_bytes + assets.server.stats().gpu_bytes,
        0
    );
    assert_eq!(host.stats(server_id).managed_models, 0);
    assert_eq!(host.stats(server_id).pool_live, baseline);
    assert!(weak.upgrade().is_none());
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"packed":packed,"unique_ready_models":2,"scene_model_instances":3,
        "building_primitives":7,"building_nodes":87,"building_instances":85,"total_instances":270,
        "overview_draw_calls":stats.draw_calls,"triangles":stats.triangles,"colliders":343,
        "independent_landmarks_and_bounds":true,"all_colliders_aligned":true,"misplaced_collider_rejected":true,
        "reference_comparisons":4,"door_pose_independent":true,
        "closed_player":closed_position,"open_player":open_position,"glass_player":glass_position,
        "width":960,"height":640,"window_created":false,"output_device_opened":false,
        "managed_cleanup":true})).unwrap()).unwrap();
    println!(
        "MODULAR_KIT_NATIVE_PASS packed={packed} draws={} instances=270",
        stats.draw_calls
    );
}
