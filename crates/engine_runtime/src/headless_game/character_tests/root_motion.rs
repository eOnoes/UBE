use super::*;
use engine_scene::{BoxCollider, EntityRef, ModelReference};
use serde_json::{Value, json};

/// Add a measured two-meter stride to the shipped worker; keep its original skin and geometry.
fn write_worker(dir: &Path) {
    let glb = include_bytes!("../../../../../assets/models/StreetWorker.glb");
    let json_end = 20 + u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let mut doc: Value = serde_json::from_slice(&glb[20..json_end]).unwrap();
    let mut bytes = glb[json_end + 8..].to_vec();
    let mut append = |values: &[f32], kind: &str| {
        let offset = bytes.len();
        for value in values {
            bytes.extend(value.to_le_bytes());
        }
        let views = doc["bufferViews"].as_array_mut().unwrap();
        let view = views.len();
        views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":bytes.len()-offset}));
        let accessors = doc["accessors"].as_array_mut().unwrap();
        let index = accessors.len();
        let mut accessor = json!({"bufferView":view,"componentType":5126,"count":2,"type":kind});
        if kind == "SCALAR" {
            accessor["min"] = json!([0]);
            accessor["max"] = json!([1]);
        }
        accessors.push(accessor);
        index
    };
    let input = append(&[0., 1.], "SCALAR");
    let output = append(&[0., 0., 0., 0., 0., 2.], "VEC3");
    assert_eq!(doc["nodes"][0]["name"], "RootNode");
    doc["animations"].as_array_mut().unwrap().push(json!({
        "name":"Advance","samplers":[{"input":input,"output":output,"interpolation":"LINEAR"}],
        "channels":[{"sampler":0,"target":{"node":0,"path":"translation"}}]
    }));
    doc["buffers"][0] = json!({"uri":"worker.bin","byteLength":bytes.len()});
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("worker.bin"), bytes).unwrap();
    std::fs::write(dir.join("worker.gltf"), serde_json::to_vec(&doc).unwrap()).unwrap();
    std::fs::write(
        dir.join("worker.gltf.meta"),
        include_bytes!("../../../../../assets/models/StreetWorker.glb.meta"),
    )
    .unwrap();
}

fn level() -> (Scene, EntityRef, EntityRef, EntityRef) {
    let mut scene = Scene::new();
    let mut obstacle = |center, half| {
        let e = scene.spawn(Transform::default().with_translation(center));
        assert!(scene.set_collider(e, Some(BoxCollider::new(half).unwrap())));
        e
    };
    obstacle([0., -0.5, 0.], [10., 0.5, 10.]);
    let wall = obstacle([2.5, 1., 0.], [0.1, 1., 2.]);
    let actor = spawn_test_actor(&mut scene);
    let visual = scene.spawn(
        Transform::default()
            .with_translation([0., -0.9, 0.])
            .with_rotation_y(std::f32::consts::FRAC_PI_2),
    );
    scene.set_parent(visual, Some(actor)).unwrap();
    scene.set_model(visual, Some(ModelReference::new("worker.gltf").unwrap()));
    scene
        .try_set_animator(visual, Some(animator(false)))
        .unwrap();
    let ids = [actor, visual, wall].map(|e| scene.entity_ref(e).unwrap());
    let [actor, visual, wall] = ids;
    (scene, actor, visual, wall)
}

fn animator(enabled: bool) -> Animator {
    let mut a = Animator::new(Playback::clip("Advance", PlaybackMode::Loop));
    if enabled {
        a.root_motion = Some("RootNode".into());
    }
    a
}
fn advance(host: &mut GameHost, ticks: usize) {
    for _ in 0..ticks {
        host.tick().unwrap();
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn root_motion_moves_the_motor_stops_at_walls_and_resumes_after_cold_load() {
    let folder = std::env::temp_dir().join(format!(
        "ube-root-motion-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    let assets = folder.join("assets");
    write_worker(&assets);
    let (scene, body, mesh, wall) = level();
    let open_level = |scene, saves: &SaveHandle| {
        open_with(scene, &folder, saves, |c| c.with_asset_root(&assets))
    };
    let x = |host: &GameHost| {
        host.scene()
            .world_matrix(body.resolved(host.scene()).unwrap())
            .unwrap()[3][0]
    };
    let root_x = |host: &GameHost| {
        let view =
            crate::resources::AssetView::read(&host.app.assets.live, &host.app.assets.server);
        view.node_world(
            host.scene(),
            mesh.resolved(host.scene()).unwrap(),
            "RootNode",
        )
        .unwrap()[3][0]
    };
    let saves = SaveHandle::new();
    let mut host = open_level(scene, &saves);
    advance(&mut host, 15);
    assert!(x(&host).abs() < 0.001);
    assert!(
        root_x(&host) > 0.4,
        "in-place motor with freely animated visual"
    );
    let visual = mesh.resolved(host.scene()).unwrap();
    host.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .try_set_animator(visual, Some(animator(true)))
        .unwrap();
    advance(&mut host, 30);
    let mid = x(&host);
    assert!((0.9..1.01).contains(&mid), "half-second travel {mid}");
    assert!((root_x(&host) - mid).abs() < 0.001);
    let id = saves.save("stride").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        finish(&mut host, &saves, id),
        SaveOutcome::Saved { generation: 1, .. }
    ));
    let saved = x(&host);
    advance(&mut host, 120);
    let stopped = x(&host);
    assert!((1.8..2.37).contains(&stopped), "wall contact {stopped}");
    assert!((root_x(&host) - stopped).abs() < 0.001);
    let capture = |host: &mut GameHost| {
        let frame = host
            .capture_view([2., 1.1, 3.4], [2., 0.85, 0.], 320, 200)
            .unwrap();
        assert!(frame.triangles > 100);
        frame.rgba8
    };
    let blocked_image = capture(&mut host);
    host.shutdown().unwrap();
    let saves = SaveHandle::new();
    let mut fresh = open_level(Scene::new(), &saves);
    let id = saves.load("stride").unwrap();
    fresh.tick().unwrap();
    assert!(matches!(
        finish(&mut fresh, &saves, id),
        SaveOutcome::Loaded { generation: 1, .. }
    ));
    assert_eq!(x(&fresh), saved);
    advance(&mut fresh, 120);
    assert!((x(&fresh) - stopped).abs() < 0.001);
    assert!(
        capture(&mut fresh) == blocked_image,
        "cold continuation changed the rendered worker"
    );
    advance(&mut fresh, 60);
    assert!((x(&fresh) - stopped).abs() < 0.001);
    let sim = fresh.app.simulation.as_mut().unwrap();
    let wall = wall.resolved(sim.scene()).unwrap();
    assert!(sim.scene_mut().despawn(wall));
    fresh
        .app
        .physics
        .as_mut()
        .unwrap()
        .select_player_actor(sim.scene(), Some(body.clone()))
        .unwrap();
    fresh.key(input::InputKey::Space, true).unwrap();
    advance(&mut fresh, 1);
    let first = x(&fresh) - stopped;
    assert!(
        (0.02..0.04).contains(&first),
        "unblocked first step {first}"
    );
    fresh.key(input::InputKey::Space, false).unwrap();
    advance(&mut fresh, 12);
    let matrix = fresh
        .scene()
        .world_matrix(body.resolved(fresh.scene()).unwrap())
        .unwrap();
    assert!(
        matrix[3][1] > 1.15,
        "selected player's jump was lost: {:?}",
        matrix[3]
    );
    assert!((matrix[3][0] - stopped - 13. / 30.).abs() < 0.02);
    assert!(matrix[3][2].abs() < 0.01);
    eprintln!(
        "half-second travel {mid:.4}m, wall stop {stopped:.4}m, first free step {first:.4}m, jump center {:.4}m",
        matrix[3][1]
    );
    fresh.shutdown().unwrap();
    std::fs::remove_dir_all(folder).unwrap();
}
