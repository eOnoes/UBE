use super::*;
use crate::{ComponentError, ComponentRecord, LayerMask, Transform};
#[test]
fn navigation_obstacle_is_protected_persistent_and_generation_checked() {
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default());
    let id = scene.entity_ref(e).unwrap();
    let value = NavObstacle {
        layers: CollisionLayers {
            member: LayerMask::PROP,
            collides_with: LayerMask::NPC,
        },
        ..Default::default()
    };
    scene.try_set_nav_obstacle(e, Some(value)).unwrap();
    assert!(scene.insert_component(e, value).is_err());
    assert!(scene.component_mut::<NavObstacle>(e).is_none());
    assert!(scene.remove_component::<NavObstacle>(e).is_none());
    let document = scene.to_document().unwrap();
    let saved = serde_json::to_vec(&document).unwrap();
    let restored = Scene::from_document(&serde_json::from_slice(&saved).unwrap()).unwrap();
    assert_eq!(
        restored.nav_obstacle(id.resolved(&restored).unwrap()),
        Some(&value)
    );
    assert_eq!(restored.to_document().unwrap(), document);
    scene.try_set_nav_obstacle(e, None).unwrap();
    assert_eq!(scene.nav_obstacles().count(), 0);
    scene.despawn(e);
    let replacement = scene.spawn(Transform::default());
    assert!(scene.try_set_nav_obstacle(e, Some(value)).is_err());
    assert!(scene.nav_obstacle(replacement).is_none());
}
#[test]
fn navigation_obstacle_world_volume_follows_parent_affine_transform() {
    let mut scene = Scene::new();
    let parent = scene.spawn(
        Transform::default()
            .with_translation([3., 0., 4.])
            .with_rotation_y(std::f32::consts::FRAC_PI_2)
            .with_scale(2.),
    );
    let child = scene.spawn(Transform::default().with_translation([1., 0., 0.]));
    scene.set_parent(child, Some(parent)).unwrap();
    let value = NavObstacle {
        half_extents: [0.5, 1., 0.25],
        ..Default::default()
    };
    scene.try_set_nav_obstacle(child, Some(value)).unwrap();
    let actual = value
        .world_bounds(scene.world_matrix(child).unwrap())
        .unwrap();
    let expected = [[2.5, 0., 1.], [3.5, 4., 3.]];
    for (a, b) in actual
        .into_iter()
        .flatten()
        .zip(expected.into_iter().flatten())
    {
        assert!((a - b).abs() < 0.00001, "{a} != {b}");
    }
    scene
        .try_set_local_transform(parent, Transform::default())
        .unwrap();
    assert_ne!(
        value
            .world_bounds(scene.world_matrix(child).unwrap())
            .unwrap(),
        actual
    );
    let mut bad = Transform::default().matrix().to_cols_array_2d();
    bad[0][0] = f32::NAN;
    assert!(value.world_bounds(bad).is_err());
    assert!(value.world_bounds([[0.; 4]; 4]).is_err());
    let mut perspective = Transform::default().matrix().to_cols_array_2d();
    perspective[0][3] = 0.1;
    assert!(value.world_bounds(perspective).is_err());
}
#[test]
fn invalid_navigation_obstacle_values_and_registered_world_edits_are_atomic() {
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default());
    scene
        .try_set_nav_obstacle(e, Some(Default::default()))
        .unwrap();
    let before = scene.to_document().unwrap();
    for half in [0., -1., f32::NAN, f32::INFINITY, 10001.] {
        assert!(
            scene
                .try_set_nav_obstacle(
                    e,
                    Some(NavObstacle {
                        half_extents: [half, 1., 1.],
                        ..Default::default()
                    })
                )
                .is_err()
        );
        assert_eq!(scene.to_document().unwrap(), before);
    }
    let registry = scene.component_registry().clone();
    let record = |value: NavObstacle| ComponentRecord {
        type_name: NavObstacle::TYPE_NAME.into(),
        value: serde_json::to_value(value).unwrap(),
    };
    assert!(
        registry
            .prepare_records(vec![record(NavObstacle {
                half_extents: [0.; 3],
                ..Default::default()
            })])
            .is_err()
    );
    let value = NavObstacle {
        enabled: false,
        ..Default::default()
    };
    registry
        .prepare_records(vec![record(value)])
        .unwrap()
        .apply(&mut scene, e)
        .unwrap();
    assert_eq!(scene.nav_obstacle(e), Some(&value));
    let edge = scene.spawn(Transform::default().with_translation([crate::MAX_COORDINATE, 0., 0.]));
    let before = scene.to_document().unwrap();
    assert!(
        registry
            .prepare_records(vec![record(Default::default())])
            .unwrap()
            .apply(&mut scene, edge)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    let mut json = serde_json::to_value(value).unwrap();
    json["unknown"] = true.into();
    assert!(serde_json::from_value::<NavObstacle>(json).is_err());
}
#[test]
fn navigation_obstacle_capacity_is_enforced_for_live_registered_and_loaded_intent() {
    let mut scene = Scene::new();
    let value = NavObstacle {
        enabled: false,
        ..Default::default()
    };
    for _ in 0..MAX_NAV_OBSTACLES {
        let e = scene.spawn(Transform::default());
        scene.try_set_nav_obstacle(e, Some(value)).unwrap();
    }
    let extra = scene.spawn(Transform::default());
    let before = scene.to_document().unwrap();
    assert!(scene.try_set_nav_obstacle(extra, Some(value)).is_err());
    let registry = scene.component_registry().clone();
    assert!(matches!(
        registry
            .prepare_records(vec![ComponentRecord {
                type_name: NavObstacle::TYPE_NAME.into(),
                value: serde_json::to_value(value).unwrap()
            }])
            .unwrap()
            .apply(&mut scene, extra),
        Err(ComponentError::Limit("navigation obstacles"))
    ));
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(
        Scene::from_document(&before)
            .unwrap()
            .nav_obstacles()
            .count(),
        MAX_NAV_OBSTACLES
    );
    let mut oversized = before.clone();
    oversized
        .entities
        .last_mut()
        .unwrap()
        .components
        .push(ComponentRecord {
            type_name: NavObstacle::TYPE_NAME.into(),
            value: serde_json::to_value(value).unwrap(),
        });
    assert!(Scene::from_document(&oversized).is_err());
    assert_eq!(scene.to_document().unwrap(), before);
}

#[test]
fn prefab_navigation_obstacle_overrides_restore_with_stable_identity_and_world_volume() {
    use crate::{PREFAB_FORMAT_VERSION, PrefabDocument, PrefabLibrary, PrefabNode, PrefabNodeData};
    let id = "00000000000000000000000000004001".parse().unwrap();
    let mut library = PrefabLibrary::new(Default::default());
    library
        .insert(&PrefabDocument {
            version: PREFAB_FORMAT_VERSION,
            id,
            nodes: vec![PrefabNode {
                key: "doorway".into(),
                name: "doorway".into(),
                parent: None,
                data: PrefabNodeData {
                    components: vec![ComponentRecord {
                        type_name: NavObstacle::TYPE_NAME.into(),
                        value: serde_json::to_value(NavObstacle::default()).unwrap(),
                    }],
                    ..Default::default()
                },
            }],
            mounts: vec![],
        })
        .unwrap();
    let mut scene = Scene::new();
    let root = scene
        .instantiate_prefab(
            &library.prepare(id).unwrap(),
            Transform::default().with_translation([5., 0., -3.]),
            None,
        )
        .unwrap();
    let reference = scene.prefab_member(root, "nodes/doorway").unwrap();
    let entity = reference.resolved(&scene).unwrap();
    let value = NavObstacle {
        enabled: false,
        half_extents: [0.2, 1., 1.],
        ..Default::default()
    };
    scene.try_set_nav_obstacle(entity, Some(value)).unwrap();
    let bounds = value
        .world_bounds(scene.world_matrix(entity).unwrap())
        .unwrap();
    let document = scene.to_document().unwrap();
    for _ in 0..3 {
        scene = Scene::from_document_with_prefabs(
            &document,
            library.component_registry().clone(),
            &library,
        )
        .unwrap();
        let entity = reference.resolved(&scene).unwrap();
        assert_eq!(scene.nav_obstacle(entity), Some(&value));
        assert_eq!(
            value
                .world_bounds(scene.world_matrix(entity).unwrap())
                .unwrap(),
            bounds
        );
        assert_eq!(scene.to_document().unwrap(), document);
    }
}
