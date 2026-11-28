use super::*;
use engine_scene::{
    ColliderShape, CookedMeshKind, MeshColliderReference, MeshColliderSelection, RigidBody,
};

fn resized(original: &[u8], scale: f32) -> Vec<u8> {
    let len = u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
    let mut doc: serde_json::Value = serde_json::from_slice(&original[20..20 + len]).unwrap();
    doc["nodes"][1].as_object_mut().unwrap().remove("matrix");
    doc["nodes"][1]["scale"] = serde_json::json!([scale, scale, scale]);
    let mut json = serde_json::to_vec(&doc).unwrap();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut bytes = original[..12].to_vec();
    bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"JSON");
    bytes.extend_from_slice(&json);
    bytes.extend_from_slice(&original[20 + len..]);
    let total = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&total.to_le_bytes());
    bytes
}
#[test]
fn prefab_source_update_uses_new_mesh_bounds_and_preserves_external_game_state() {
    let mut w = World::new(false, false);
    let original = fs::read(w.f.root.path().join("b.glb")).unwrap();
    fs::write(w.f.root.path().join("b.glb"), resized(&original, 100.)).unwrap();
    let meta = w.f.root.path().join("b.glb.meta");
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
    metadata["settings"]["cook"] = serde_json::json!({"collision":"both"});
    fs::write(meta, serde_json::to_vec(&metadata).unwrap()).unwrap();
    let e = w.scene.spawn(Transform::default().with_scale(100.));
    w.scene.set_parent(e, Some(w.members[0])).unwrap();
    w.scene
        .try_set_collider_shape(
            e,
            Some(ColliderShape::CookedMesh {
                source: MeshColliderReference::new(
                    "b.glb",
                    MeshColliderSelection {
                        node: engine_core::ModelNodeSelector::SourceIndex(1),
                        primitive: 0,
                        kind: CookedMeshKind::ConvexHull,
                    },
                )
                .unwrap(),
            }),
        )
        .unwrap();
    w.scene
        .try_set_rigid_body(e, Some(RigidBody::default()))
        .unwrap();
    w.r = RuntimeAssets::new(
        w.f.root.clone(),
        AssetRegistry::scan(&w.f.root).unwrap(),
        AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            development_cook_cache: Some(w.f.dir.join("cache")),
            ..Default::default()
        },
    )
    .unwrap();
    // Deliberate CPU publication test: explicit definition reload, no native
    // events/GPU. The separate GameHost proof exercises the real watcher.
    w.r.watched = WatchedWorld::new(true);
    w.r.live.scoped_live = true;
    w.r.server
        .register_prefab_loader(w.scene.component_registry().clone());
    enrich_scene(&mut w.scene, w.r.registry()).unwrap();
    w.definition = w.r.server.load(AssetRequest::Id {
        id: w.doc.id,
        path_hint: "door.prefab.json".into(),
    });
    let mut sink = Sink::default();
    w.settle(&mut sink, true);
    let before = w.scene.to_document().unwrap();
    let roots = w.roots;
    let members = w.members;
    let external = w.scene.entity_ref(e).unwrap();
    let old_shape = w.scene.collider_shape(e).unwrap();
    w.scene
        .insert_component(
            w.members[0],
            Health {
                current: 65,
                maximum: 100,
            },
        )
        .unwrap();
    w.scene
        .insert_runtime_component(w.members[0], Transient(42, w.members[1]))
        .unwrap();
    // Old cached half5000 * new parent3 would wrongly reject (>10000).
    // The freshly cooked half0.5 * child100 * parent3 is valid half150.
    fs::write(w.f.root.path().join("b.glb"), resized(&original, 1.)).unwrap();
    w.doc.nodes[0].data.transform = Transform::default().with_scale(3.);
    w.maximum(200);
    w.refresh();
    w.settle(&mut sink, true);
    assert_ne!(w.scene.to_document().unwrap(), before);
    assert_eq!(w.roots, roots);
    assert_eq!(w.members, members);
    assert_eq!(external.resolved(&w.scene), Some(e));
    assert_eq!(w.scene.parent(e), Some(w.members[0]));
    assert_eq!(w.scene.collider_shape(e).unwrap(), old_shape);
    assert_eq!(
        w.health(0),
        Health {
            current: 65,
            maximum: 200
        }
    );
    assert_eq!(
        w.scene.component::<Transient>(w.members[0]),
        Some(&Transient(42, w.members[1]))
    );
    assert!(w.scene.mesh_colliders_resolved());
    let physics = engine_physics::PhysicsWorld::from_scene(&w.scene, [100_000., 2., 0.]);
    assert_eq!(physics.dynamic_body_count(), 1);
    let hit = physics
        .queries()
        .raycast([-1000., 0., 0.], [1., 0., 0.], 2000., Default::default())
        .unwrap()
        .unwrap();
    assert!((hit.distance - 850.).abs() < 0.01, "{hit:?}");
    assert_eq!(hit.entity, external);
}
