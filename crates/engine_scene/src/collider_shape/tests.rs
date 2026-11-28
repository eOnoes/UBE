use super::*;
use crate::{BodyMotion, ComponentRecord, ComponentRegistry, RigidBody, Transform};
#[test]
fn rounded_world_validation_rejects_reflection_shear_and_degenerate_dimensions() {
    for shape in [
        ColliderShape::Sphere { radius: 0.5 },
        ColliderShape::Capsule {
            radius: 0.25,
            half_height: 0.5,
        },
    ] {
        for scale in [
            [-1., 1., 1.],
            [0., 0., 0.],
            [1., 2., 1.],
            [f32::INFINITY; 3],
        ] {
            assert!(
                shape
                    .validate_world_matrix(
                        glam::Mat4::from_scale(glam::Vec3::from(scale)).to_cols_array_2d()
                    )
                    .is_err()
            );
        }
        assert!(
            shape
                .validate_world_matrix(glam::Mat4::IDENTITY.to_cols_array_2d())
                .is_ok()
        );
    }
}
#[test]
fn rounded_prefab_validates_final_instance_scale_and_live_source_updates() {
    use crate::{PREFAB_FORMAT_VERSION, PrefabDocument, PrefabLibrary, PrefabNode, PrefabNodeData};
    let mut library = PrefabLibrary::new(Default::default());
    let mut source = PrefabDocument {
        version: PREFAB_FORMAT_VERSION,
        id: "00000000000000000000000000009403".parse().unwrap(),
        nodes: vec![PrefabNode {
            key: "prop".into(),
            name: "round prop".into(),
            parent: None,
            data: PrefabNodeData {
                transform: Transform::default().with_scale(0.0001),
                components: vec![
                    ComponentRecord {
                        type_name: ColliderShape::TYPE_NAME.into(),
                        value: serde_json::to_value(ColliderShape::Sphere { radius: 0.5 }).unwrap(),
                    },
                    ComponentRecord {
                        type_name: RigidBody::TYPE_NAME.into(),
                        value: serde_json::to_value(RigidBody::default()).unwrap(),
                    },
                ],
                ..Default::default()
            },
        }],
        mounts: vec![],
    };
    library.insert(&source).unwrap();
    let plan = library.prepare(source.id).unwrap();
    let mut scene = Scene::new();
    let before = scene.to_document().unwrap();
    scene.take_physics_changes();
    assert!(
        scene
            .instantiate_prefab(&plan, Transform::default(), None)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert!(scene.take_physics_changes().is_empty());
    let root = scene
        .instantiate_prefab(&plan, Transform::default().with_scale(10_000.), None)
        .unwrap();
    let target = scene.prefab_member(root, "nodes/prop").unwrap();
    let document = scene.to_document().unwrap();
    scene = Scene::from_document_with_prefabs(
        &document,
        library.component_registry().clone(),
        &library,
    )
    .unwrap();
    assert_eq!(scene.to_document().unwrap(), document);
    source.nodes[0].data.transform = Transform::default().with_scale(0.0002);
    source.nodes[0].data.components[0].value = serde_json::to_value(ColliderShape::Capsule {
        radius: 0.25,
        half_height: 0.5,
    })
    .unwrap();
    let mut revised = PrefabLibrary::new(Default::default());
    revised.insert(&source).unwrap();
    scene
        .update_prefab_instances(&revised.prepare(source.id).unwrap())
        .unwrap();
    let e = target.resolved(&scene).unwrap();
    assert_eq!(
        scene.collider_shape(e),
        Some(ColliderShape::Capsule {
            radius: 0.25,
            half_height: 0.5
        })
    );
    let document = scene.to_document().unwrap();
    let restored = Scene::from_document_with_prefabs(
        &document,
        revised.component_registry().clone(),
        &revised,
    )
    .unwrap();
    assert_eq!(restored.to_document().unwrap(), document);
    // A valid source change must not validate its new nonuniform transform
    // against the old capsule while assembling the unpublished candidate.
    source.nodes[0].data.transform = Transform::default().with_scale_xyz([0.0002, 0.0004, 0.0002]);
    source.nodes[0].data.collider = Some(BoxCollider::new([0.25; 3]).unwrap());
    source.nodes[0].data.components.remove(0);
    let mut boxes = PrefabLibrary::new(Default::default());
    boxes.insert(&source).unwrap();
    scene
        .update_prefab_instances(&boxes.prepare(source.id).unwrap())
        .unwrap();
    let e = target.resolved(&scene).unwrap();
    assert_eq!(
        scene.collider_shape(e),
        Some(ColliderShape::Box {
            half_extents: [0.25; 3]
        })
    );
    assert!(!scene.has_runtime_component::<ColliderShape>(e));
    let document = scene.to_document().unwrap();
    assert_eq!(
        Scene::from_document_with_prefabs(&document, boxes.component_registry().clone(), &boxes)
            .unwrap()
            .to_document()
            .unwrap(),
        document
    );
}
#[test]
fn rounded_geometry_is_guarded_persistent_and_the_box_adapter_clears_it() {
    let mut s = Scene::new();
    let e = s.spawn(Transform::default());
    s.try_set_collider_shape(e, Some(ColliderShape::Sphere { radius: 0.5 }))
        .unwrap();
    assert!(s.has_collider(e));
    assert!(s.collider(e).is_none());
    s.try_set_rigid_body(e, Some(RigidBody::default())).unwrap();
    s.try_set_body_motion(
        e,
        BodyMotion {
            linear_velocity: [1., 2., 3.],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        s.insert_component(e, ColliderShape::Sphere { radius: 1. })
            .is_err()
    );
    assert!(s.component_mut::<ColliderShape>(e).is_none());
    assert!(s.remove_component::<ColliderShape>(e).is_none());
    s.take_physics_changes();
    s.try_set_collider_shape(e, Some(ColliderShape::Sphere { radius: 0.5 }))
        .unwrap();
    assert!(s.take_physics_changes().is_empty());
    let target = s.entity_ref(e).unwrap();
    let doc = s.to_document().unwrap();
    let mut restored = Scene::from_document(&doc).unwrap();
    let e = target.resolved(&restored).unwrap();
    assert_eq!(restored.to_document().unwrap(), doc);
    assert_eq!(
        restored.collider_shape(e),
        Some(ColliderShape::Sphere { radius: 0.5 })
    );
    assert!(!restored.set_collider(e, None));
    assert!(restored.set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap())));
    assert!(!restored.has_runtime_component::<ColliderShape>(e));
    assert!(restored.collider(e).is_some());
    restored.try_set_rigid_body(e, None).unwrap();
    assert!(restored.set_collider(e, None));
    assert!(!restored.has_collider(e));
}
#[test]
fn malformed_and_conflicting_geometry_records_reject_before_publication() {
    let mut s = Scene::new();
    let e = s.spawn(Transform::default());
    let registry = ComponentRegistry::new();
    for value in [
        serde_json::json!({"kind":"sphere","radius":-1}),
        serde_json::json!({"kind":"capsule","radius":1,"half_height":-1}),
        serde_json::json!({"kind":"sphere","radius":1,"unknown":1}),
        serde_json::json!({"kind":"box","half_extents":[1,1,1],"unknown":1}),
    ] {
        assert!(
            registry
                .prepare_records(vec![ComponentRecord {
                    type_name: ColliderShape::TYPE_NAME.into(),
                    value
                }])
                .is_err()
        );
    }
    s.set_collider(e, Some(BoxCollider::new([1.; 3]).unwrap()));
    let before = s.to_document().unwrap();
    s.take_physics_changes();
    let records = vec![ComponentRecord {
        type_name: ColliderShape::TYPE_NAME.into(),
        value: serde_json::to_value(ColliderShape::Sphere { radius: 1. }).unwrap(),
    }];
    assert!(
        registry
            .prepare_records(records.clone())
            .unwrap()
            .apply(&mut s, e)
            .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
    assert!(s.take_physics_changes().is_empty());
    s.set_collider(e, None);
    s.take_physics_changes();
    registry
        .prepare_records(records)
        .unwrap()
        .apply(&mut s, e)
        .unwrap();
    assert_eq!(s.take_physics_changes().len(), 1);
    registry
        .prepare_records(vec![])
        .unwrap()
        .apply(&mut s, e)
        .unwrap();
    assert!(!s.has_collider(e));
    assert_eq!(s.take_physics_changes().len(), 1);
}
#[test]
fn rounded_geometry_validates_ancestor_edits_even_without_a_body() {
    let mut s = Scene::new();
    let parent = s.spawn(Transform::default());
    let child = s.spawn(Transform::default());
    s.set_parent(child, Some(parent)).unwrap();
    s.try_set_collider_shape(
        child,
        Some(ColliderShape::Capsule {
            radius: 0.25,
            half_height: 0.5,
        }),
    )
    .unwrap();
    let before = s.to_document().unwrap();
    s.take_physics_changes();
    assert!(
        s.try_set_local_transform(parent, Transform::default().with_scale_xyz([2., 1., 1.]))
            .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
    assert!(s.take_physics_changes().is_empty());
    s.set_collider(parent, Some(BoxCollider::new([1.; 3]).unwrap()));
    s.try_set_rigid_body(parent, Some(RigidBody::default()))
        .unwrap();
    s.take_physics_changes();
    let before = s.to_document().unwrap();
    let world = glam::Mat4::from_scale(glam::Vec3::new(2., 1., 1.)).to_cols_array_2d();
    assert!(
        s.try_publish_body_frames(&[crate::BodyFrame {
            entity: parent,
            world,
            motion: Default::default()
        }])
        .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
    assert!(s.take_physics_changes().is_empty());
    s.try_set_local_transform(parent, Transform::default().with_scale(2.))
        .unwrap();
    assert!(s.take_physics_changes().entities().any(|e| e == child));
}
