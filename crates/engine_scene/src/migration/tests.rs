use super::*;
use crate::{Scene, Transform};
fn legacy(version: u32) -> SceneDocument {
    let mut scene = Scene::new();
    let root = scene.spawn(Transform::default().with_scale(2.));
    let child = scene.spawn(Transform::default().with_translation([1., 2., 3.]));
    scene.set_parent(child, Some(root)).unwrap();
    scene.set_model(
        child,
        Some(crate::ModelReference::new("model.glb").unwrap()),
    );
    let mut doc = scene.to_document().unwrap();
    doc.version = version;
    doc.identity = None;
    for e in &mut doc.entities {
        e.persistent_id = None;
    }
    doc
}
#[test]
fn all_legacy_versions_migrate_through_explicit_steps_and_load_identical_worlds() {
    assert_eq!(SCENE_MIGRATION_STEPS, &[(1, 2), (2, 3), (3, 4), (4, 5)]);
    for version in 1..=4 {
        let mut doc = legacy(version);
        if version >= 2 {
            doc.entities[1].model_id = Some("00000000000000000000000000000017".parse().unwrap());
        }
        if version >= 3 {
            doc.entities[1]
                .model_pose
                .set_local(
                    crate::ModelNodeSelector::SourceIndex(0),
                    glam::Mat4::IDENTITY.to_cols_array_2d(),
                )
                .unwrap();
        }
        if version >= 4 {
            doc.entities[1].material = Some("surface.material.json".into());
        }
        let original = doc.clone();
        let migrated = migrate_scene_document(&doc).unwrap();
        assert!(matches!(migrated, Cow::Owned(_)));
        assert_eq!(doc, original);
        assert_eq!(migrated.version, 5);
        assert_eq!(migrated.identity.unwrap().next_ordinary, 3);
        assert!(migrated.entities.iter().all(|e| e.persistent_id.is_some()));
        let from_legacy = Scene::from_document(&doc).unwrap();
        let from_current = Scene::from_document(&migrated).unwrap();
        assert_eq!(
            from_legacy.to_document().unwrap(),
            from_current.to_document().unwrap()
        );
        assert_eq!(
            from_legacy.world_matrix(from_legacy.entities()[1]),
            Some(
                Transform::default()
                    .with_translation([2., 4., 6.])
                    .with_scale(2.)
                    .matrix()
                    .to_cols_array_2d()
            )
        );
        assert!(matches!(
            migrate_scene_document(&migrated).unwrap(),
            Cow::Borrowed(_)
        ));
    }
}
#[test]
fn migration_does_not_promote_future_fields_partial_identity_or_oversized_input() {
    for case in 0..8 {
        let mut doc = legacy(1);
        match case {
            0 => doc.version = 99,
            1 => {
                doc.entities[1].model_id = Some("00000000000000000000000000000017".parse().unwrap())
            }
            2 => {
                doc.entities[1]
                    .model_pose
                    .set_local(
                        crate::ModelNodeSelector::SourceIndex(0),
                        glam::Mat4::IDENTITY.to_cols_array_2d(),
                    )
                    .unwrap();
            }
            3 => {
                doc.version = 3;
                doc.entities[1].material = Some("surface.material.json".into());
            }
            4 => {
                doc.entities[0].transform.scale = [1., 2., 1.];
            }
            5 => doc.identity = Some(SceneIdentity::new(3).unwrap()),
            6 => doc.entities[0].components.push(crate::ComponentRecord {
                type_name: "not-in-v1".into(),
                value: serde_json::Value::Null,
            }),
            7 => doc.entities[1].model = Some("x".repeat(MAX_SCENE_BYTES + 1)),
            _ => unreachable!(),
        }
        assert!(migrate_scene_document(&doc).is_err(), "{case}");
        assert!(Scene::from_document(&doc).is_err(), "{case}");
    }
    let mut boundary = legacy(4);
    boundary.entities[1].model = Some(String::new());
    let overhead = serde_json::to_vec(&boundary).unwrap().len();
    boundary.entities[1].model = Some("x".repeat(MAX_SCENE_BYTES - overhead));
    assert!(
        migrate_scene_document(&boundary)
            .unwrap_err()
            .to_string()
            .contains("output exceeds")
    );
    assert_eq!(boundary.version, 4);
    assert!(boundary.identity.is_none());
    let current = Scene::new().to_document().unwrap();
    assert!(matches!(
        migrate_scene_document(&current).unwrap(),
        Cow::Borrowed(_)
    ));
}
