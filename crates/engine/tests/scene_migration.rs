use engine::{PersistentId, Scene, Transform, migration::migrate_scene_document};
#[test]
fn public_migration_api_keeps_source_data_and_exposes_complete_current_identity() {
    let mut scene = Scene::new();
    scene.spawn(Transform::default());
    let current = scene.to_document().unwrap();
    assert!(matches!(
        migrate_scene_document(&current).unwrap(),
        std::borrow::Cow::Borrowed(_)
    ));
    let mut legacy = current;
    legacy.version = 1;
    legacy.identity = None;
    legacy.entities[0].persistent_id = None;
    legacy.entities[0].id = 47;
    let migrated = migrate_scene_document(&legacy).unwrap();
    assert_eq!(legacy.version, 1);
    assert_eq!(migrated.version, 5);
    assert_eq!(migrated.identity.unwrap().next_ordinary, 49);
    let restored = Scene::from_document(&migrated).unwrap();
    assert!(
        restored
            .find_persistent(PersistentId::new(48).unwrap())
            .is_some()
    );
}
