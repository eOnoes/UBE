//! Same handle and graph layout, different immutable CPU revision during work.
use super::*;
use engine_assets::{
    AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServerConfig, AssetState, AssetUploader,
    CommitBudget, Decoded, ReloadState, ResidentAsset, UploadAllowance, UploadStep,
};
use engine_scene::{ColliderShape, MeshColliderReference, Scene, Transform};
use std::collections::VecDeque;
struct Backend;
impl AssetUploader for Backend {
    fn step(
        &mut self,
        _: AssetKey,
        _: &AssetPayload,
        _: UploadAllowance,
    ) -> Result<UploadStep, String> {
        Ok(UploadStep {
            bytes: 0,
            reused_bytes: 0,
            pending_gpu_bytes: 0,
            ready: Some(ResidentAsset {
                token: 1,
                gpu_bytes: 0,
            }),
        })
    }
    fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
}
fn cooked(scale: f32, mode: CollisionCookMode) -> StaticModel {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models/BoxTextured.glb");
    let mut model = engine_assets::load_static_gltf(path).unwrap();
    for mesh in &mut model.meshes {
        for vertex in &mut mesh.vertices {
            vertex.position = vertex.position.map(|v| v * scale);
        }
    }
    decode_model(
        &encode_model(
            model,
            ModelCookOptions {
                collision: mode,
                ..Default::default()
            },
            4 * 1024 * 1024,
        )
        .unwrap(),
        4 * 1024 * 1024,
    )
    .unwrap()
    .model
}
fn tick(server: &mut AssetServer) {
    server.commit(
        CommitBudget {
            bytes: 4096,
            time: Duration::from_millis(10),
        },
        &mut Backend,
    );
}
fn distance(scene: &Scene) -> f32 {
    let world = engine_physics::PhysicsWorld::from_scene(scene, [0., 10., 10.]);
    let hit = world
        .queries()
        .raycast([-2., 0., 0.], [1., 0., 0.], 10., Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(hit.entity, scene.entity_ref(scene.entities()[0]).unwrap());
    hit.distance
}
fn revision_race(invalid: bool) {
    let initial = cooked(1., CollisionCookMode::Both);
    let mut replacement = cooked(
        2.,
        if invalid {
            CollisionCookMode::Trimesh
        } else {
            CollisionCookMode::Both
        },
    );
    assert_eq!(initial.graph.nodes(), replacement.graph.nodes());
    assert_eq!(initial.graph.instances(), replacement.graph.instances());
    // A loader may reuse unchanged hierarchy metadata while replacing buffers.
    // Retain even its layout token, not merely equal node values.
    replacement.graph = initial.graph.clone();
    let layout = initial.graph.layout_id();
    assert_eq!(layout, replacement.graph.layout_id());
    let selection = MeshColliderSelection {
        node: ModelNodeSelector::SourceIndex(1),
        primitive: 0,
        kind: CookedMeshKind::ConvexHull,
    };
    let working = Arc::new(PreparedMeshCollider::from_model(&initial, &selection).unwrap());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let root = AssetRoot::select(Some(&path), None, &path, &path).unwrap();
    let mut server = AssetServer::new(
        root,
        AssetRegistry::default(),
        AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let versions = Mutex::new(VecDeque::from([initial, replacement]));
    server.register_loader::<StaticModel>(move |_| {
        Ok(Decoded::new(
            versions
                .lock()
                .unwrap()
                .pop_front()
                .expect("exactly two model revisions"),
            1024 * 1024,
            0,
        ))
    });
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    let reference = MeshColliderReference::new("revision.ubem", selection).unwrap();
    scene
        .try_set_resolved_mesh_collider(entity, reference, working)
        .unwrap();
    scene.require_resolved_mesh_colliders().unwrap();
    let before = scene.to_document().unwrap();
    let old_identity = match scene.collider_shape(entity).unwrap() {
        ColliderShape::CookedMesh { source } => source.resolved_identity(),
        _ => unreachable!(),
    };
    assert!((distance(&scene) - 1.5).abs() < 0.001);
    let mut leases = crate::mesh_runtime::MeshLeases::default();
    let mut work = MeshWork::default();
    // Drop order releases the barrier before work joins, including on failure.
    let gate = work.pause_completion();
    leases
        .sync(&scene, &mut server, false, None, false)
        .unwrap();
    let handle = leases.entries.get(&entity).unwrap().handle.clone();
    let stable_key = handle.key();
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        tick(&mut server);
        assert!(
            !leases
                .refresh(&mut scene, &server, true, &mut work)
                .unwrap()
        );
        if let Some(success) = gate.ready() {
            assert!(success);
            break;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(1));
    }
    let old_revision = server.ready_revision(&handle).unwrap();
    assert_eq!(scene.to_document().unwrap(), before);
    server.reload(&handle).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while server.reload_state(&handle) != Some(ReloadState::Applied) {
        tick(&mut server);
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(1));
    }
    let new_revision = server.ready_revision(&handle).unwrap();
    assert_ne!(old_revision, new_revision);
    assert_eq!(handle.key(), stable_key);
    assert_eq!(
        server.with_ready(&handle, |model| model.graph.layout_id()),
        Some(layout)
    );
    assert_eq!(server.state(&handle), Some(AssetState::Ready));
    // Old completed native result is still held while the unchanged-layout new
    // revision enters staging. It must not make the old job current again.
    assert!(
        !leases
            .refresh(&mut scene, &server, true, &mut work)
            .unwrap()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert!((distance(&scene) - 1.5).abs() < 0.001);
    gate.release();
    let end = Instant::now() + Duration::from_secs(10);
    let error = loop {
        tick(&mut server);
        match leases.refresh(&mut scene, &server, true, &mut work) {
            Ok(true) => break None,
            Err(error) => break Some(error),
            Ok(false) => {}
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(1));
    };
    let actual = distance(&scene);
    let identity = match scene.collider_shape(entity).unwrap() {
        ColliderShape::CookedMesh { source } => source.resolved_identity(),
        _ => unreachable!(),
    };
    if invalid {
        assert!(error.unwrap().contains("convex cook unavailable"));
        assert_eq!(identity, old_identity);
        assert_eq!(scene.to_document().unwrap(), before);
        assert!((actual - 1.5).abs() < 0.001);
    } else {
        assert!(error.is_none());
        assert_ne!(identity, old_identity);
        assert!((actual - 1.).abs() < 0.001);
    }
    leases.clear();
    drop(scene);
    drop(handle);
    work.shutdown().unwrap();
    server.clear_and_wait(&mut Backend).unwrap();
    assert_eq!(leases.budget.stats().unwrap().charged_native_bytes, 0);
    assert_eq!(
        (
            server.stats().cpu_bytes,
            server.stats().live,
            server.stats().outstanding_jobs
        ),
        (0, 0, 0)
    );
    println!(
        "MESH_SOURCE_REVISION_CASE {}",
        serde_json::json!({"passed":true,"invalid_replacement":invalid,"graph_layout_unchanged":true,
        "asset_handle_unchanged":true,"old_revision":old_revision,"new_revision":new_revision,"old_completed_result_held_until_new_revision_ready":true,
        "native_ray_distance":actual,"working_scene_preserved_while_pending":true,"old_geometry_retained_on_failure":invalid,"shutdown_zero":true})
    );
}
#[test]
fn unchanged_graph_new_cpu_revision_discards_old_completed_native_result() {
    revision_race(false);
}
#[test]
fn unchanged_graph_invalid_cpu_revision_preserves_working_scene_and_query_geometry() {
    revision_race(true);
}
