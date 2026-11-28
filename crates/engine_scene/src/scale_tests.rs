use super::*;
use serde_json::json;

#[test]
fn legacy_uniform_scales_migrate_to_xyz_and_nonuniform_content_requires_version_five() {
    for version in 1..=5 {
        let value = json!({"version":version,"entities":[{"id":7,"parent":null,"model":null,
            "transform":{"translation":[1,2,3],"rotation":[0,0,0,1],"scale":2}}]});
        let document: SceneDocument = serde_json::from_value(value.clone()).unwrap();
        let scene = Scene::from_document(&document).unwrap();
        let entity = scene.entities()[0];
        assert_eq!(scene.local_transform(entity).unwrap().scale, [2.; 3]);
        let saved = scene.to_document().unwrap();
        let encoded = serde_json::to_value(&saved).unwrap();
        assert_eq!(encoded["version"], 5);
        assert_eq!(
            encoded["entities"][0]["transform"]["scale"],
            json!([2., 2., 2.])
        );
        assert_eq!(
            Scene::from_document(&serde_json::from_value(encoded).unwrap())
                .unwrap()
                .world_matrix(entity),
            scene.world_matrix(entity)
        );
        let mut axes = value;
        axes["entities"][0]["transform"]["scale"] = json!([2, 3, 4]);
        let document: SceneDocument = serde_json::from_value(axes).unwrap();
        if version < 5 {
            assert!(
                Scene::from_document(&document)
                    .unwrap_err()
                    .to_string()
                    .contains("per-axis scale requires scene format version 5")
            );
        } else {
            assert_eq!(
                Scene::from_document(&document)
                    .unwrap()
                    .local_transform(entity)
                    .unwrap()
                    .scale,
                [2., 3., 4.]
            );
        }
    }
}

#[test]
fn every_axis_is_validated_before_mutation_and_uniform_helpers_still_splat() {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    let before = scene.to_document().unwrap();
    for axis in 0..3 {
        for invalid in [0., -1., f32::NAN, f32::INFINITY, MAX_SCALE * 2.] {
            let mut axes = [1.; 3];
            axes[axis] = invalid;
            let transform = Transform::default().with_scale_xyz(axes);
            assert!(scene.try_spawn(transform).is_err());
            assert!(scene.try_set_local_transform(entity, transform).is_err());
            assert_eq!(scene.to_document().unwrap(), before);
        }
    }
    assert!(
        Transform::default()
            .try_with_scale_xyz([1., 2., 3.])
            .is_ok()
    );
    assert_eq!(Transform::default().with_scale(3.).scale, [3.; 3]);
    for scale in [
        json!([1, 2]),
        json!([1, 2, 3, 4]),
        json!({"x":1,"y":1,"z":1}),
    ] {
        let value = json!({"translation":[0,0,0],"rotation":[0,0,0,1],"scale":scale});
        assert!(serde_json::from_value::<Transform>(value).is_err());
    }
}

fn near(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) {
    for (a, b) in a.into_iter().flatten().zip(b.into_iter().flatten()) {
        assert!((a - b).abs() < 2e-5 * a.abs().max(b.abs()).max(1.));
    }
}

#[test]
fn rotated_axis_scale_composes_caches_and_round_trips_with_representable_world_reparenting() {
    let mut scene = Scene::new();
    let local = Transform::default()
        .with_scale_xyz([2., 3., 4.])
        .with_rotation_y(0.4)
        .with_translation([8., 2., -3.]);
    let parent = scene.spawn(local);
    let child_local = Transform::default()
        .with_scale_xyz([0.7, 0.8, 0.9])
        .with_translation([1., 2., 3.]);
    let child = scene.spawn(child_local);
    scene.set_parent(child, Some(parent)).unwrap();
    let world = scene.world_matrix(child).unwrap();
    assert_eq!(
        world,
        (local.matrix() * child_local.matrix()).to_cols_array_2d()
    );
    scene
        .set_parent_with_mode(child, None, KeepTransform::World)
        .unwrap();
    near(scene.world_matrix(child).unwrap(), world);
    let uniform = scene.spawn(Transform::default().with_scale(0.5).rotated_x(-0.2));
    scene
        .set_parent_with_mode(child, Some(uniform), KeepTransform::World)
        .unwrap();
    near(scene.world_matrix(child).unwrap(), world);
    let document = scene.to_document().unwrap();
    let restored = Scene::from_document(&document).unwrap();
    near(restored.world_matrix(child).unwrap(), world);
}

#[test]
fn sheared_world_edits_reject_without_approximating_or_partially_detaching() {
    let mut scene = Scene::new();
    let parent = scene.spawn(Transform::default().with_scale_xyz([2., 1., 1.]));
    let child = scene.spawn(Transform::default().with_rotation_y(0.5));
    scene.set_parent(child, Some(parent)).unwrap();
    let before = scene.to_document().unwrap();
    assert_eq!(
        scene.set_parent_with_mode(child, None, KeepTransform::World),
        Err(SceneError::UnrepresentableTransform)
    );
    assert_eq!(
        scene.despawn_with_mode(parent, KeepTransform::World),
        Err(SceneError::UnrepresentableTransform)
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(scene.despawn_recursive(parent), 2);
    let mut matrix = Mat4::from_scale(Vec3::new(1e4, 1e-3, 1.));
    matrix.y_axis.x = 2e-8;
    assert_eq!(
        Transform::from_trs_matrix(matrix),
        Err(SceneError::UnrepresentableTransform)
    );
}
