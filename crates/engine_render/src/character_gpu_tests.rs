use super::*;
use crate::model::TexturedModel;
use engine_assets::{
    AssetRoot, StaticModel,
    rig::{AnimatedModel, RigPose, load_animated_gltf},
};
use glam::{Mat4, Vec3};
use std::{path::Path, sync::Arc};

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn street_worker_streams_in_chunks_and_managed_actors_match_direct_upload() {
    use std::fs;
    let temp = std::env::temp_dir().join(format!(
        "ube-worker-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    fs::create_dir(&temp).unwrap();
    fs::create_dir(temp.join("models")).unwrap();
    let file = temp.join("models/StreetWorker.glb");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    fs::copy(path.join("models/StreetWorker.glb"), &file).unwrap();
    let meta = path.join("models/StreetWorker.glb.meta");
    fs::copy(&meta, file.with_extension("glb.meta")).unwrap();
    let root = AssetRoot::discover(Some(&temp)).unwrap();
    #[cfg(feature = "development-cook")]
    let pack = {
        use engine_assets::{
            pack::{PackInput, PackKind, write_pack},
            rig::codec,
        };
        let pack = temp.join("worker.ubepak");
        let model = load_animated_gltf(&root, "models/StreetWorker.glb").unwrap();
        let input = PackInput {
            path: "models/StreetWorker.glb".into(),
            kind: PackKind::Model,
            metadata: serde_json::from_slice(&fs::read(meta).unwrap()).unwrap(),
            bytes: codec::encode(model, Default::default(), 30, 128 << 20).unwrap(),
        };
        write_pack(&mut fs::File::create(&pack).unwrap(), [Ok(input)]).unwrap();
        pack
    };
    verify_streamed_worker(root, Some(&file));
    fs::remove_file(&file).unwrap();
    fs::remove_file(file.with_extension("glb.meta")).unwrap();
    fs::remove_dir(temp.join("models")).unwrap();
    #[cfg(feature = "development-cook")]
    {
        verify_streamed_worker(AssetRoot::discover(Some(&pack)).unwrap(), None);
        fs::remove_file(pack).unwrap();
    }
    fs::remove_dir(temp).unwrap();
}

fn verify_streamed_worker(root: AssetRoot, source: Option<&Path>) {
    use engine_assets::{
        AssetRegistry, AssetServer, AssetServerConfig, AssetState, CommitBudget, ReloadState,
    };
    use std::time::{Duration, Instant};
    let mut server = AssetServer::new(
        root.clone(),
        AssetRegistry::scan(&root).unwrap(),
        AssetServerConfig::default(),
    )
    .unwrap();
    let handle = server.load::<Arc<AnimatedModel>>("models/StreetWorker.glb");
    let alias = server.load::<Arc<AnimatedModel>>("models/StreetWorker.glb");
    assert_eq!(alias.key(), handle.key());
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let baseline = host.state.models.len();
    let end = Instant::now() + Duration::from_secs(30);
    let mut writes = 0;
    let mut transferred = 0;
    // Cuts through vertices and through 24-byte skin records.
    let budget = CommitBudget {
        bytes: 4092,
        time: Duration::from_millis(25),
    };
    while server.state(&handle) == Some(AssetState::Pending) {
        assert!(Instant::now() < end);
        let report = server.commit(budget, &mut host);
        assert!(report.uploaded_bytes <= budget.bytes);
        transferred += report.uploaded_bytes + report.reused_bytes;
        writes += usize::from(report.uploaded_bytes > 0);
        std::thread::yield_now();
    }
    assert_eq!(server.state(&handle), Some(AssetState::Ready));
    let resident = server.resident(&handle).unwrap();
    let model = server.with_ready(&handle, Arc::clone).unwrap();
    assert!(writes > 2 && transferred >= model.weight_bytes());
    assert_eq!(transferred, resident.gpu_bytes);
    let server_id = handle.key().server_id();
    assert_eq!(
        host.state
            .managed_resource_stats(server_id)
            .logical_gpu_bytes,
        resident.gpu_bytes
    );
    let mut actors = Vec::new();
    let mut direct = Vec::new();
    for (name, phase) in [("Walk", 0.24), ("Death", 0.95)] {
        let clip = model.resolve_clip(&name.into()).unwrap();
        let pose = model
            .sample_pose(Some(clip), phase * model.clips()[clip].duration_seconds)
            .unwrap();
        actors.push(
            host.instantiate_character(resident.token as usize, &pose)
                .unwrap(),
        );
        let id = host.add_character(model.clone()).unwrap();
        host.pose_character(id, &pose).unwrap();
        direct.push(id);
    }
    let camera = Camera::new([0., 1.4, 4.], [0., 0.85, 0.]);
    let capture = pair(&mut host, [actors[0], actors[1]], &camera);
    assert!(capture.triangles > 100);
    assert!(capture.rgba8 == pair(&mut host, [direct[0], direct[1]], &camera).rgba8);
    // Keep both managed and directly uploaded palettes alive across attachment changes.
    for mode in [
        engine_core::AntiAliasing::Msaa4,
        engine_core::AntiAliasing::Fxaa,
        engine_core::AntiAliasing::Off,
    ] {
        host.set_anti_aliasing(mode).unwrap();
        let rendered = pair(&mut host, [actors[0], actors[1]], &camera);
        assert!(rendered.rgba8 == pair(&mut host, [direct[0], direct[1]], &camera).rgba8);
        if mode == engine_core::AntiAliasing::Off {
            assert!(rendered.rgba8 == capture.rgba8);
        }
    }
    if let Some(file) = source {
        std::fs::write(file, b"invalid replacement GLB").unwrap();
        server.reload(&handle).unwrap();
        while server.reload_state(&handle) == Some(ReloadState::Pending) {
            assert!(Instant::now() < end);
            server.commit(budget, &mut host);
            std::thread::yield_now();
        }
        assert!(matches!(
            server.reload_state(&handle),
            Some(ReloadState::Failed(_))
        ));
        assert_eq!(server.resident(&handle), Some(resident));
        assert!(capture.rgba8 == pair(&mut host, [actors[0], actors[1]], &camera).rgba8);
    }
    println!(
        "{} {writes} transfer commits, {transferred} bytes, {} weight bytes",
        if root.is_packed() { "pack" } else { "source" },
        model.weight_bytes()
    );
    let palette_bytes = host.state.models[&actors[0]].gpu_bytes;
    // The four worker meshes share exactly the same joint order and inverse binds.
    assert_eq!(palette_bytes, crate::skinning::PALETTE_BYTES as usize);
    assert_eq!(
        host.state
            .managed_resource_stats(server_id)
            .logical_gpu_bytes,
        resident.gpu_bytes + 2 * palette_bytes
    );
    assert!(host.remove_character(actors[0]));
    assert_eq!(
        host.state
            .managed_resource_stats(server_id)
            .logical_gpu_bytes,
        resident.gpu_bytes + palette_bytes
    );
    server.clear_and_wait(&mut host).unwrap();
    assert!(!host.remove_character(actors[1]));
    assert_eq!(
        host.state
            .managed_resource_stats(server_id)
            .logical_gpu_bytes,
        0
    );
    for actor in direct {
        assert!(host.remove_character(actor));
    }
    assert_eq!(host.state.models.len(), baseline);
    host.wait().unwrap();
}

fn cpu_reference(host: &mut HeadlessAssetHost, source: &AnimatedModel, pose: &RigPose) -> usize {
    let mut meshes = Vec::new();
    for instance in source.geometry().graph.instances() {
        let mut mesh = source.geometry().meshes[instance.primitive].clone();
        let palette = source
            .skin(instance.node)
            .map(|_| source.joint_palette(pose, instance.node).unwrap());
        for (i, v) in mesh.vertices.iter_mut().enumerate() {
            let matrix = if let Some(palette) = &palette {
                let w = source.influences(instance.primitive).unwrap()[i];
                (0..4).fold(Mat4::ZERO, |m, j| {
                    m + palette[w.joints[j] as usize] * w.weights[j]
                })
            } else {
                pose.node_world(instance.node).unwrap()
            };
            v.position = matrix.transform_point3(v.position.into()).to_array();
            v.normal = matrix
                .inverse()
                .transpose()
                .transform_vector3(v.normal.into())
                .normalize()
                .to_array();
            for tangent in [&mut v.tangent, &mut v.tangent_1] {
                if tangent[3] == 0. {
                    continue;
                }
                let n = Vec3::from(v.normal);
                let t = matrix.transform_vector3(glam::Vec4::from(*tangent).truncate());
                *tangent = (t - n * n.dot(t))
                    .normalize_or_zero()
                    .extend(tangent[3] * matrix.determinant().signum())
                    .to_array();
            }
        }
        meshes.push(mesh);
    }
    let reference = StaticModel::from_meshes(meshes).unwrap();
    let gpu = TexturedModel::from_asset(
        &host.device,
        &host.queue,
        &host.geometry,
        &reference,
        &mut host.state.resources,
    )
    .unwrap();
    host.state.store_model(gpu).unwrap()
}

fn pair(
    host: &mut HeadlessAssetHost,
    indices: [usize; 2],
    camera: &Camera,
) -> crate::CapturedFrame {
    let items = indices
        .into_iter()
        .enumerate()
        .map(|(i, model_index)| RenderItem {
            material_override: None,
            model_index,
            pose: None,
            transform: Mat4::from_translation(Vec3::new(if i == 0 { -1.6 } else { 1. }, 0., 0.))
                .to_cols_array_2d(),
        })
        .collect::<Vec<_>>();
    host.capture_scene(camera, &items, 320, 200, [0., 0., 0., 1.])
        .unwrap()
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn independent_gpu_skins_match_cpu_reference_in_the_ordinary_render_pass() {
    let root = AssetRoot::discover(Some(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine_assets/tests/fixtures"),
    ))
    .unwrap();
    let asset = Arc::new(load_animated_gltf(&root, "two-skins.gltf").unwrap());
    let bind = asset.sample_pose(None, 0.).unwrap();
    let reach = asset.sample_pose(Some(0), 0.8).unwrap();
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let left = host.add_character(asset.clone()).unwrap();
    let right = host.instantiate_character(left, &reach).unwrap();
    assert_eq!(
        host.state.models[&left].primitives[0].mesh.vertex_buffer,
        host.state.models[&right].primitives[0].mesh.vertex_buffer
    );
    let left_cpu = cpu_reference(&mut host, &asset, &bind);
    let right_cpu = cpu_reference(&mut host, &asset, &reach);
    for (x, z) in [(0., 5.), (11., 8.), (6., 18.)] {
        let camera = Camera::new([x, 1., z], [x, 1., 0.]);
        let gpu = pair(&mut host, [left, right], &camera);
        let reference = pair(&mut host, [left_cpu, right_cpu], &camera);
        let differences = gpu
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(reference.rgba8.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differences, 0, "camera x={x}");
        assert!(
            gpu.rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[0] > 8)
                .count()
                > 70
        );
    }
    let view = Camera::new([0., 1., 5.], [0., 1., 0.]);
    let before = pair(&mut host, [left, right], &view);
    let wrong = load_animated_gltf(&root, "two-skins.gltf")
        .unwrap()
        .sample_pose(None, 0.)
        .unwrap();
    assert!(host.pose_character(left, &wrong).is_err());
    assert!(pair(&mut host, [left, right], &view).rgba8 == before.rgba8);
    host.pose_character(left, &reach).unwrap();
    let after = pair(&mut host, [left, right], &view);
    assert!(after.rgba8 == pair(&mut host, [right_cpu, right_cpu], &view).rgba8);
    let mut changed = [0; 2];
    for (i, (a, b)) in before
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .zip(after.rgba8.as_chunks::<4>().0.iter())
        .enumerate()
    {
        if a != b {
            changed[usize::from(i % 320 >= 160)] += 1;
        }
    }
    assert!(changed[0] > 100);
    assert_eq!(changed[1], 0);
    let total = host.state.models[&left].gpu_bytes + host.state.models[&right].gpu_bytes;
    let actor_bytes = host.state.models[&right].gpu_bytes;
    assert!(host.remove_character(left));
    assert_eq!(host.state.models[&right].gpu_bytes, total - actor_bytes);
    assert!(!host.remove_character(left_cpu));
    assert!(pair(&mut host, [right, right], &view).rgba8 == after.rgba8);
    assert!(host.remove_character(right));
    host.wait().unwrap();
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn nonuniform_joint_transforms_light_the_mesh_like_the_cpu_inverse_transpose() {
    let flat = nonuniform_skin_capture(false);
    let mapped = nonuniform_skin_capture(true);
    let changed = flat
        .iter()
        .zip(&mapped)
        .filter(|(a, b)| a.abs_diff(**b) > 4)
        .count();
    assert!(
        changed > 300,
        "tilted tangent-space normal changed {changed} color channels"
    );
}

fn nonuniform_skin_capture(mapped: bool) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine_assets/tests/fixtures/two-skins.gltf");
    let mut doc: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    doc["nodes"][0]["children"] = serde_json::json!([1, 3]);
    doc["materials"] =
        serde_json::json!([{"pbrMetallicRoughness":{"metallicFactor":0.,"roughnessFactor":0.6}}]);
    doc["meshes"][0]["primitives"][0]["material"] = serde_json::json!(0);
    if mapped {
        let buffers = doc["buffers"].as_array_mut().unwrap();
        let buffer = buffers.len();
        // Three UVs: (0,0), (1,0), (0,1), each encoded as two little-endian floats.
        buffers.push(serde_json::json!({"byteLength":24,"uri":"data:application/octet-stream;base64,AAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/"}));
        let views = doc["bufferViews"].as_array_mut().unwrap();
        let view = views.len();
        views.push(serde_json::json!({"buffer":buffer,"byteLength":24}));
        let accessors = doc["accessors"].as_array_mut().unwrap();
        let uv = accessors.len();
        accessors.push(
            serde_json::json!({"bufferView":view,"componentType":5126,"count":3,"type":"VEC2"}),
        );
        doc["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"] = serde_json::json!(uv);
        // One constant RGB normal texel (221,164,207).
        doc["images"] = serde_json::json!([{"uri":"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGO4u+Q8AASyAlEasp6KAAAAAElFTkSuQmCC"}]);
        doc["textures"] = serde_json::json!([{"source":0}]);
        doc["materials"][0]["normalTexture"] = serde_json::json!({"index":0});
    }
    doc["nodes"][4]["rotation"] = serde_json::json!(glam::Quat::from_rotation_y(0.4).to_array());
    doc["nodes"][5]["rotation"] = serde_json::json!(glam::Quat::from_rotation_x(-0.66).to_array());
    doc["nodes"][5]["scale"] = serde_json::json!([1.35, 0.72, 0.53]);
    let dir = std::env::temp_dir().join(format!("ube-gpu-skin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("nonuniform.gltf");
    std::fs::write(&file, serde_json::to_vec(&doc).unwrap()).unwrap();
    let asset = Arc::new(
        load_animated_gltf(&AssetRoot::discover(Some(&dir)).unwrap(), "nonuniform.gltf").unwrap(),
    );
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
    if mapped {
        let mesh = &asset.geometry().meshes[0];
        assert!(mesh.material.normal_texture.is_some());
        #[cfg(feature = "development-cook")]
        assert!(mesh.vertices[0].tangent[3].abs() > 0.9);
    }
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let actor = host.add_character(asset.clone()).unwrap();
    let pose = asset.sample_pose(Some(0), 0.35).unwrap();
    host.pose_character(actor, &pose).unwrap();
    let cpu = cpu_reference(&mut host, &asset, &pose);
    // Look directly at the skinned primitive after its joints have rotated.
    let p = asset
        .joint_palette(&pose, asset.geometry().graph.node_named("Mesh A").unwrap())
        .unwrap();
    let mesh = &asset.geometry().meshes[0];
    let w = asset.influences(0).unwrap();
    let points = mesh.indices[0..3]
        .iter()
        .map(|&index| {
            let v = mesh.vertices[index as usize].position;
            let w = w[index as usize];
            (0..4)
                .map(|j| p[w.joints[j] as usize].transform_point3(v.into()) * w.weights[j])
                .sum::<Vec3>()
        })
        .collect::<Vec<_>>();
    let center = (points[0] + points[1] + points[2]) / 3.;
    let front = (points[1] - points[0])
        .cross(points[2] - points[0])
        .normalize();
    let camera = Camera::new((center + front * 4.).into(), center.into());
    let direction = p[w[0].joints[0] as usize]
        .inverse()
        .transpose()
        .transform_vector3(Vec3::Z)
        .normalize();
    let mut lighting = engine_scene::Scene::new();
    let light = lighting.spawn(engine_scene::Transform {
        rotation: glam::Quat::from_rotation_arc(Vec3::Z, direction).to_array(),
        ..Default::default()
    });
    lighting
        .try_set_light(
            light,
            Some(engine_scene::SceneLight::Directional {
                color: [1.; 3],
                intensity: 0.75,
            }),
        )
        .unwrap();
    lighting.update_world_transforms();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&lighting, &camera));
    let a = pair(&mut host, [actor, actor], &camera);
    let b = pair(&mut host, [cpu, cpu], &camera);
    assert!(
        b.rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 8)
            .count()
            > 100
    );
    let differences = a
        .rgba8
        .iter()
        .zip(&b.rgba8)
        .filter(|(x, y)| x.abs_diff(**y) > 1)
        .count();
    assert_eq!(differences, 0);
    host.wait().unwrap();
    a.rgba8
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn animated_sun_shadow_matches_cpu_deformed_silhouette_in_two_poses() {
    for cascades in [false, true] {
        check_posed_caster(Some(cascades));
    }
}
#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn animated_flashlight_shadow_matches_cpu_deformed_silhouette_in_two_poses() {
    check_posed_caster(None);
}
fn check_posed_caster(sun_cascades: Option<bool>) {
    use engine_scene::{Scene, SceneLight, Transform};
    let root = AssetRoot::discover(Some(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
    ))
    .unwrap();
    let model = Arc::new(load_animated_gltf(&root, "models/StreetWorker.glb").unwrap());
    let mut host = HeadlessAssetHost::with_render_settings(
        Default::default(),
        engine_core::RenderSettings {
            flashlight_shadow: sun_cascades.is_none(),
            sun_shadow: sun_cascades.map(|cascades| engine_core::SunShadowSettings {
                // At 7.1 m the wall lies in the overlap of the middle and far maps.
                distance: if cascades { 7.1 } else { 6. },
                cascades,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    let camera = Camera::new([0., 1., 3.], [0., 1., 0.]);
    let mut scene = Scene::new();
    if sun_cascades.is_none() {
        let lamp = scene.spawn(
            Transform::default()
                .with_translation([6.8, 0., 0.4])
                .with_rotation_y(2.0_f32.atan()),
        );
        scene
            .try_set_light(
                lamp,
                Some(SceneLight::Spot {
                    color: [1.; 3],
                    intensity: 90.,
                    range: 16.,
                    inner_degrees: 20.,
                    outer_degrees: 38.,
                    camera_relative: true,
                }),
            )
            .unwrap();
    }
    let sun = scene.spawn(Transform::default().with_rotation_y(2.0_f32.atan()));
    scene
        .try_set_light(
            sun,
            Some(SceneLight::Directional {
                color: [1.; 3],
                intensity: if sun_cascades.is_some() { 1. } else { 0. },
            }),
        )
        .unwrap();
    scene.update_world_transforms();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &camera));
    let mut wall = StaticModel::placeholder();
    wall.meshes[0].material = Arc::new(engine_assets::MaterialData {
        metallic_factor: 0.,
        ..Default::default()
    });
    let mesh = TexturedModel::from_asset(
        &host.device,
        &host.queue,
        &host.geometry,
        &wall,
        &mut host.state.resources,
    )
    .unwrap();
    let receiver = RenderItem {
        model_index: host.state.store_model(mesh).unwrap(),
        material_override: None,
        pose: None,
        transform: Mat4::from_scale_rotation_translation(
            Vec3::new(7., 5., 0.1),
            glam::Quat::IDENTITY,
            Vec3::new(0., 1., -0.05),
        )
        .to_cols_array_2d(),
    };
    let actor = host.add_character(model.clone()).unwrap();
    let empty = host
        .capture_scene(&camera, &[receiver], 240, 240, [0.; 4])
        .unwrap();
    let mut frames = Vec::new();
    for (name, fraction) in [("Walk", 0.25), ("Death", 0.9)] {
        let clip = model.resolve_clip(&name.into()).unwrap();
        let pose = model
            .sample_pose(Some(clip), fraction * model.clips()[clip].duration_seconds)
            .unwrap();
        host.pose_character(actor, &pose).unwrap();
        let cpu = cpu_reference(&mut host, &model, &pose);
        let mut views = Vec::new();
        for id in [actor, cpu] {
            let item = RenderItem {
                model_index: id,
                material_override: None,
                pose: None,
                transform: Mat4::from_translation(Vec3::new(3.4, 0., 1.7)).to_cols_array_2d(),
            };
            let shot = host
                .capture_scene(&camera, &[receiver, item], 240, 240, [0.; 4])
                .unwrap();
            assert_eq!(shot.draw_calls, 1, "only the wall is in camera view");
            let stats = if sun_cascades.is_some() {
                shot.sun_shadow
            } else {
                shot.flashlight_shadow
            };
            assert!(stats.triangles > 100);
            views.push(shot.rgba8);
        }
        let changed = views[0]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(empty.rgba8.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a[0].abs_diff(b[0]) > 10)
            .count();
        let mismatch = views[0]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(views[1].as_chunks::<4>().0.iter())
            .filter(|(a, b)| a[0].abs_diff(b[0]) > 1)
            .count();
        assert!(changed > 75, "{name}: {changed} shadow pixels");
        assert!(
            mismatch <= 6,
            "{name}: {mismatch} CPU/GPU silhouette mismatches"
        );
        println!(
            "sun_cascades={sun_cascades:?} {name} produced {changed} shadow pixels and {mismatch} CPU-reference mismatches"
        );
        frames.push(views.remove(0));
    }
    assert!(
        frames[0]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(frames[1].as_chunks::<4>().0.iter())
            .filter(|(a, b)| a[0].abs_diff(b[0]) > 5)
            .count()
            > 75
    );
}

#[test]
#[ignore = "GPU pixel selection on a moving skinned mesh"]
fn inspector_pick_follows_the_posed_silhouette() {
    let root = AssetRoot::discover(Some(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine_assets/tests/fixtures"),
    ))
    .unwrap();
    let model = Arc::new(load_animated_gltf(&root, "two-skins.gltf").unwrap());
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let actor = host.add_character(model.clone()).unwrap();
    let item = RenderItem {
        model_index: actor,
        material_override: None,
        pose: None,
        transform: Mat4::IDENTITY.to_cols_array_2d(),
    };
    let camera = Camera::new([0., 1., 4.], [0., 1., 0.]);
    let items = [item];
    let clear = [0., 0., 0., 1.];
    let size = [320, 200];
    let render = |h: &mut HeadlessAssetHost, items: &[RenderItem]| {
        h.capture_scene(&camera, items, size[0], size[1], clear)
            .unwrap()
            .rgba8
    };
    let background = render(&mut host, &[]);
    let bind = render(&mut host, &items);
    let reach = model.sample_pose(Some(0), 0.8).unwrap();
    host.pose_character(actor, &reach).unwrap();
    let posed = render(&mut host, &items);
    let mut samples = [None, None];
    for (i, ((a, b), bg)) in bind
        .as_chunks::<4>()
        .0
        .iter()
        .zip(posed.as_chunks::<4>().0.iter())
        .zip(background.as_chunks::<4>().0.iter())
        .enumerate()
    {
        if a != bg && b == bg {
            samples[0] = Some(i);
        }
        if a == bg && b != bg {
            samples[1] = Some(i);
        }
    }
    for (i, hit) in samples.into_iter().zip([None, Some(0)]) {
        let i = u32::try_from(i.expect("pose must change silhouette")).unwrap();
        assert_eq!(
            host.pick_item(
                &camera,
                crate::RenderItems::Plain(&items),
                size,
                [i % size[0], i / size[0]]
            )
            .unwrap(),
            hit
        );
    }
}

#[cfg(feature = "development-cook")]
#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn vertex_paint_on_skinned_gltf_survives_a_source_free_pack() {
    use engine_assets::pack::{PackInput, PackKind, write_pack};
    use serde_json::json;
    use std::fs;

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine_assets/tests/fixtures");
    let temp = std::env::temp_dir().join(format!(
        "ube-painted-skin-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    fs::create_dir(&temp).unwrap();
    let root = AssetRoot::discover(Some(&temp)).unwrap();
    let path = temp.join("actor.gltf");
    let mut doc: serde_json::Value =
        serde_json::from_slice(&fs::read(fixtures.join("two-skins.gltf")).unwrap()).unwrap();
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let original = load_animated_gltf(&root, "actor.gltf").unwrap();
    let colors = [255, 32, 80, 255, 32, 255, 80, 255, 80, 32, 255, 255u8];
    fs::write(temp.join("paint.bin"), colors).unwrap();
    doc["buffers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"byteLength":12,"uri":"paint.bin"}));
    let views = doc["bufferViews"].as_array_mut().unwrap();
    let view = views.len();
    views.push(json!({"buffer":1,"byteLength":12}));
    let accessors = doc["accessors"].as_array_mut().unwrap();
    let color = accessors.len();
    accessors.push(
        json!({"bufferView":view,"type":"VEC4","count":3,"componentType":5121,"normalized":true}),
    );
    doc["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = json!(color);
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    engine_assets::create_metadata(&root, &[]).unwrap();
    let load = |root: &AssetRoot| load_animated_gltf(root, "actor.gltf").unwrap();
    let painted = load(&root);
    let bytes =
        engine_assets::rig::codec::encode(load(&root), Default::default(), 30, 4 << 20).unwrap();
    assert_eq!(bytes[8], 7);
    let pack = temp.join("actor.pak");
    let entry = PackInput {
        path: "actor.gltf".into(),
        kind: PackKind::Model,
        metadata: serde_json::from_slice(&fs::read(temp.join("actor.gltf.meta")).unwrap()).unwrap(),
        bytes,
    };
    write_pack(&mut fs::File::create(&pack).unwrap(), [Ok(entry)]).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_file(temp.join("paint.bin")).unwrap();
    let cooked = load(&AssetRoot::discover(Some(&pack)).unwrap());
    assert_eq!(cooked.clips().len(), painted.clips().len());
    let camera = Camera::new([0., 1., 5.], [0., 1., 0.]);
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let mut draw = |asset: AnimatedModel| {
        let pose = asset.sample_pose(Some(0), 0.8).unwrap();
        let mesh = host.add_character(Arc::new(asset)).unwrap();
        let actor = host.instantiate_character(mesh, &pose).unwrap();
        pair(&mut host, [mesh, actor], &camera).rgba8
    };
    let baseline = draw(original);
    let loose = draw(painted);
    let packed = draw(cooked);
    assert!(
        baseline
            .as_chunks::<4>()
            .0
            .iter()
            .zip(loose.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count()
            > 50
    );
    assert!(
        loose == packed,
        "painted bind and animated actor images changed in the pack"
    );
    fs::remove_file(temp.join("actor.gltf.meta")).unwrap();
    fs::remove_file(pack).unwrap();
    fs::remove_dir(&temp).unwrap();
}
