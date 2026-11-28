use engine::{AppConfig, BoxCollider, ModelReference, Scene, Transform};

#[test]
fn public_hierarchy_keeps_world_and_caches_branch_updates_before_recursive_removal() {
    use engine::{KeepTransform, MAX_HIERARCHY_DEPTH, WorldTransformStats};
    let mut scene = Scene::new();
    let parent = scene.spawn(Transform::default().with_translation([10., 0., 0.]));
    let child = scene.spawn(Transform::default().with_translation([2., 0., 0.]));
    scene
        .set_parent_with_mode(child, Some(parent), KeepTransform::World)
        .unwrap();
    assert!((scene.world_matrix(child).unwrap()[3][0] - 2.).abs() < 1e-5);
    let stats: WorldTransformStats = scene.update_world_transforms();
    assert_eq!(stats.pending, 0);
    assert_eq!(scene.hierarchy_depth(child), Some(1));
    assert_eq!(MAX_HIERARCHY_DEPTH, 64);
    assert_eq!(scene.children(parent).unwrap(), [child]);
    assert_eq!(scene.despawn_recursive(parent), 2);
    assert!(scene.entities().is_empty());
}

#[test]
fn application_builds_and_controls_a_scene_through_the_facade() {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    assert!(scene.set_model(
        entity,
        Some(ModelReference::new("assets/models/BoxTextured.glb").unwrap())
    ));
    scene.set_local_transform(
        entity,
        Transform::default().with_translation([1.0, 0.0, 0.0]),
    );
    let collider = BoxCollider::new([0.5, 0.5, 0.5]).unwrap();
    assert!(scene.set_collider(entity, Some(collider)));
    assert_eq!(scene.collider(entity), Some(collider));

    let config = AppConfig::new("Public API test")
        .with_scene(scene)
        .with_footstep_sound_path("assets/audio/footstep.wav")
        .with_scene_update(move |scene, _| {
            assert!(scene.set_local_transform(
                entity,
                Transform::default().with_translation([2.0, 0.0, 0.0])
            ));
        });

    drop(config);
}

#[test]
fn facade_exposes_validated_scene_mutations() {
    use engine::{MAX_COORDINATE, MAX_SCALE, SceneMutationError};
    let mut scene = Scene::new();
    let entity = scene.try_spawn(Transform::default()).unwrap();
    assert!(
        scene
            .try_spawn(Transform::default().with_translation([MAX_COORDINATE * 2.0, 0.0, 0.0]))
            .is_err()
    );
    assert!(
        scene
            .try_set_local_transform(entity, Transform::default().with_scale(MAX_SCALE * 2.0))
            .is_err()
    );
    scene.despawn(entity);
    assert_eq!(
        scene.try_set_local_transform(entity, Transform::default()),
        Err(SceneMutationError::MissingEntity)
    );
}

#[test]
fn invalid_character_settings_fail_before_native_startup() {
    use engine::CharacterConfig;
    use std::error::Error;
    let result = engine::run(
        AppConfig::new("Invalid settings").with_character(CharacterConfig {
            capsule_radius: f32::NAN,
            ..CharacterConfig::default()
        }),
    );
    let error = result.unwrap_err();
    assert!(
        error
            .source()
            .unwrap()
            .to_string()
            .contains("capsule_radius")
    );
}

#[test]
fn invalid_pointer_settings_fail_before_native_startup() {
    use engine::{InputMap, PointerSettings};
    use std::error::Error;
    let map = InputMap::default().with_pointer_settings(PointerSettings {
        sensitivity: f32::NAN,
        invert_y: false,
    });
    let error = engine::run(AppConfig::new("Invalid input").with_input_map(map)).unwrap_err();
    assert!(error.source().unwrap().to_string().contains("sensitivity"));
}
