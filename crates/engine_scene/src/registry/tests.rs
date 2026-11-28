use super::*;
use crate::Transform;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    items: u32,
}
impl Component for Inventory {
    const TYPE_NAME: &'static str = "game.inventory.v1";
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Health(u32);
impl Component for Health {
    const TYPE_NAME: &'static str = "game.health.v1";
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct Cache(u32);
impl Component for Cache {
    const TYPE_NAME: &'static str = "game.cache.v1";
}
#[derive(Clone)]
struct Unregistered(u32);
impl Component for Unregistered {
    const TYPE_NAME: &'static str = "game.transient.v1";
}

fn registry() -> ComponentRegistry {
    let mut registry = ComponentRegistry::new();
    registry
        .register_serde::<Inventory>(
            ComponentInspection {
                label: "Inventory".into(),
                fields: vec![ComponentField {
                    name: "items".into(),
                    label: "Items".into(),
                    kind: ComponentFieldKind::Integer,
                }],
            },
            |value| {
                if value.items <= 100 {
                    Ok(())
                } else {
                    Err("inventory capacity".into())
                }
            },
        )
        .unwrap();
    registry
        .register_serde::<Health>(Default::default(), |_| Ok(()))
        .unwrap();
    registry
        .register_runtime::<Cache>(Default::default(), |value| {
            if value.0 < 10 {
                Ok(())
            } else {
                Err("cache bound".into())
            }
        })
        .unwrap();
    registry
}
fn record(name: &str, value: ComponentValue) -> ComponentRecord {
    ComponentRecord {
        type_name: name.into(),
        value,
    }
}

#[test]
fn serde_round_trip_stages_replacement_and_preserves_runtime_values() {
    let registry = registry();
    let mut source = Scene::new();
    let entity = source.spawn(Transform::default());
    source
        .insert_runtime_component(entity, Inventory { items: 42 })
        .unwrap();
    source.insert_runtime_component(entity, Health(91)).unwrap();
    source.insert_runtime_component(entity, Cache(3)).unwrap();
    let records = registry.capture_entity(&source, entity).unwrap();
    assert_eq!(
        records
            .iter()
            .map(|r| r.type_name.as_str())
            .collect::<Vec<_>>(),
        vec![Health::TYPE_NAME, Inventory::TYPE_NAME]
    );
    let encoded = serde_json::to_vec(&records).unwrap();
    let records = serde_json::from_slice(&encoded).unwrap();
    let prepared = registry.prepare_records(records).unwrap();
    let mut target = Scene::with_component_registry(Arc::new(registry.clone()));
    let target_entity = target.spawn(Transform::default());
    target
        .insert_component(target_entity, Inventory { items: 1 })
        .unwrap();
    target.insert_component(target_entity, Health(2)).unwrap();
    target
        .insert_runtime_component(target_entity, Cache(8))
        .unwrap();
    target
        .insert_runtime_component(target_entity, Unregistered(17))
        .unwrap();
    assert_eq!(
        prepared.apply(&mut target, target_entity).unwrap(),
        ComponentApplyReport {
            inserted: 2,
            removed: 2
        }
    );
    assert_eq!(
        target.runtime_component::<Inventory>(target_entity),
        Some(&Inventory { items: 42 })
    );
    assert_eq!(
        target.runtime_component::<Health>(target_entity),
        Some(&Health(91))
    );
    assert_eq!(
        target.runtime_component::<Cache>(target_entity),
        Some(&Cache(8))
    );
    assert_eq!(
        target
            .runtime_component::<Unregistered>(target_entity)
            .unwrap()
            .0,
        17
    );
    assert_eq!(
        registry.capture_entity(&target, target_entity).unwrap(),
        serde_json::from_slice::<Vec<ComponentRecord>>(&encoded).unwrap()
    );
    assert_eq!(
        registry
            .descriptor(Inventory::TYPE_NAME)
            .unwrap()
            .inspection
            .fields[0]
            .name,
        "items"
    );
    registry
        .prepare_records(Vec::new())
        .unwrap()
        .apply(&mut target, target_entity)
        .unwrap();
    assert!(!target.has_runtime_component::<Inventory>(target_entity));
    assert!(!target.has_runtime_component::<Health>(target_entity));
    assert!(target.has_runtime_component::<Cache>(target_entity));
}

#[test]
fn bad_unknown_runtime_duplicate_and_malformed_records_fail_before_publication() {
    let registry = registry();
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene
        .insert_runtime_component(entity, Inventory { items: 7 })
        .unwrap();
    let valid = record(Health::TYPE_NAME, ComponentValue::from(9));
    let cases = vec![
        record("game.unknown.v1", ComponentValue::Null),
        record(Cache::TYPE_NAME, ComponentValue::from(0)),
        record(Inventory::TYPE_NAME, serde_json::json!({"items":101})),
        record(
            Inventory::TYPE_NAME,
            serde_json::json!({"items":"wrong type"}),
        ),
        record(
            Inventory::TYPE_NAME,
            serde_json::json!({"items":1,"unknown":true}),
        ),
    ];
    for bad in cases {
        assert!(registry.prepare_records(vec![valid.clone(), bad]).is_err());
        assert_eq!(
            scene.runtime_component::<Inventory>(entity),
            Some(&Inventory { items: 7 })
        );
        assert!(!scene.has_runtime_component::<Health>(entity));
    }
    assert!(matches!(
        registry.prepare_records(vec![valid.clone(), valid]),
        Err(ComponentError::DuplicateRecord(_))
    ));
    assert!(
        serde_json::from_str::<ComponentRecord>(
            r#"{"type_name":"game.health.v1","value":1,"extra":true}"#
        )
        .is_err()
    );
}

#[test]
fn persistent_apply_requires_a_declared_schema_before_changing_target_data() {
    let registry = registry();
    let mut target = Scene::new();
    let entity = target.spawn(Transform::default());
    target
        .insert_runtime_component(entity, Inventory { items: 2 })
        .unwrap();
    let before = target.to_document().unwrap();
    let prepared = registry
        .prepare_records(vec![record(
            Inventory::TYPE_NAME,
            serde_json::json!({"items":7}),
        )])
        .unwrap();
    assert!(matches!(
        prepared.apply(&mut target, entity),
        Err(ComponentError::UnknownType(_))
    ));
    assert_eq!(
        target.runtime_component::<Inventory>(entity),
        Some(&Inventory { items: 2 })
    );
    assert_eq!(target.to_document().unwrap(), before);
}

#[test]
fn registration_errors_do_not_partially_install_descriptors() {
    #[derive(Clone)]
    struct Alias;
    impl Component for Alias {
        const TYPE_NAME: &'static str = Inventory::TYPE_NAME;
    }
    let mut registry = registry();
    let before = registry.descriptors().cloned().collect::<Vec<_>>();
    assert_eq!(
        registry.register_runtime::<Inventory>(Default::default(), |_| Ok(())),
        Err(ComponentError::AlreadyRegistered(Inventory::TYPE_NAME))
    );
    assert_eq!(
        registry.register_runtime::<Alias>(Default::default(), |_| Ok(())),
        Err(ComponentError::DuplicateTypeName(Inventory::TYPE_NAME))
    );
    let fields = vec![
        ComponentField {
            name: "same".into(),
            label: "one".into(),
            kind: ComponentFieldKind::Text
        };
        2
    ];
    assert!(
        registry
            .register_runtime::<Unregistered>(
                ComponentInspection {
                    label: "Example".into(),
                    fields
                },
                |_| Ok(())
            )
            .is_err()
    );
    assert_eq!(registry.descriptors().cloned().collect::<Vec<_>>(), before);
}

#[test]
fn target_preflight_rejects_stale_handles_and_conflicting_types_before_removal() {
    #[derive(Clone)]
    struct Alias;
    impl Component for Alias {
        const TYPE_NAME: &'static str = Inventory::TYPE_NAME;
    }
    let registry = registry();
    let mut scene = Scene::new();
    let stale = scene.spawn(Transform::default());
    scene.despawn(stale);
    let current = scene.spawn(Transform::default());
    scene.insert_runtime_component(current, Health(17)).unwrap();
    let records = vec![record(Health::TYPE_NAME, ComponentValue::from(99))];
    assert_eq!(
        registry
            .prepare_records(records.clone())
            .unwrap()
            .apply(&mut scene, stale),
        Err(ComponentError::MissingEntity)
    );
    scene.insert_runtime_component(current, Alias).unwrap();
    assert_eq!(
        registry
            .prepare_records(records)
            .unwrap()
            .apply(&mut scene, current),
        Err(ComponentError::DuplicateTypeName(Inventory::TYPE_NAME))
    );
    assert_eq!(
        scene.runtime_component::<Health>(current),
        Some(&Health(17))
    );
    assert!(scene.has_runtime_component::<Alias>(current));
    assert!(registry.capture_entity(&scene, current).is_err());
}

#[test]
fn validators_and_custom_encoder_errors_are_contextual() {
    let mut registry = registry();
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene
        .insert_runtime_component(entity, Inventory { items: 101 })
        .unwrap();
    assert!(matches!(
        registry.capture_entity(&scene, entity),
        Err(ComponentError::InvalidValue {
            stage: "validation",
            ..
        })
    ));
    scene.remove_runtime_component::<Inventory>(entity);
    scene.insert_runtime_component(entity, Cache(99)).unwrap();
    assert!(registry.validate_entity(&scene, entity).is_err());
    registry
        .register_persistent::<Unregistered>(
            Default::default(),
            ComponentCodec {
                encode: |_| Err("deliberate encoder failure".into()),
                decode: |_| Ok(Unregistered(0)),
            },
            |_| Ok(()),
        )
        .unwrap();
    scene
        .insert_runtime_component(entity, Unregistered(1))
        .unwrap();
    assert!(matches!(
        registry.capture_entity(&scene, entity),
        Err(ComponentError::InvalidValue {
            stage: "encoding",
            ..
        })
    ));
}

#[test]
fn value_and_snapshot_limits_bound_depth_nodes_and_encoded_bytes() {
    let registry = registry();
    assert_eq!(
        registry
            .prepare_records(vec![record(Health::TYPE_NAME, ComponentValue::Null); 1025])
            .unwrap_err(),
        ComponentError::Limit("records")
    );
    let mut deep = ComponentValue::Null;
    for _ in 0..65 {
        deep = ComponentValue::Array(vec![deep]);
    }
    assert_eq!(
        registry
            .prepare_records(vec![record(Health::TYPE_NAME, deep)])
            .unwrap_err(),
        ComponentError::Limit("JSON depth")
    );
    let wide = ComponentValue::Array(vec![ComponentValue::Null; 65_536]);
    assert_eq!(
        registry
            .prepare_records(vec![record(Health::TYPE_NAME, wide)])
            .unwrap_err(),
        ComponentError::Limit("JSON nodes")
    );
    let escaped = ComponentValue::String("\0".repeat(MAX_VALUE_BYTES / 6 + 1));
    assert_eq!(
        registry
            .prepare_records(vec![record(Health::TYPE_NAME, escaped)])
            .unwrap_err(),
        ComponentError::Limit("component JSON bytes")
    );
    let mut budget = 0;
    let near_limit = ComponentValue::String("x".repeat(MAX_VALUE_BYTES - 2));
    for _ in 0..15 {
        charge(&near_limit, "test", &mut budget).unwrap();
    }
    assert_eq!(
        charge(&near_limit, "test", &mut budget),
        Err(ComponentError::Limit("snapshot JSON bytes"))
    );
}

#[test]
fn codec_diagnostics_retain_bounded_valid_utf8_and_stage_context() {
    #[derive(Clone)]
    struct Trouble;
    impl Component for Trouble {
        const TYPE_NAME: &'static str = "game.trouble.v1";
    }
    let mut registry = ComponentRegistry::new();
    registry
        .register_persistent::<Trouble>(
            Default::default(),
            ComponentCodec {
                encode: |_| Err("界".repeat(3000)),
                decode: |_| Err("界".repeat(3000)),
            },
            |_| Ok(()),
        )
        .unwrap();
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene.insert_runtime_component(entity, Trouble).unwrap();
    let errors = [
        registry.capture_entity(&scene, entity).unwrap_err(),
        registry
            .prepare_records(vec![record(Trouble::TYPE_NAME, ComponentValue::Null)])
            .unwrap_err(),
    ];
    for (error, expected_stage) in errors.into_iter().zip(["encoding", "decoding"]) {
        let ComponentError::InvalidValue {
            type_name,
            stage,
            reason,
        } = error
        else {
            panic!("wrong error category");
        };
        assert_eq!(type_name, Trouble::TYPE_NAME);
        assert_eq!(stage, expected_stage);
        assert!(reason.len() <= 2048);
        assert!(reason.ends_with('…'));
        assert!(reason.starts_with('界'));
    }
}

#[test]
fn rejected_and_unprocessed_deep_values_drop_iteratively_on_a_small_stack() {
    fn deep() -> ComponentValue {
        let mut value = ComponentValue::Null;
        for index in 0..10_000 {
            value = if index % 2 == 0 {
                ComponentValue::Array(vec![value])
            } else {
                ComponentValue::Object([("child".into(), value)].into_iter().collect())
            };
        }
        value
    }
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let mut registry = registry();
            assert!(matches!(
                registry.prepare_records(vec![record("missing", deep())]),
                Err(ComponentError::UnknownType(_))
            ));
            assert_eq!(
                registry
                    .prepare_records(vec![record(Health::TYPE_NAME, deep())])
                    .unwrap_err(),
                ComponentError::Limit("JSON depth")
            );
            assert!(matches!(
                registry.prepare_records(vec![record(Cache::TYPE_NAME, deep())]),
                Err(ComponentError::RuntimeOnlyType(_))
            ));
            assert!(matches!(
                registry.prepare_records(vec![
                    record(Health::TYPE_NAME, ComponentValue::from(1)),
                    record(Health::TYPE_NAME, deep())
                ]),
                Err(ComponentError::DuplicateRecord(_))
            ));
            assert!(
                registry
                    .prepare_records(vec![
                        record("missing", ComponentValue::Null),
                        record(Health::TYPE_NAME, deep())
                    ])
                    .is_err()
            );
            let mut many = vec![record(Health::TYPE_NAME, ComponentValue::Null); 1025];
            many[0].value = deep();
            assert_eq!(
                registry.prepare_records(many).unwrap_err(),
                ComponentError::Limit("records")
            );
            #[derive(Clone)]
            struct DeepSource;
            impl Component for DeepSource {
                const TYPE_NAME: &'static str = "deep.source";
            }
            registry
                .register_persistent::<DeepSource>(
                    Default::default(),
                    ComponentCodec {
                        encode: |_| Ok(deep()),
                        decode: |_| Ok(DeepSource),
                    },
                    |_| Ok(()),
                )
                .unwrap();
            let mut scene = Scene::new();
            let entity = scene.spawn(Transform::default());
            scene.insert_runtime_component(entity, DeepSource).unwrap();
            assert_eq!(
                registry.capture_entity(&scene, entity),
                Err(ComponentError::Limit("JSON depth"))
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn game_field_edits_validate_and_preserve_neighbors_and_runtime_state() {
    let schema = Arc::new(registry());
    let mut scene = Scene::with_component_registry(schema.clone());
    let entity = scene.spawn(Transform::default());
    scene
        .insert_component(entity, Inventory { items: 8 })
        .unwrap();
    scene.insert_component(entity, Health(78)).unwrap();
    scene.insert_runtime_component(entity, Cache(3)).unwrap();
    let fields = scene.inspect_game_fields(entity).unwrap();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].value, 8);
    let before = scene.to_document().unwrap();
    for (ty, field, expected, next) in [
        (Inventory::TYPE_NAME, "items", 8.into(), 101.into()),
        (Inventory::TYPE_NAME, "items", 7.into(), 10.into()),
        (Inventory::TYPE_NAME, "items", 8.into(), "9".into()),
        (Inventory::TYPE_NAME, "oops", 8.into(), 9.into()),
        (Health::TYPE_NAME, "0", 78.into(), 8.into()),
        (Cache::TYPE_NAME, "0", 3.into(), 4.into()),
        (crate::RigidBody::TYPE_NAME, "mass", 1.into(), 2.into()),
    ] {
        assert!(
            scene
                .edit_game_field(entity, ty, field, &expected, &next)
                .is_err()
        );
        assert_eq!(scene.to_document().unwrap(), before);
    }
    let edited = scene
        .edit_game_field(entity, Inventory::TYPE_NAME, "items", &8.into(), &12.into())
        .unwrap();
    assert_eq!(edited, 12);
    assert_eq!(scene.runtime_component::<Health>(entity), Some(&Health(78)));
    assert_eq!(scene.runtime_component::<Cache>(entity), Some(&Cache(3)));
    let reference = scene.entity_ref(entity).unwrap();
    let restored =
        Scene::from_document_with_registry(&scene.to_document().unwrap(), schema).unwrap();
    assert_eq!(
        restored
            .inspect_game_fields(reference.resolved(&restored).unwrap())
            .unwrap()[0]
            .value,
        12
    );
    scene.despawn(entity);
    assert!(matches!(
        scene.edit_game_field(entity, Inventory::TYPE_NAME, "items", &12.into(), &7.into()),
        Err(ComponentError::MissingEntity)
    ));
}

#[test]
fn property_codec_rounding_is_reported_and_sibling_rewrites_are_rejected() {
    #[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
    struct Meter {
        value: f32,
        locked: bool,
    }
    impl Component for Meter {
        const TYPE_NAME: &'static str = "game.meter.v1";
    }
    let mut registry = ComponentRegistry::new();
    registry
        .register_persistent::<Meter>(
            ComponentInspection {
                label: "Meter".into(),
                fields: [
                    ("value", ComponentFieldKind::Number),
                    ("locked", ComponentFieldKind::ReadOnly),
                ]
                .into_iter()
                .map(|(name, kind)| ComponentField {
                    name: name.into(),
                    label: name.into(),
                    kind,
                })
                .collect(),
            },
            ComponentCodec {
                encode: |v| serde_json::to_value(v).map_err(|e| e.to_string()),
                decode: |v| {
                    let mut data: Meter = serde_json::from_value(v).map_err(|e| e.to_string())?;
                    if data.value > 1. {
                        data.locked = true;
                    }
                    Ok(data)
                },
            },
            |_| Ok(()),
        )
        .unwrap();
    let mut scene = Scene::with_component_registry(Arc::new(registry));
    let entity = scene.spawn(Transform::default());
    scene
        .insert_component(
            entity,
            Meter {
                value: 0.,
                locked: false,
            },
        )
        .unwrap();
    let initial = scene.inspect_game_fields(entity).unwrap();
    assert_eq!(initial.len(), 1);
    let actual = scene
        .edit_game_field(
            entity,
            Meter::TYPE_NAME,
            "value",
            &initial[0].value,
            &0.123456789_f64.into(),
        )
        .unwrap();
    assert_ne!(actual, 0.123456789_f64);
    assert_eq!(scene.inspect_game_fields(entity).unwrap()[0].value, actual);
    let before = scene.to_document().unwrap();
    assert!(
        scene
            .edit_game_field(entity, Meter::TYPE_NAME, "value", &actual, &2.into())
            .is_err()
    );
    assert!(
        scene
            .edit_game_field(
                entity,
                Meter::TYPE_NAME,
                "locked",
                &false.into(),
                &true.into()
            )
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
}

#[test]
fn entity_reference_field_checks_identity_without_retargeting_reused_slots() {
    #[derive(Clone, Debug, Serialize, Deserialize)]
    struct DoorLink {
        destination: Option<crate::EntityRef>,
    }
    impl Component for DoorLink {
        const TYPE_NAME: &'static str = "game.door-link.v1";
    }
    let mut registry = ComponentRegistry::new();
    registry
        .register_serde::<DoorLink>(
            ComponentInspection {
                label: "Door link".into(),
                fields: vec![ComponentField {
                    name: "destination".into(),
                    label: "Destination".into(),
                    kind: ComponentFieldKind::EntityReference,
                }],
            },
            |_| Ok(()),
        )
        .unwrap();
    let schema = std::sync::Arc::new(registry);
    let mut scene = Scene::with_component_registry(schema.clone());
    let owner = scene.spawn(Transform::default());
    let door = scene.spawn(Transform::default());
    let owner_ref = scene.entity_ref(owner).unwrap();
    let door_ref = scene.entity_ref(door).unwrap();
    scene
        .insert_component(owner, DoorLink { destination: None })
        .unwrap();
    let edit = |scene: &mut Scene, old: &ComponentValue, next: &ComponentValue| {
        scene.edit_game_field(owner, DoorLink::TYPE_NAME, "destination", old, next)
    };
    let empty = ComponentValue::Null;
    assert_eq!(scene.inspect_game_fields(owner).unwrap()[0].value, empty);
    let id = serde_json::to_value(&door_ref).unwrap();
    for invalid in ["0".into(), "02".into(), 2.into(), "54321".into()] {
        assert!(edit(&mut scene, &empty, &invalid).is_err());
    }
    assert_eq!(edit(&mut scene, &empty, &id).unwrap(), id);
    assert!(edit(&mut scene, &empty, &empty).is_err());
    scene.despawn(door);
    let replacement = scene.spawn(Transform::default());
    let other = serde_json::to_value(scene.entity_ref(replacement).unwrap()).unwrap();
    assert_ne!(other, id);
    let disk = scene.to_document().unwrap();
    let restored = Scene::from_document_with_registry(&disk, schema).unwrap();
    let saved = restored
        .runtime_component::<DoorLink>(owner_ref.resolved(&restored).unwrap())
        .unwrap();
    assert_eq!(saved.destination.as_ref(), Some(&door_ref));
    assert!(
        saved
            .destination
            .as_ref()
            .unwrap()
            .resolved(&restored)
            .is_none()
    );
    assert_eq!(edit(&mut scene, &id, &other).unwrap(), other);
    assert!(edit(&mut scene, &other, &id).is_err());
    assert_eq!(edit(&mut scene, &other, &empty).unwrap(), empty);
}

#[test]
fn asset_field_edits_validate_the_live_registry_codec_and_old_value() {
    use engine_core::AssetId;
    #[derive(Clone, Serialize, Deserialize)]
    struct Cue {
        clip: Option<AssetId>,
    }
    impl Component for Cue {
        const TYPE_NAME: &'static str = "game.cue.v1";
    }
    let allowed: AssetId = "00000000000000000000000000000001".parse().unwrap();
    let blocked: AssetId = "00000000000000000000000000000002".parse().unwrap();
    let mut schema = ComponentRegistry::new();
    schema
        .register_serde::<Cue>(
            ComponentInspection {
                label: "Cue".into(),
                fields: vec![ComponentField {
                    name: "clip".into(),
                    label: "Clip".into(),
                    kind: ComponentFieldKind::AssetReference,
                }],
            },
            |value| {
                if value.clip.is_some_and(|id| id.to_string().ends_with("02")) {
                    Err("clip unavailable for this cue".into())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap();
    let mut scene = Scene::with_component_registry(std::sync::Arc::new(schema));
    let owner = scene.spawn(Transform::default());
    scene.insert_component(owner, Cue { clip: None }).unwrap();
    let null = ComponentValue::Null;
    let value: ComponentValue = allowed.to_string().into();
    let bad: ComponentValue = blocked.to_string().into();
    assert_eq!(scene.inspect_game_fields(owner).unwrap()[0].value, null);
    let old = scene.to_document().unwrap();
    for (expected, next) in [(&null, &bad), (&bad, &value), (&null, &"no-id".into())] {
        assert!(
            scene
                .edit_game_field_with_assets(owner, Cue::TYPE_NAME, "clip", expected, next, |_| {
                    true
                })
                .is_err()
        );
    }
    assert!(
        scene
            .edit_game_field(owner, Cue::TYPE_NAME, "clip", &null, &value)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), old);
    scene
        .edit_game_field_with_assets(owner, Cue::TYPE_NAME, "clip", &null, &value, |id| {
            id == allowed
        })
        .unwrap();
    assert_eq!(
        scene.runtime_component::<Cue>(owner).unwrap().clip,
        Some(allowed)
    );
    scene
        .edit_game_field_with_assets(owner, Cue::TYPE_NAME, "clip", &value, &null, |_| false)
        .unwrap();
    assert!(
        scene
            .edit_game_field_with_assets(owner, Cue::TYPE_NAME, "clip", &null, &value, |_| false)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), old);
}
