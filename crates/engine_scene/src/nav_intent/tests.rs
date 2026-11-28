use super::*;
use crate::{ActorDefinition, ComponentRecord, PlayerStance, Transform};
fn record<T: Component + Serialize>(value: T) -> ComponentRecord {
    ComponentRecord {
        type_name: T::TYPE_NAME.into(),
        value: serde_json::to_value(value).unwrap(),
    }
}
#[test]
fn persistent_navigation_profiles_and_goals_roundtrip_without_working_state_or_mutation_bypass() {
    let mut scene = Scene::new();
    let world = scene.spawn(Transform::default());
    let actor = scene.spawn(Transform::default());
    let id = scene.entity_ref(actor).unwrap();
    let config = NavWorldDefinition::default();
    let goal = NavAgent {
        goal: Some([2., 0., -3.]),
        ..Default::default()
    };
    scene
        .try_set_nav_world(world, Some(config.clone()))
        .unwrap();
    scene.try_set_nav_agent(actor, Some(goal)).unwrap();
    assert!(scene.insert_component(world, config.clone()).is_err());
    assert!(scene.component_mut::<NavWorldDefinition>(world).is_none());
    assert!(
        scene
            .remove_component::<NavWorldDefinition>(world)
            .is_none()
    );
    assert!(scene.insert_component(actor, goal).is_err());
    assert!(scene.component_mut::<NavAgent>(actor).is_none());
    assert!(scene.remove_component::<NavAgent>(actor).is_none());
    let document = scene.to_document().unwrap();
    let bytes = serde_json::to_vec(&document).unwrap();
    for name in ["heap", "path", "ticket", "owner", "worker"] {
        assert!(!String::from_utf8_lossy(&bytes).contains(&format!("\"{name}\":")));
    }
    let restored = Scene::from_document(&serde_json::from_slice(&bytes).unwrap()).unwrap();
    assert_eq!(
        restored.nav_agent(id.resolved(&restored).unwrap()),
        Some(&goal)
    );
    assert_eq!(restored.nav_world(world), Some(&config));
    assert_eq!(restored.to_document().unwrap(), document);
    scene.try_set_nav_world(world, None).unwrap(); // Missing profile is explicit retained intent.
    assert_eq!(scene.nav_agent(actor), Some(&goal));
    assert!(scene.to_document().is_ok());
    scene.despawn(actor);
    let reused = scene.spawn(Transform::default());
    assert!(scene.try_set_nav_agent(actor, Some(goal)).is_err());
    assert!(scene.nav_agent(reused).is_none());
}
#[test]
fn invalid_navigation_profile_goal_and_registered_replacement_preserve_scene() {
    let mut scene = Scene::new();
    let a = scene.spawn(Transform::default());
    let b = scene.spawn(Transform::default());
    scene
        .try_set_nav_world(a, Some(Default::default()))
        .unwrap();
    scene
        .try_set_nav_agent(b, Some(Default::default()))
        .unwrap();
    let before = scene.to_document().unwrap();
    let registry = scene.component_registry().clone();
    assert!(
        scene
            .try_set_nav_world(b, Some(Default::default()))
            .is_err()
    );
    assert!(
        registry
            .prepare_records(vec![record(NavWorldDefinition::default())])
            .unwrap()
            .apply(&mut scene, b)
            .is_err()
    );
    for goal in [Some([f32::NAN, 0., 0.]), Some([1_000_001., 0., 0.])] {
        assert!(
            scene
                .try_set_nav_agent(
                    b,
                    Some(NavAgent {
                        goal,
                        ..Default::default()
                    })
                )
                .is_err()
        );
    }
    for radius in [0., -1., f32::INFINITY] {
        assert!(
            scene
                .try_set_nav_agent(
                    b,
                    Some(NavAgent {
                        arrival_radius: radius,
                        ..Default::default()
                    })
                )
                .is_err()
        );
    }
    let mut invalid = NavWorldDefinition::default();
    invalid.settings.character.walk_speed = 0.;
    assert!(scene.try_set_nav_world(a, Some(invalid)).is_err());
    let mut invalid = NavWorldDefinition::default();
    invalid.settings.max_connection_cells = 1;
    assert!(registry.prepare_records(vec![record(invalid)]).is_err());
    let mut invalid = NavWorldDefinition::default();
    invalid.settings.bounds[1][0] = 1_000_000.;
    assert!(scene.try_set_nav_world(a, Some(invalid)).is_err());
    assert_eq!(scene.to_document().unwrap(), before);
    let mut document = before.clone();
    document.entities[1]
        .components
        .push(record(NavWorldDefinition::default()));
    assert!(Scene::from_document(&document).is_err());
    let mut json = serde_json::to_value(NavAgent::default()).unwrap();
    json["saved_path"] = serde_json::json!([]);
    assert!(serde_json::from_value::<NavAgent>(json).is_err());
}
#[test]
fn navigation_profile_slots_and_agent_capacity_apply_to_live_registered_and_loaded_data() {
    let mut scene = Scene::new();
    for profile in 0..MAX_NAV_PROFILES {
        let e = scene.spawn(Transform::default());
        scene
            .try_set_nav_world(
                e,
                Some(NavWorldDefinition {
                    profile: profile as u8,
                    ..Default::default()
                }),
            )
            .unwrap();
    }
    for _ in 0..MAX_NAV_AGENTS {
        let e = scene.spawn(Transform::default());
        scene
            .try_set_nav_agent(e, Some(Default::default()))
            .unwrap();
    }
    let extra = scene.spawn(Transform::default());
    let before = scene.to_document().unwrap();
    assert!(
        scene
            .try_set_nav_world(
                extra,
                Some(NavWorldDefinition {
                    profile: 4,
                    ..Default::default()
                })
            )
            .is_err()
    );
    assert!(
        scene
            .try_set_nav_agent(extra, Some(Default::default()))
            .is_err()
    );
    let registry = scene.component_registry().clone();
    assert!(
        registry
            .prepare_records(vec![record(NavAgent::default())])
            .unwrap()
            .apply(&mut scene, extra)
            .is_err()
    );
    let mut oversized = before.clone();
    oversized
        .entities
        .last_mut()
        .unwrap()
        .components
        .push(record(NavAgent::default()));
    assert!(Scene::from_document(&oversized).is_err());
    assert_eq!(scene.to_document().unwrap(), before);
    let restored = Scene::from_document(&before).unwrap();
    assert_eq!(restored.nav_agents().count(), MAX_NAV_AGENTS);
    assert_eq!(restored.nav_worlds().count(), MAX_NAV_PROFILES);
}
#[test]
fn standing_navigation_actor_admission_rejects_profile_capsule_speed_and_posture_mismatches() {
    let agent = NavAgent::default();
    let actor = ActorDefinition::default();
    let world = NavWorldDefinition::default();
    agent
        .validate_actor(&actor, &world, PlayerStance::Standing)
        .unwrap();
    assert!(
        agent
            .validate_actor(&actor, &world, PlayerStance::Crouching)
            .is_err()
    );
    assert!(
        NavAgent {
            profile: 1,
            ..agent
        }
        .validate_actor(&actor, &world, PlayerStance::Standing)
        .is_err()
    );
    assert!(
        NavAgent {
            speed: agent.speed + 0.1,
            ..agent
        }
        .validate_actor(&actor, &world, PlayerStance::Standing)
        .is_err()
    );
    let mut larger = actor;
    larger.character.capsule_radius += 0.1;
    assert!(
        agent
            .validate_actor(&larger, &world, PlayerStance::Standing)
            .is_err()
    );
}
#[test]
fn prefab_navigation_goal_override_preserves_global_profile_slot_across_three_restores() {
    use crate::{PREFAB_FORMAT_VERSION, PrefabDocument, PrefabLibrary, PrefabNode, PrefabNodeData};
    let id = "00000000000000000000000000004002".parse().unwrap();
    let mut library = PrefabLibrary::new(Default::default());
    library
        .insert(&PrefabDocument {
            version: PREFAB_FORMAT_VERSION,
            id,
            nodes: vec![PrefabNode {
                key: "npc".into(),
                name: "npc".into(),
                parent: None,
                data: PrefabNodeData {
                    components: vec![record(NavAgent::default())],
                    ..Default::default()
                },
            }],
            mounts: vec![],
        })
        .unwrap();
    let mut scene = Scene::new();
    let world = scene.spawn(Transform::default());
    scene
        .try_set_nav_world(world, Some(Default::default()))
        .unwrap();
    let root = scene
        .instantiate_prefab(&library.prepare(id).unwrap(), Transform::default(), None)
        .unwrap();
    let reference = scene.prefab_member(root, "nodes/npc").unwrap();
    let goal = NavAgent {
        goal: Some([3., 0., 2.]),
        ..Default::default()
    };
    scene
        .try_set_nav_agent(reference.resolved(&scene).unwrap(), Some(goal))
        .unwrap();
    let doc = scene.to_document().unwrap();
    for _ in 0..3 {
        scene =
            Scene::from_document_with_prefabs(&doc, library.component_registry().clone(), &library)
                .unwrap();
        assert_eq!(
            scene.nav_agent(reference.resolved(&scene).unwrap()),
            Some(&goal)
        );
        assert_eq!(scene.nav_worlds().count(), 1);
        assert_eq!(scene.to_document().unwrap(), doc);
    }
}
