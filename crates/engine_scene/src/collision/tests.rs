use super::*;
use crate::{ComponentInspection, ComponentRegistry, Transform};

#[test]
fn masks_have_stable_slots_and_bilateral_interaction() {
    let mut all = LayerMask::WORLD
        | LayerMask::PLAYER
        | LayerMask::NPC
        | LayerMask::PROP
        | LayerMask::TRIGGER
        | LayerMask::PROJECTILE
        | LayerMask::DEBRIS;
    for slot in 0..MAX_GAME_COLLISION_LAYERS {
        let mask = LayerMask::game(slot).unwrap();
        assert!(!all.intersects(mask));
        all = all | mask;
    }
    assert_eq!(all, LayerMask::ALL);
    assert_eq!(!all, LayerMask::NONE);
    assert!(LayerMask::game(16).is_err());
    assert!(LayerMask::try_from(1 << 23).is_err());
    assert!(serde_json::from_str::<LayerMask>("4294967295").is_err());
    let player = CollisionLayers {
        member: LayerMask::PLAYER,
        collides_with: LayerMask::WORLD,
    };
    assert!(player.interacts(CollisionLayers::default()));
    assert!(!player.interacts(CollisionLayers {
        member: LayerMask::WORLD,
        collides_with: LayerMask::NPC
    }));
}

#[test]
fn aliases_are_explicit_and_rejected_registration_is_atomic() {
    let mut catalog = CollisionLayerCatalog::default();
    let loot = catalog.register(15, "Loot").unwrap();
    assert_eq!(catalog.layer("loot"), Some(loot));
    assert_eq!(catalog.layer("PLAYER"), Some(LayerMask::PLAYER));
    let before = catalog.clone();
    for (slot, name) in [
        (16, "extra"),
        (0, "world"),
        (15, "occupied"),
        (0, "LOOT"),
        (0, ""),
        (0, "bad name"),
    ] {
        assert!(catalog.register(slot, name).is_err());
        assert_eq!(catalog, before);
    }
    assert_eq!(
        catalog.register(0, "Faction.red").unwrap(),
        LayerMask::game(0).unwrap()
    );
    assert_eq!(catalog.layer("absent"), None);
}

fn sensor() -> CollisionProfile {
    CollisionProfile {
        layers: CollisionLayers {
            member: LayerMask::TRIGGER,
            collides_with: LayerMask::PLAYER,
        },
        sensor: true,
    }
}

#[test]
fn protected_profile_can_only_change_through_a_dirtying_setter_or_codec() {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene.take_physics_changes();
    assert_eq!(
        scene.collision_profile(entity),
        Some(CollisionProfile::default())
    );
    scene.set_collision_profile(entity, sensor()).unwrap();
    assert_eq!(
        scene.take_physics_changes().entities().collect::<Vec<_>>(),
        vec![entity]
    );
    scene.set_collision_profile(entity, sensor()).unwrap();
    assert!(scene.take_physics_changes().is_empty());
    assert!(
        scene
            .insert_component(entity, CollisionProfile::default())
            .is_err()
    );
    assert!(
        scene
            .insert_runtime_component(entity, CollisionProfile::default())
            .is_err()
    );
    assert!(scene.component_mut::<CollisionProfile>(entity).is_none());
    assert!(
        scene
            .runtime_component_mut::<CollisionProfile>(entity)
            .is_none()
    );
    assert!(scene.remove_component::<CollisionProfile>(entity).is_none());
    assert!(
        scene
            .remove_runtime_component::<CollisionProfile>(entity)
            .is_none()
    );
    assert_eq!(scene.collision_profile(entity), Some(sensor()));
    assert!(scene.take_physics_changes().is_empty());
    assert!(
        ComponentRegistry::new()
            .register_serde::<CollisionProfile>(ComponentInspection::default(), |_| Ok(()))
            .is_err()
    );
    scene.despawn(entity);
    assert_eq!(scene.collision_profile(entity), None);
    assert!(scene.set_collision_profile(entity, sensor()).is_err());
}

#[test]
fn codec_replacement_and_removal_notify_physics_but_noop_does_not() {
    let registry = ComponentRegistry::default();
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene.set_collision_profile(entity, sensor()).unwrap();
    let records = registry.capture_entity(&scene, entity).unwrap();
    scene.take_physics_changes();
    registry
        .prepare_records(records.clone())
        .unwrap()
        .apply(&mut scene, entity)
        .unwrap();
    assert!(scene.take_physics_changes().is_empty());
    registry
        .prepare_records(Vec::new())
        .unwrap()
        .apply(&mut scene, entity)
        .unwrap();
    assert_eq!(
        scene.collision_profile(entity),
        Some(CollisionProfile::default())
    );
    assert_eq!(
        scene.take_physics_changes().entities().collect::<Vec<_>>(),
        vec![entity]
    );
    registry
        .prepare_records(records)
        .unwrap()
        .apply(&mut scene, entity)
        .unwrap();
    assert_eq!(scene.collision_profile(entity), Some(sensor()));
    assert_eq!(
        scene.take_physics_changes().entities().collect::<Vec<_>>(),
        vec![entity]
    );
    let before = scene.to_document().unwrap();
    for value in [
        serde_json::json!({"layers":{"member":8388608,"collides_with":1},"sensor":true}),
        serde_json::json!({"layers":{"member":1,"collides_with":1},"sensor":false,"unknown":1}),
    ] {
        assert!(
            registry
                .prepare_records(vec![crate::ComponentRecord {
                    type_name: CollisionProfile::TYPE_NAME.into(),
                    value
                }])
                .is_err()
        );
        assert_eq!(scene.to_document().unwrap(), before);
        assert!(scene.take_physics_changes().is_empty());
    }
}

#[test]
fn profile_round_trips_through_scene_wire_and_old_scenes_use_solid_defaults() {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene.set_collider(entity, Some(crate::BoxCollider::new([1.; 3]).unwrap()));
    scene.set_collision_profile(entity, sensor()).unwrap();
    let target = scene.entity_ref(entity).unwrap();
    let document = scene.to_document().unwrap();
    for _ in 0..3 {
        let bytes = serde_json::to_vec(&scene.to_document().unwrap()).unwrap();
        scene = crate::load_scene_bytes(&bytes, "collision.scene.json").unwrap();
        assert_eq!(scene.to_document().unwrap(), document);
        assert_eq!(
            scene.collision_profile(target.resolved(&scene).unwrap()),
            Some(sensor())
        );
    }
    let mut legacy = document;
    legacy.entities[0].components.clear();
    let old = Scene::from_document(&legacy).unwrap();
    assert_eq!(
        old.collision_profile(target.resolved(&old).unwrap()),
        Some(CollisionProfile::default())
    );
}
