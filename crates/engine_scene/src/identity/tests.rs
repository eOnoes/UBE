use super::*;
use serde_json::json;
use std::sync::Arc;

#[test]
fn canonical_strings_preserve_full_precision_and_never_encode_runtime_caches() {
    for raw in [1, 9007199254740993, MAX_ORDINARY_ID, u64::MAX] {
        let id = PersistentId::new(raw).unwrap();
        let value = serde_json::to_value(id).unwrap();
        assert_eq!(value, json!(raw.to_string()));
        assert_eq!(serde_json::from_value::<PersistentId>(value).unwrap(), id);
        assert_eq!(
            serde_json::to_value(EntityRef::new(id)).unwrap(),
            json!(raw.to_string())
        );
    }
    for bad in [
        "",
        "0",
        "01",
        "+1",
        "-1",
        " 1",
        "1e3",
        "18446744073709551616",
    ] {
        assert!(bad.parse::<PersistentId>().is_err());
        assert!(serde_json::from_value::<PersistentId>(json!(bad)).is_err());
    }
    assert!(serde_json::from_value::<PersistentId>(json!(1)).is_err());
    let long = "9".repeat(10000);
    assert!(long.parse::<PersistentId>().unwrap_err().to_string().len() < 128);
    let state = SceneIdentity::new(ORDINARY_END).unwrap();
    assert_eq!(
        serde_json::to_value(state).unwrap()["next_ordinary"],
        json!(ORDINARY_END.to_string())
    );
    assert!(serde_json::from_value::<SceneIdentity>(json!({"next_ordinary":1})).is_err());
    let missing = PersistentId::new(u64::MAX).unwrap();
    assert!(
        EntityRef::new(missing)
            .resolve_checked(&Scene::new())
            .unwrap_err()
            .to_string()
            .len()
            < 80
    );
}

#[test]
fn allocation_is_monotonic_after_reuse_and_empty_world_round_trips() {
    let mut scene = Scene::new();
    let a = scene.spawn(Transform::default());
    let b = scene.spawn(Transform::default());
    let old = scene.persistent_id(a).unwrap();
    let mut reference = scene.entity_ref(a).unwrap();
    let wire = serde_json::to_vec(&reference).unwrap();
    assert_eq!(reference.resolve(&scene), Some(a));
    scene.despawn(a);
    let new = scene.spawn(Transform::default());
    assert_eq!(a.index(), new.index());
    assert_ne!(a.generation(), new.generation());
    assert_eq!(scene.persistent_id(new).unwrap().get(), 3);
    assert!(scene.find_persistent(old).is_none());
    assert_eq!(reference.resolve(&scene), None);
    assert_eq!(serde_json::to_vec(&reference).unwrap(), wire);
    assert_eq!(
        reference.resolve_checked(&scene),
        Err(IdentityError::MissingTarget(old))
    );
    scene.despawn(b);
    scene.despawn(new);
    let mut loaded = Scene::from_document(&scene.to_document().unwrap()).unwrap();
    assert_eq!(loaded.identity_state().next_ordinary, 4);
    let fresh = loaded.try_spawn(Transform::default()).unwrap();
    assert_eq!(loaded.persistent_id(fresh).unwrap().get(), 4);
}

#[test]
fn exhausted_counters_reject_without_wrapping_or_mutating_and_compatibility_handles_are_invalid() {
    let mut document = Scene::new().to_document().unwrap();
    document.identity = Some(SceneIdentity::new(MAX_ORDINARY_ID).unwrap());
    let mut scene = Scene::from_document(&document).unwrap();
    let last = scene.try_spawn(Transform::default()).unwrap();
    assert_eq!(scene.persistent_id(last).unwrap().get(), MAX_ORDINARY_ID);
    assert!(scene.next_persistent_id().is_none());
    let before = scene.to_document().unwrap();
    assert_eq!(
        scene.try_spawn(Transform::default()),
        Err(SceneDataError::Identity(IdentityError::Exhausted))
    );
    let invalid = scene.spawn(Transform::default());
    assert_eq!(invalid, Entity::INVALID);
    assert!(!scene.contains(invalid));
    assert!(!scene.set_model(invalid, None));
    assert!(scene.world_matrix(invalid).is_none());
    assert!(!scene.despawn(invalid));
    assert_eq!(scene.to_document().unwrap(), before);
    let loaded = Scene::from_document(&before).unwrap();
    assert_eq!(loaded.identity_state().next_ordinary, ORDINARY_END);
    let value = serde_json::to_value(before).unwrap();
    assert_eq!(
        value["entities"][0]["persistent_id"],
        json!(MAX_ORDINARY_ID.to_string())
    );
}

#[test]
fn legacy_sparse_labels_migrate_deterministically_independent_of_vector_order() {
    for version in 1..=5 {
        let transform = json!({"translation":[0,0,0],"rotation":[0,0,0,1],"scale":1});
        let mut document: SceneDocument =
            serde_json::from_value(json!({"version":version,"entities":[
            {"id":u32::MAX,"parent":null,"model":null,"transform":transform},
            {"id":10,"parent":u32::MAX,"model":null,"transform":transform}]}))
            .unwrap();
        for _ in 0..2 {
            let scene = Scene::from_document(&document).unwrap();
            let root = scene
                .find_persistent(PersistentId::new(u64::from(u32::MAX) + 1).unwrap())
                .unwrap();
            let child = scene
                .find_persistent(PersistentId::new(11).unwrap())
                .unwrap();
            assert_eq!(scene.parent(child), Some(root));
            assert_eq!(
                scene.identity_state().next_ordinary,
                u64::from(u32::MAX) + 2
            );
            document.entities.reverse();
        }
    }
}

#[test]
fn partial_duplicate_legacy_and_regressed_identity_metadata_reject_contextually() {
    let mut scene = Scene::new();
    scene.spawn(Transform::default());
    scene.spawn(Transform::default());
    let base = scene.to_document().unwrap();
    for case in 0..6 {
        let mut doc = base.clone();
        match case {
            0 => doc.identity = None,
            1 => doc.entities[0].persistent_id = None,
            2 => doc.entities[1].persistent_id = doc.entities[0].persistent_id,
            3 => doc.identity.as_mut().unwrap().next_ordinary = 2,
            4 => doc.identity.as_mut().unwrap().next_ordinary = 0,
            _ => doc.version = 4,
        }
        assert!(matches!(
            Scene::from_document(&doc),
            Err(SceneDataError::Identity(_))
        ));
    }
    assert_eq!(scene.to_document().unwrap(), base);
    let mut doc = base;
    doc.entities[0].id = doc.entities[1].id;
    assert!(
        Scene::from_document(&doc)
            .unwrap_err()
            .to_string()
            .contains("duplicate entity id")
    );
}

#[test]
fn prefab_ids_use_explicit_stable_keys_a_separate_namespace_and_collision_rejection() {
    let instance = PersistentId::new(17).unwrap();
    let a = PersistentId::prefab_child(instance, "doors/hinge-a").unwrap();
    assert_eq!(a.get(), 15073256164332792106);
    assert!(a.is_prefab());
    assert_eq!(
        a,
        PersistentId::prefab_child(instance, "doors/hinge-a").unwrap()
    );
    assert_ne!(
        a,
        PersistentId::prefab_child(instance, "doors/hinge-b").unwrap()
    );
    assert_ne!(
        a,
        PersistentId::prefab_child(PersistentId::new(18).unwrap(), "doors/hinge-a").unwrap()
    );
    for path in [
        "",
        "/root",
        "root/",
        "../root",
        "root//child",
        "root/../child",
        "root\\child",
        "friendly name",
    ] {
        assert!(PersistentId::prefab_child(instance, path).is_err());
    }
    assert!(PersistentId::prefab_child(instance, &"a".repeat(1025)).is_err());
    let mut scene = Scene::new();
    scene.spawn(Transform::default());
    scene.spawn(Transform::default());
    let mut doc = scene.to_document().unwrap();
    for entity in &mut doc.entities {
        entity.persistent_id = Some(a);
    }
    assert_eq!(
        Scene::from_document(&doc).unwrap_err(),
        SceneDataError::Identity(IdentityError::Collision(a))
    );
    doc.entities[1].persistent_id =
        Some(PersistentId::prefab_child(instance, "doors/hinge-b").unwrap());
    let mut loaded = Scene::from_document(&doc).unwrap();
    assert!(loaded.find_persistent(a).is_some());
    let ordinary = loaded.try_spawn(Transform::default()).unwrap();
    assert!(!loaded.persistent_id(ordinary).unwrap().is_prefab());
}

#[test]
fn clone_allocators_are_independent_and_collision_failures_do_not_advance() {
    let mut scene = Scene::new();
    let a = scene.spawn(Transform::default());
    let mut clone = scene.clone();
    clone.spawn(Transform::default());
    assert_eq!(scene.identity_state().next_ordinary, 2);
    assert_eq!(clone.identity_state().next_ordinary, 3);
    scene.identities.next_ordinary = 1;
    let pending = scene.world_transform_stats();
    assert_eq!(
        scene.try_spawn(Transform::default()),
        Err(SceneDataError::Identity(IdentityError::Collision(
            PersistentId::new(1).unwrap()
        )))
    );
    assert_eq!(scene.entities(), [a]);
    assert_eq!(scene.world_transform_stats(), pending);
    assert_eq!(scene.identity_state().next_ordinary, 1);
    assert!(scene.to_document().is_err());
    scene.identities.next_ordinary = 2;
    assert!(scene.to_document().is_ok());
}

#[test]
fn exhausted_runtime_generations_retire_slots_instead_of_reviving_stale_handles() {
    let mut scene = Scene::new();
    let original = scene.spawn(Transform::default());
    let id = scene.persistent_id(original).unwrap();
    scene.slots[original.index as usize].generation = u32::MAX;
    let last = Entity {
        index: original.index,
        generation: u32::MAX,
    };
    scene.identities.live.insert(id, last);
    *scene.world_cache = Default::default();
    scene.world_cache.spawn(last);
    assert!(scene.despawn(last));
    let new = scene.try_spawn(Transform::default()).unwrap();
    assert_ne!(new.index(), last.index());
    assert!(!scene.contains(last));
    assert!(!scene.contains(original));
    assert!(scene.find_persistent(id).is_none());
    assert_eq!(scene.persistent_id(new).unwrap().get(), 2);
    assert!(scene.to_document().is_ok());
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Link {
    target: EntityRef,
}
impl Component for Link {
    const TYPE_NAME: &'static str = "test.identity.link.v1";
}

#[test]
fn three_reload_sessions_keep_registered_links_missing_intent_and_deleted_counter_history() {
    let mut registry = ComponentRegistry::new();
    registry
        .register_serde::<Link>(Default::default(), |_| Ok(()))
        .unwrap();
    let registry = Arc::new(registry);
    let mut scene = Scene::with_component_registry(registry.clone());
    let owner = scene.spawn(Transform::default());
    let unused = scene.spawn(Transform::default());
    let target = scene.spawn(Transform::default());
    let spare = scene.spawn(Transform::default());
    scene.set_parent(target, Some(owner)).unwrap();
    let mut external = scene.entity_ref(target).unwrap();
    let target_id = external.id();
    let owner_id = scene.persistent_id(owner).unwrap();
    let unused_id = scene.persistent_id(unused).unwrap();
    let spare_id = scene.persistent_id(spare).unwrap();
    scene
        .insert_component(
            owner,
            Link {
                target: external.clone(),
            },
        )
        .unwrap();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/phase-4");
    std::fs::create_dir_all(&root).unwrap();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let folder = root.join(format!("identity-sessions-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let mut doc = scene.to_document().unwrap();
    doc.entities.reverse();
    std::fs::write(
        folder.join("first.scene.json"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    let mut second =
        load_scene_with_registry(folder.join("first.scene.json"), registry.clone()).unwrap();
    let resolved = external.resolve(&second).unwrap();
    assert_ne!(resolved.index(), target.index());
    assert_eq!(second.persistent_id(resolved), Some(target_id));
    let owner = second.find_persistent(owner_id).unwrap();
    assert_eq!(
        second
            .component::<Link>(owner)
            .unwrap()
            .target
            .resolved(&second),
        Some(resolved)
    );
    assert_eq!(second.parent(resolved), Some(owner));
    assert!(second.despawn(resolved));
    let replacement = second.spawn(Transform::default());
    assert_eq!(replacement.index(), resolved.index());
    assert_ne!(replacement.generation(), resolved.generation());
    assert_eq!(second.persistent_id(replacement).unwrap().get(), 5);
    assert!(external.resolve(&second).is_none());
    for id in [unused_id, spare_id] {
        second.despawn(second.find_persistent(id).unwrap());
    }
    save_scene(folder.join("second.scene.json"), &second).unwrap();
    let mut third =
        load_scene_with_registry(folder.join("second.scene.json"), registry.clone()).unwrap();
    let owner = third.find_persistent(owner_id).unwrap();
    assert_eq!(
        third.component::<Link>(owner).unwrap().target.id(),
        target_id
    );
    assert!(
        third
            .component::<Link>(owner)
            .unwrap()
            .target
            .resolved(&third)
            .is_none()
    );
    assert_eq!(third.identity_state().next_ordinary, 6);
    let fresh = third.spawn(Transform::default());
    assert_eq!(third.persistent_id(fresh).unwrap().get(), 6);
    for entity in third.entities() {
        third.despawn_recursive(entity);
    }
    save_scene(folder.join("empty.scene.json"), &third).unwrap();
    let mut fourth = load_scene_with_registry(folder.join("empty.scene.json"), registry).unwrap();
    assert!(external.resolve(&fourth).is_none());
    let fresh = fourth.try_spawn(Transform::default()).unwrap();
    assert_eq!(fourth.persistent_id(fresh).unwrap().get(), 7);
    let encoded = serde_json::to_vec(&external).unwrap();
    let fresh_ref: EntityRef = serde_json::from_slice(&encoded).unwrap();
    assert!(fresh_ref.cached.is_none());
    assert_eq!(fresh_ref, external);
}
