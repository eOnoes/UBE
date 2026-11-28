use super::*;
use crate::asset_runtime::RuntimeAssets;
use engine_assets::{AssetRegistry, AssetRoot, AssetServerConfig};
use engine_scene::{ColliderShape, CookedMeshKind, MeshColliderReference, MeshColliderSelection};
fn fixture() -> (RuntimeAssets, Scene, EntityRef, ColliderShape) {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let out = base.join("artifacts/phase-5").join(format!(
        "pending-command-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    std::fs::create_dir_all(&out).unwrap();
    std::fs::copy(
        base.join("assets/models/BoxTextured.glb"),
        out.join("new.glb"),
    )
    .unwrap();
    let root = AssetRoot::discover(Some(&out)).unwrap();
    engine_assets::create_metadata(&root, &[]).unwrap();
    let assets = RuntimeAssets::new(
        root.clone(),
        AssetRegistry::scan(&root).unwrap(),
        AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default());
    scene
        .try_set_collider(e, Some(engine_scene::BoxCollider::new([0.25; 3]).unwrap()))
        .unwrap();
    scene.require_resolved_mesh_colliders().unwrap();
    let target = scene.entity_ref(e).unwrap();
    let shape = ColliderShape::CookedMesh {
        source: MeshColliderReference::new(
            "new.glb",
            MeshColliderSelection {
                node: engine_core::ModelNodeSelector::SourceIndex(1),
                primitive: 0,
                kind: CookedMeshKind::ConvexHull,
            },
        )
        .unwrap(),
    };
    (assets, scene, target, shape)
}
#[test]
fn pending_resource_target_removal_never_changes_a_reused_entity_slot() {
    let (mut assets, mut scene, target, shape) = fixture();
    let mut services = GameplayServices::default();
    let before = scene.to_document().unwrap();
    let ticket = services
        .push(Request::Collider(target.clone(), Some(shape), None))
        .unwrap();
    services.commit_with_assets(&mut scene, 1, &mut assets);
    assert_eq!(scene.to_document().unwrap(), before);
    assert!(services.take_events().is_empty());
    assert_eq!(services.pending.len(), 1);
    assert!(!services.resources_loaded(&assets));
    services.push(Request::Despawn(target.clone())).unwrap();
    services
        .push(Request::Spawn(
            Transform::default().with_translation([7., 0., 0.]),
        ))
        .unwrap();
    services.commit_with_assets(&mut scene, 2, &mut assets);
    assert_eq!(services.take_events().len(), 2);
    assert!(target.resolved(&scene).is_none());
    let expected = scene.to_document().unwrap();
    services.commit_with_assets(&mut scene, 3, &mut assets);
    assert_eq!(scene.to_document().unwrap(), expected);
    assert!(services.pending.is_empty());
    let events = services.take_events();
    assert_eq!(events.len(), 1);
    assert!(
        matches!(&events[0],GameEvent::CommandCompleted {ticket:actual,completed_tick:3,result:Err(CommandError::MissingEntity)} if *actual==ticket)
    );
    services.commit_with_assets(&mut scene, 4, &mut assets);
    assert!(services.take_events().is_empty());
}
#[test]
fn resource_queue_is_bounded_and_prepares_only_one_pending_attempt() {
    let (mut assets, mut scene, target, shape) = fixture();
    let mut services = GameplayServices::default();
    for _ in 0..MAX_GAMEPLAY_COMMANDS {
        services
            .push(Request::Collider(target.clone(), Some(shape.clone()), None))
            .unwrap();
    }
    assert_eq!(
        services.push(Request::Spawn(Transform::default())),
        Err(CommandError::QueueFull)
    );
    let before = scene.to_document().unwrap();
    services.commit_with_assets(&mut scene, 1, &mut assets);
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(services.pending.len(), MAX_GAMEPLAY_COMMANDS);
    assert_eq!(
        services
            .pending
            .iter()
            .filter(|(_, r)| matches!(r, Request::Collider(_, _, Some(_))))
            .count(),
        1
    );
    assert!(assets.server.stats().outstanding_jobs <= 1);
    assert!(services.take_events().is_empty());
    services.reset();
    assert!(services.pending.is_empty());
    assert!(services.resources_loaded(&assets));
    services.commit_with_assets(&mut scene, 2, &mut assets);
    assert_eq!(scene.to_document().unwrap(), before);
}
