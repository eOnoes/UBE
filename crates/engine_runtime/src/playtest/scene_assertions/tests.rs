use super::*;
use crate::{Component, ComponentRegistry, EntityRef, Transform};
use std::sync::Arc;
#[derive(Clone, Serialize, Deserialize)]
struct Link {
    target: EntityRef,
    supplies: u32,
}
impl Component for Link {
    const TYPE_NAME: &'static str = "assertion.link.v1";
}
fn fixture() -> (Scene, PersistentId, PersistentId) {
    let mut registry = ComponentRegistry::new();
    registry
        .register_serde::<Link>(Default::default(), |_| Ok(()))
        .unwrap();
    let mut scene = Scene::with_component_registry(Arc::new(registry));
    let owner = scene.spawn(Transform::default());
    let target = scene.spawn(Transform::default());
    scene
        .insert_component(
            owner,
            Link {
                target: scene.entity_ref(target).unwrap(),
                supplies: 9,
            },
        )
        .unwrap();
    let ids = (
        scene.persistent_id(owner).unwrap(),
        scene.persistent_id(target).unwrap(),
    );
    (scene, ids.0, ids.1)
}
fn assertion(label: &str, tick: u64, check: SceneCheck) -> SceneAssertion {
    SceneAssertion {
        label: label.into(),
        tick,
        check,
    }
}
#[test]
fn stable_entities_components_and_dangling_references_ignore_reused_runtime_slots() {
    let (mut scene, owner, target) = fixture();
    let before = scene.to_document().unwrap();
    let checks = vec![
        assertion(
            "owner",
            0,
            SceneCheck::Entity {
                id: owner,
                exists: true,
            },
        ),
        assertion(
            "value",
            0,
            SceneCheck::Component {
                owner,
                type_name: Link::TYPE_NAME.into(),
                present: true,
                expected: serde_json::json!({"target":target.to_string(),"supplies":9}),
            },
        ),
        assertion(
            "absent component",
            0,
            SceneCheck::Component {
                owner: target,
                type_name: Link::TYPE_NAME.into(),
                present: false,
                expected: ComponentValue::Null,
            },
        ),
        assertion(
            "live reference",
            0,
            SceneCheck::Reference {
                owner,
                type_name: Link::TYPE_NAME.into(),
                path: "/target".into(),
                target,
                resolves: true,
            },
        ),
        assertion(
            "missing old target",
            1,
            SceneCheck::Entity {
                id: target,
                exists: false,
            },
        ),
        assertion(
            "dangling intent",
            1,
            SceneCheck::Reference {
                owner,
                type_name: Link::TYPE_NAME.into(),
                path: "/target".into(),
                target,
                resolves: false,
            },
        ),
    ];
    let mut manager = Manager::new(checks, 1).unwrap();
    manager.check(0, &scene).unwrap();
    assert_eq!(scene.to_document().unwrap(), before);
    let old = scene.find_persistent(target).unwrap();
    assert!(scene.despawn(old));
    let new = scene.spawn(Transform::default());
    assert_eq!(new.index(), old.index());
    assert_ne!(scene.persistent_id(new), Some(target));
    manager.check(1, &scene).unwrap();
    assert!(manager.all_passed());
    assert!(manager.results().iter().all(|r| r.checked && r.passed));
    assert!(manager.check(1, &scene).is_err());
}
#[test]
fn malformed_bounds_missing_owner_wrong_values_and_unreached_assertions_fail_explicitly() {
    let (scene, owner, target) = fixture();
    let wrong = assertion(
        "wrong",
        1,
        SceneCheck::Component {
            owner,
            type_name: Link::TYPE_NAME.into(),
            present: true,
            expected: ComponentValue::Null,
        },
    );
    let mut manager = Manager::new(vec![wrong], 1).unwrap();
    assert!(!manager.all_passed());
    assert!(manager.check(1, &scene).is_err());
    assert!(!manager.results()[0].passed && manager.results()[0].checked);
    for check in [
        SceneCheck::Component {
            owner: PersistentId::new(999).unwrap(),
            type_name: Link::TYPE_NAME.into(),
            present: false,
            expected: ComponentValue::Null,
        },
        SceneCheck::Reference {
            owner,
            type_name: Link::TYPE_NAME.into(),
            path: "/missing".into(),
            target,
            resolves: true,
        },
        SceneCheck::Component {
            owner,
            type_name: "unknown.type".into(),
            present: false,
            expected: ComponentValue::Null,
        },
    ] {
        let mut manager = Manager::new(vec![assertion("bad", 0, check)], 1).unwrap();
        assert!(manager.check(0, &scene).is_err());
    }
    assert!(
        Manager::new(
            vec![assertion(
                "late",
                2,
                SceneCheck::Entity {
                    id: owner,
                    exists: true
                }
            )],
            1
        )
        .is_err()
    );
    assert!(
        Manager::new(
            vec![assertion(
                "pointer",
                0,
                SceneCheck::Reference {
                    owner,
                    type_name: Link::TYPE_NAME.into(),
                    path: "/~x".into(),
                    target,
                    resolves: true
                }
            )],
            1
        )
        .is_err()
    );
    assert!(
        Manager::new(
            vec![assertion(
                "bad absence",
                0,
                SceneCheck::Component {
                    owner,
                    type_name: Link::TYPE_NAME.into(),
                    present: false,
                    expected: serde_json::json!(1)
                }
            )],
            1
        )
        .is_err()
    );
}
#[test]
fn deeply_supplied_expected_values_reject_and_drop_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let mut expected = ComponentValue::Null;
            for _ in 0..10000 {
                expected = ComponentValue::Array(vec![expected]);
            }
            let check = SceneCheck::Component {
                owner: PersistentId::new(1).unwrap(),
                type_name: "deep".into(),
                present: true,
                expected,
            };
            assert!(Manager::new(vec![assertion("deep", 0, check)], 1).is_err());
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn null_values_round_trip_without_becoming_absence_and_duplicate_labels_reject() {
    let check = assertion(
        "null",
        0,
        SceneCheck::Component {
            owner: PersistentId::new(1).unwrap(),
            type_name: "marker".into(),
            present: true,
            expected: ComponentValue::Null,
        },
    );
    let encoded = serde_json::to_vec(&check).unwrap();
    let decoded: SceneAssertion = serde_json::from_slice(&encoded).unwrap();
    assert!(matches!(
        &decoded.check,
        SceneCheck::Component {
            present: true,
            expected: ComponentValue::Null,
            ..
        }
    ));
    let checks = vec![
        assertion(
            "duplicate",
            0,
            SceneCheck::Entity {
                id: PersistentId::new(1).unwrap(),
                exists: false,
            },
        ),
        assertion(
            "duplicate",
            1,
            SceneCheck::Entity {
                id: PersistentId::new(1).unwrap(),
                exists: false,
            },
        ),
    ];
    assert!(Manager::new(checks, 1).is_err());
}
