use crate::*;
use std::sync::Arc;

fn pose() -> ModelPose {
    let mut pose = ModelPose::new();
    pose.set_local(
        "door",
        glam::Mat4::from_translation(glam::Vec3::X).to_cols_array_2d(),
    )
    .unwrap();
    pose
}
fn complete() -> (Scene, Entity) {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    assert!(scene.set_model(entity, Some(ModelReference::new("box.glb").unwrap())));
    scene
        .try_set_material(
            entity,
            Some(MaterialReference::new("paint.material.json").unwrap()),
        )
        .unwrap();
    scene.try_set_model_pose(entity, pose()).unwrap();
    assert!(scene.set_collider(entity, Some(BoxCollider::new([1., 2., 3.]).unwrap())));
    (scene, entity)
}

#[test]
fn builtin_reads_and_four_type_joins_borrow_the_same_typed_values() {
    let (mut scene, entity) = complete();
    let other = scene.spawn(Transform::default());
    scene.set_model(other, Some(ModelReference::new("other.glb").unwrap()));
    assert!(std::ptr::eq(
        scene.model(entity).unwrap(),
        scene.component::<ModelReference>(entity).unwrap()
    ));
    assert!(std::ptr::eq(
        scene.material(entity).unwrap(),
        scene.component::<MaterialReference>(entity).unwrap()
    ));
    assert!(Arc::ptr_eq(
        scene.model_pose_handle(entity).unwrap(),
        scene.component::<Arc<ModelPose>>(entity).unwrap()
    ));
    assert_eq!(
        scene.collider(entity),
        scene.component::<BoxCollider>(entity).copied()
    );
    let stats = scene
        .for_each_component4::<ModelReference, MaterialReference, Arc<ModelPose>, BoxCollider>(
            |actual, model, material, pose, collider| {
                assert_eq!(actual, entity);
                assert_eq!(model.as_str(), "box.glb");
                assert_eq!(material.as_str(), "paint.material.json");
                assert!(!pose.is_empty());
                assert_eq!(collider.half_extents(), [1., 2., 3.]);
            },
        );
    assert_eq!(
        stats,
        QueryStats {
            candidates: 1,
            probes: 4,
            matched: 1
        }
    );
    assert_eq!(
        scene
            .for_each_component::<ModelReference>(|_, _| {})
            .matched,
        2
    );
    let metadata: Vec<_> = scene
        .component_registry()
        .descriptors()
        .filter(|descriptor| descriptor.policy == ComponentPolicy::EngineOwned)
        .collect();
    assert_eq!(metadata.len(), 4);
    assert!(metadata.iter().all(|descriptor| {
        descriptor
            .inspection
            .fields
            .iter()
            .all(|field| field.kind == ComponentFieldKind::ReadOnly)
    }));
}

#[test]
fn generic_writes_cannot_bypass_validated_engine_setters() {
    #[derive(Clone)]
    struct Health(u32);
    impl Component for Health {
        const TYPE_NAME: &'static str = "test.health";
    }
    let (mut scene, entity) = complete();
    scene.take_physics_changes();
    scene.insert_runtime_component(entity, Health(7)).unwrap();
    let before = scene.to_document().unwrap();
    assert!(scene.component_mut::<ModelReference>(entity).is_none());
    assert!(scene.runtime_component_mut::<BoxCollider>(entity).is_none());
    assert!(
        scene
            .remove_component::<MaterialReference>(entity)
            .is_none()
    );
    assert!(matches!(
        scene.insert_component(entity, ModelReference::new("bad.glb").unwrap()),
        Err(ComponentError::EngineOwned(_))
    ));
    assert!(matches!(
        scene.insert_runtime_component(entity, BoxCollider::new([9.; 3]).unwrap()),
        Err(ComponentError::EngineOwned(_))
    ));
    let mut called = false;
    assert_eq!(
        scene.for_each_component2_mut::<ModelReference, Health>(|_, _, _| called = true),
        Err(ComponentError::EngineOwned(ModelReference::TYPE_NAME))
    );
    assert!(!called);
    assert_eq!(scene.runtime_component::<Health>(entity).unwrap().0, 7);
    assert!(scene.take_physics_changes().is_empty());
    assert_eq!(scene.to_document().unwrap(), before);
    scene
        .for_each_component_mut::<Health>(|_, health| health.0 += 1)
        .unwrap();
    assert_eq!(scene.runtime_component::<Health>(entity).unwrap().0, 8);
}

#[test]
fn builtin_serialization_keeps_legacy_fields_without_duplicate_records() {
    let (scene, entity) = complete();
    let document = scene.to_document().unwrap();
    let saved = &document.entities[0];
    assert_eq!(saved.model.as_deref(), Some("box.glb"));
    assert_eq!(saved.material.as_deref(), Some("paint.material.json"));
    assert_eq!(saved.model_pose, pose());
    assert_eq!(saved.collider, scene.collider(entity));
    assert!(saved.components.is_empty());
    for version in [4, 5] {
        let mut doc = document.clone();
        doc.version = version;
        if version < 5 {
            doc.identity = None;
            for entity in &mut doc.entities {
                entity.persistent_id = None;
            }
        }
        let loaded = Scene::from_document(&doc).unwrap();
        let current = loaded.entities()[0];
        assert_eq!(loaded.model(current), scene.model(entity));
        assert_eq!(loaded.collider(current), scene.collider(entity));
        assert_eq!(loaded.model_pose(current), scene.model_pose(entity));
        assert_eq!(loaded.to_document().unwrap(), document);
    }
}

#[test]
fn same_asset_identity_and_equal_pose_retain_token_replacement_releases_it() {
    let (mut scene, entity) = complete();
    let id = engine_core::AssetId::random().unwrap();
    scene.set_model(
        entity,
        Some(ModelReference::new("box.glb").unwrap().with_id(id)),
    );
    scene.try_set_model_pose(entity, pose()).unwrap();
    let token = scene.model_pose_handle(entity).unwrap().clone();
    let weak = Arc::downgrade(&token);
    scene.set_model(
        entity,
        Some(ModelReference::new("renamed.glb").unwrap().with_id(id)),
    );
    scene.try_set_model_pose(entity, pose()).unwrap();
    assert!(Arc::ptr_eq(
        &token,
        scene.model_pose_handle(entity).unwrap()
    ));
    drop(token);
    scene.set_model(
        entity,
        Some(ModelReference::new("replacement.glb").unwrap()),
    );
    assert!(scene.model_pose_handle(entity).is_none());
    assert!(weak.upgrade().is_none());
    assert!(scene.material(entity).is_some());
    scene.set_model(entity, None);
    assert!(scene.material(entity).is_none());
    assert!(scene.collider(entity).is_some());
}

#[test]
fn physics_changes_despawn_and_reused_slots_track_builtin_lifetime() {
    let (mut scene, child) = complete();
    let parent = scene.spawn(Transform::default());
    scene.set_parent(child, Some(parent)).unwrap();
    scene.take_physics_changes();
    let collider = scene.collider(child);
    scene.set_collider(child, collider);
    assert!(scene.take_physics_changes().is_empty());
    scene.set_local_transform(parent, Transform::default().with_translation([2., 0., 0.]));
    assert_eq!(
        scene.take_physics_changes().entities().collect::<Vec<_>>(),
        vec![child]
    );
    assert!(scene.despawn(child));
    assert_eq!(
        scene.take_physics_changes().entities().collect::<Vec<_>>(),
        vec![child]
    );
    let replacement = scene.spawn(Transform::default());
    assert_eq!(replacement.index(), child.index());
    assert_ne!(replacement.generation(), child.generation());
    assert!(!scene.has_component::<ModelReference>(replacement));
    assert!(!scene.has_component::<BoxCollider>(replacement));
    assert!(scene.model(child).is_none());
    assert!(scene.model_pose(child).is_none());
    assert!(scene.collider(child).is_none());
    assert_eq!(
        scene
            .for_each_component::<ModelReference>(|_, _| {})
            .matched,
        0
    );
}

#[test]
fn registry_cannot_override_or_decode_engine_owned_components() {
    let mut registry = ComponentRegistry::new();
    assert_eq!(
        registry.register_runtime::<ModelReference>(Default::default(), |_| Ok(())),
        Err(ComponentError::EngineOwned(ModelReference::TYPE_NAME))
    );
    assert_eq!(
        registry.register_serde::<BoxCollider>(Default::default(), |_| Ok(())),
        Err(ComponentError::EngineOwned(BoxCollider::TYPE_NAME))
    );
    assert!(matches!(
        registry.prepare_records(vec![ComponentRecord {
            type_name: ModelReference::TYPE_NAME.into(),
            value: ComponentValue::Null
        }]),
        Err(ComponentError::EngineOwned(_))
    ));
}
