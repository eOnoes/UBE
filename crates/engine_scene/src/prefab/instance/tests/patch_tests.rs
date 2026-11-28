use super::*;
use crate::{ComponentCodec, PrefabComponentEdit, PrefabComponentPatch};

#[derive(Clone, Debug, PartialEq)]
struct Data(Value);
impl Component for Data {
    const TYPE_NAME: &'static str = "test.patch.data";
}
#[derive(Clone, Debug, PartialEq)]
struct Other(Value);
impl Component for Other {
    const TYPE_NAME: &'static str = "test.patch.other";
}
fn source(value: Value, other: Option<Value>) -> (PrefabDocument, Arc<ComponentRegistry>) {
    let mut schema = ComponentRegistry::new();
    schema
        .register_persistent::<Data>(
            Default::default(),
            ComponentCodec {
                encode: |v| Ok(v.0.clone()),
                decode: |v| Ok(Data(v)),
            },
            |_| Ok(()),
        )
        .unwrap();
    schema
        .register_persistent::<Other>(
            Default::default(),
            ComponentCodec {
                encode: |v| Ok(v.0.clone()),
                decode: |v| Ok(Other(v)),
            },
            |_| Ok(()),
        )
        .unwrap();
    let mut components = vec![ComponentRecord {
        type_name: Data::TYPE_NAME.into(),
        value,
    }];
    if let Some(value) = other {
        components.push(ComponentRecord {
            type_name: Other::TYPE_NAME.into(),
            value,
        });
    }
    (
        PrefabDocument {
            version: PREFAB_FORMAT_VERSION,
            id: "00000000000000000000000000000031".parse().unwrap(),
            nodes: vec![PrefabNode {
                key: "door".into(),
                name: "Door".into(),
                parent: None,
                data: PrefabNodeData {
                    components,
                    ..Default::default()
                },
            }],
            mounts: Vec::new(),
        },
        Arc::new(schema),
    )
}
fn library(doc: &PrefabDocument, schema: &Arc<ComponentRegistry>) -> PrefabLibrary {
    let mut lib = PrefabLibrary::new(schema.clone());
    lib.insert(doc).unwrap();
    lib
}
fn live(doc: &PrefabDocument, schema: &Arc<ComponentRegistry>) -> (Scene, EntityRef) {
    let mut scene = Scene::with_component_registry(schema.clone());
    let root = scene
        .instantiate_prefab(
            &library(doc, schema).prepare(doc.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let member = scene.prefab_member(root, "nodes/door").unwrap();
    (scene, member)
}
fn restore(
    saved: &SceneDocument,
    doc: &PrefabDocument,
    schema: &Arc<ComponentRegistry>,
) -> Result<Scene, SceneDataError> {
    Scene::from_document_with_prefabs(saved, schema.clone(), &library(doc, schema))
}

#[test]
fn nested_properties_preserve_intent_and_allow_unedited_new_defaults_in_three_sessions() {
    let (mut doc, schema) = source(
        json!({"health":100,"maximum":100,"appearance":{"color":"blue","emissive":0},"inventory":[1,2],"nullable":null,"remove_me":5,"a/b":{"~leaf":1}}),
        Some(json!("old")),
    );
    let (mut scene, member) = live(&doc, &schema);
    let entity = member.resolved(&scene).unwrap();
    let changed = json!({"health":75,"maximum":100,"appearance":{"color":"red","emissive":0},"inventory":[2,3],"nullable":null,"extra":9,"a/b":{"~leaf":2}});
    scene.insert_component(entity, Data(changed)).unwrap();
    let mut saved = scene.to_document().unwrap();
    assert!(!saved.prefabs[0].overrides.contains_key("nodes/door"));
    let patches = &saved.prefabs[0].component_patches["nodes/door"];
    let pointers = patches
        .iter()
        .map(|p| p.pointer.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        pointers,
        std::collections::BTreeSet::from([
            "/a~1b/~0leaf",
            "/appearance/color",
            "/extra",
            "/health",
            "/inventory",
            "/remove_me"
        ])
    );
    assert!(matches!(
        patches
            .iter()
            .find(|p| p.pointer == "/extra")
            .unwrap()
            .change,
        PrefabComponentEdit::Set {
            was_present: false,
            ..
        }
    ));
    assert!(matches!(
        patches
            .iter()
            .find(|p| p.pointer == "/remove_me")
            .unwrap()
            .change,
        PrefabComponentEdit::Remove
    ));
    for (maximum, health, emissive, extra) in [(150, 75, 1, 9), (200, 90, 2, 10)] {
        doc.nodes[0].data.components[0].value = json!({"health":health,"maximum":maximum,"appearance":{"color":"red","emissive":emissive},"inventory":[8,9],"nullable":"updated","remove_me":6,"extra":extra,"a/b":{"~leaf":2}});
        doc.nodes[0].data.components[1].value = json!("updated other component");
        let loaded = restore(&saved, &doc, &schema).unwrap();
        let e = member.resolved(&loaded).unwrap();
        let value = &loaded.component::<Data>(e).unwrap().0;
        assert_eq!(value["health"], 75);
        assert_eq!(value["maximum"], maximum);
        assert_eq!(
            value["appearance"],
            json!({"color":"red","emissive":emissive})
        );
        assert_eq!(value["inventory"], json!([2, 3]));
        assert_eq!(value["nullable"], "updated");
        assert_eq!(value["extra"], 9);
        assert!(value.get("remove_me").is_none());
        assert_eq!(value["a/b"]["~leaf"], 2);
        assert_eq!(
            loaded.component::<Other>(e).unwrap().0,
            json!("updated other component")
        );
        let bytes = serde_json::to_vec(&loaded.to_document().unwrap()).unwrap();
        saved = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.prefabs[0].component_patches["nodes/door"].len(), 6);
    }
}

#[test]
fn null_payload_and_component_absence_are_distinct_and_added_components_survive_new_bases() {
    let (mut doc, schema) = source(json!({"health":100}), None);
    let (mut scene, member) = live(&doc, &schema);
    let e = member.resolved(&scene).unwrap();
    scene.insert_component(e, Data(Value::Null)).unwrap();
    scene
        .insert_component(e, Other(json!({"added":true})))
        .unwrap();
    let saved: SceneDocument =
        serde_json::from_slice(&serde_json::to_vec(&scene.to_document().unwrap()).unwrap())
            .unwrap();
    let patches = &saved.prefabs[0].component_patches["nodes/door"];
    assert_eq!(patches.len(), 2);
    assert!(matches!(
        &patches[0].change,
        PrefabComponentEdit::Set {
            was_present: true,
            value: Value::Null
        }
    ));
    assert!(matches!(
        &patches[1].change,
        PrefabComponentEdit::Set {
            was_present: false,
            ..
        }
    ));
    doc.nodes[0].data.components.push(ComponentRecord {
        type_name: Other::TYPE_NAME.into(),
        value: json!("new base"),
    });
    let loaded = restore(&saved, &doc, &schema).unwrap();
    let e = member.resolved(&loaded).unwrap();
    assert_eq!(loaded.component::<Data>(e), Some(&Data(Value::Null)));
    assert_eq!(
        loaded.component::<Other>(e).unwrap().0,
        json!({"added":true})
    );
    let mut removed = loaded;
    removed.remove_component::<Data>(e).unwrap();
    let saved = removed.to_document().unwrap();
    assert!(
        saved.prefabs[0].component_patches["nodes/door"]
            .iter()
            .any(|p| p.type_name == Data::TYPE_NAME
                && matches!(p.change, PrefabComponentEdit::Remove))
    );
    let loaded = restore(&saved, &doc, &schema).unwrap();
    assert!(
        loaded
            .component::<Data>(member.resolved(&loaded).unwrap())
            .is_none()
    );
}

#[test]
fn legacy_whole_component_lists_remain_whole_overrides_without_silent_reinterpretation() {
    let (mut doc, schema) = source(json!({"health":100,"maximum":100}), Some(json!("old")));
    let (mut scene, member) = live(&doc, &schema);
    let e = member.resolved(&scene).unwrap();
    scene
        .insert_component(e, Data(json!({"health":75,"maximum":100})))
        .unwrap();
    let mut saved = scene.to_document().unwrap();
    saved.prefabs[0].component_patches.clear();
    saved.prefabs[0].overrides.insert(
        "nodes/door".into(),
        BTreeMap::from([(
            "components".into(),
            serde_json::to_value(
                scene
                    .component_registry()
                    .capture_entity(&scene, e)
                    .unwrap(),
            )
            .unwrap(),
        )]),
    );
    let json = serde_json::to_value(&saved).unwrap();
    assert!(json["prefabs"][0].get("component_patches").is_none());
    let saved: SceneDocument = serde_json::from_value(json).unwrap();
    doc.nodes[0].data.components[0].value = json!({"health":90,"maximum":200});
    doc.nodes[0].data.components[1].value = json!("new other");
    let loaded = restore(&saved, &doc, &schema).unwrap();
    let e = member.resolved(&loaded).unwrap();
    assert_eq!(
        loaded.component::<Data>(e).unwrap().0,
        json!({"health":75,"maximum":100})
    );
    assert_eq!(loaded.component::<Other>(e).unwrap().0, json!("old"));
    let next = loaded.to_document().unwrap();
    assert!(next.prefabs[0].component_patches.is_empty());
    assert!(next.prefabs[0].overrides["nodes/door"].contains_key("components"));
}

fn patch(pointer: &str, change: PrefabComponentEdit) -> PrefabComponentPatch {
    PrefabComponentPatch {
        type_name: Data::TYPE_NAME.into(),
        pointer: pointer.into(),
        change,
    }
}
#[test]
fn malformed_overlapping_orphaned_and_array_index_edits_reject_instead_of_losing_intent() {
    let (doc, schema) = source(json!({"a":{"b":1},"a-":1,"items":[1,2]}), None);
    let (scene, _) = live(&doc, &schema);
    let saved = scene.to_document().unwrap();
    let set = || PrefabComponentEdit::Set {
        was_present: true,
        value: json!(2),
    };
    for case in 0..13 {
        let mut bad = saved.clone();
        let edits = match case {
            0 => vec![
                patch("/a", set()),
                patch("/a-", set()),
                patch("/a/b", set()),
            ],
            1 => vec![
                patch("/a/b", set()),
                patch("/a/b", PrefabComponentEdit::Remove),
            ],
            2 => vec![patch("/a~2b", set())],
            3 => vec![patch("/items/0", set())],
            4 => vec![patch("/missing", set())],
            5 => vec![patch("/missing", PrefabComponentEdit::Remove)],
            6 => vec![patch(&format!("/{}", "x".repeat(4096)), set())],
            7 => vec![patch(&"/x".repeat(65), set())],
            8 => vec![PrefabComponentPatch {
                type_name: "unregistered".into(),
                pointer: String::new(),
                change: PrefabComponentEdit::Set {
                    was_present: false,
                    value: json!(null),
                },
            }],
            9 => {
                bad.prefabs[0].overrides.insert(
                    "nodes/door".into(),
                    BTreeMap::from([("components".into(), json!([]))]),
                );
                vec![patch("/a", set())]
            }
            10 => vec![patch("/a", PrefabComponentEdit::Remove); 65_537],
            11 => vec![patch(
                "",
                PrefabComponentEdit::Set {
                    was_present: true,
                    value: Value::String("x".repeat(1024 * 1024 + 1)),
                },
            )],
            12 => (0..20)
                .map(|index| {
                    patch(
                        &format!("/field{index}"),
                        PrefabComponentEdit::Set {
                            was_present: false,
                            value: Value::String("x".repeat(900_000)),
                        },
                    )
                })
                .collect(),
            _ => unreachable!(),
        };
        bad.prefabs[0]
            .component_patches
            .insert("nodes/door".into(), edits);
        let error = restore(&bad, &doc, &schema).unwrap_err();
        match case {
            10 => assert!(
                matches!(error,SceneDataError::Invalid(reason) if reason.contains("count exceeds65536"))
            ),
            11 => assert!(matches!(
                error,
                SceneDataError::Component(crate::ComponentError::Limit("component JSON bytes"))
            )),
            12 => assert!(matches!(
                error,
                SceneDataError::Component(crate::ComponentError::Limit("snapshot JSON bytes"))
            )),
            _ => {}
        }
    }
    assert_eq!(scene.to_document().unwrap(), saved);
}

#[test]
fn editing_one_small_field_does_not_rewrite_or_hit_limits_for_other_large_component_values() {
    let large = "x".repeat(600_000);
    let (doc, schema) = source(
        json!({"health":100,"large":large}),
        Some(json!("y".repeat(600_000))),
    );
    let (mut scene, member) = live(&doc, &schema);
    let e = member.resolved(&scene).unwrap();
    let mut data = scene.component::<Data>(e).unwrap().clone();
    data.0["health"] = json!(75);
    scene.insert_component(e, data).unwrap();
    let saved = scene.to_document().unwrap();
    let bytes = serde_json::to_vec(&saved).unwrap();
    assert!(bytes.len() < 2048);
    assert_eq!(saved.prefabs[0].component_patches["nodes/door"].len(), 1);
    let loaded = restore(&saved, &doc, &schema).unwrap();
    assert_eq!(
        loaded
            .component::<Data>(member.resolved(&loaded).unwrap())
            .unwrap()
            .0["health"],
        75
    );
}

#[test]
fn malicious_deep_set_payload_is_rejected_before_cloning_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let (doc, schema) = source(json!({"health":100}), None);
            let (scene, _) = live(&doc, &schema);
            let mut saved = scene.to_document().unwrap();
            let mut value = Value::Null;
            for _ in 0..10000 {
                value = Value::Array(vec![value]);
            }
            saved.prefabs[0].component_patches.insert(
                "nodes/door".into(),
                vec![patch(
                    "/health",
                    PrefabComponentEdit::Set {
                        was_present: true,
                        value,
                    },
                )],
            );
            assert!(matches!(
                restore(&saved, &doc, &schema),
                Err(SceneDataError::Component(crate::ComponentError::Limit(
                    "JSON depth"
                )))
            ));
            let edit = &mut saved.prefabs[0]
                .component_patches
                .get_mut("nodes/door")
                .unwrap()[0]
                .change;
            let PrefabComponentEdit::Set { mut value, .. } =
                std::mem::replace(edit, PrefabComponentEdit::Remove)
            else {
                unreachable!()
            };
            while let Value::Array(mut values) = value {
                value = values.pop().unwrap();
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[derive(Clone)]
struct Transient;
impl Component for Transient {
    const TYPE_NAME: &'static str = "test.patch.transient";
}
#[test]
fn resulting_values_still_obey_game_validators_and_component_persistence_policies() {
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct Coupled {
        current: u32,
        maximum: u32,
    }
    impl Component for Coupled {
        const TYPE_NAME: &'static str = "test.patch.coupled";
    }
    let (mut coupled_doc, _) = source(Value::Null, None);
    coupled_doc.nodes[0].data.components = vec![ComponentRecord {
        type_name: Coupled::TYPE_NAME.into(),
        value: json!({"current":100,"maximum":100}),
    }];
    let mut coupled_schema = ComponentRegistry::new();
    coupled_schema
        .register_serde::<Coupled>(Default::default(), |value| {
            if value.current <= value.maximum {
                Ok(())
            } else {
                Err("current exceeds maximum".into())
            }
        })
        .unwrap();
    let coupled_schema = Arc::new(coupled_schema);
    let (mut coupled_scene, member) = live(&coupled_doc, &coupled_schema);
    let e = member.resolved(&coupled_scene).unwrap();
    coupled_scene
        .insert_component(
            e,
            Coupled {
                current: 150,
                maximum: 200,
            },
        )
        .unwrap();
    let saved = coupled_scene.to_document().unwrap();
    let loaded = restore(&saved, &coupled_doc, &coupled_schema).unwrap();
    assert_eq!(
        loaded.component::<Coupled>(member.resolved(&loaded).unwrap()),
        Some(&Coupled {
            current: 150,
            maximum: 200
        })
    );
    let mut bad = saved.clone();
    let PrefabComponentEdit::Set { value, .. } = &mut bad.prefabs[0]
        .component_patches
        .get_mut("nodes/door")
        .unwrap()[0]
        .change
    else {
        unreachable!()
    };
    *value = json!(250);
    assert!(restore(&bad, &coupled_doc, &coupled_schema).is_err());
    assert_eq!(coupled_scene.to_document().unwrap(), saved);
    let (doc, lib) = super::fixture();
    let mut scene = Scene::with_component_registry(lib.component_registry().clone());
    scene
        .instantiate_prefab(&lib.prepare(doc.id).unwrap(), Transform::default(), None)
        .unwrap();
    let mut saved = scene.to_document().unwrap();
    saved.prefabs[0].component_patches.insert(
        "nodes/door".into(),
        vec![PrefabComponentPatch {
            type_name: Health::TYPE_NAME.into(),
            pointer: String::new(),
            change: PrefabComponentEdit::Set {
                was_present: true,
                value: json!(101),
            },
        }],
    );
    assert!(matches!(
        Scene::from_document_with_prefabs(&saved, lib.component_registry().clone(), &lib),
        Err(SceneDataError::Component(
            crate::ComponentError::InvalidValue { .. }
        ))
    ));
    let (doc, schema) = source(json!({"health":100}), None);
    let mut registry = schema.as_ref().clone();
    registry
        .register_runtime::<Transient>(Default::default(), |_| Ok(()))
        .unwrap();
    let schema = Arc::new(registry);
    let (scene, _) = live(&doc, &schema);
    let saved = scene.to_document().unwrap();
    for name in [Transient::TYPE_NAME, <BoxCollider as Component>::TYPE_NAME] {
        let mut bad = saved.clone();
        bad.prefabs[0].component_patches.insert(
            "nodes/door".into(),
            vec![PrefabComponentPatch {
                type_name: name.into(),
                pointer: String::new(),
                change: PrefabComponentEdit::Set {
                    was_present: false,
                    value: Value::Null,
                },
            }],
        );
        let error = restore(&bad, &doc, &schema).unwrap_err();
        if name == Transient::TYPE_NAME {
            assert!(
                matches!(error,SceneDataError::Component(crate::ComponentError::RuntimeOnlyType(found)) if found==name)
            );
        } else {
            assert!(
                matches!(error,SceneDataError::Component(crate::ComponentError::EngineOwned(found)) if found==name)
            );
        }
    }
    assert_eq!(scene.to_document().unwrap(), saved);
}

#[test]
fn empty_and_numeric_object_keys_work_while_orphaned_existing_properties_remain_errors() {
    let (mut doc, schema) = source(json!({"":1,"0":2,"health":100}), None);
    let (mut scene, member) = live(&doc, &schema);
    let e = member.resolved(&scene).unwrap();
    scene
        .insert_component(e, Data(json!({"":3,"0":4,"health":75})))
        .unwrap();
    let saved = scene.to_document().unwrap();
    let loaded = restore(&saved, &doc, &schema).unwrap();
    assert_eq!(
        loaded
            .component::<Data>(member.resolved(&loaded).unwrap())
            .unwrap()
            .0,
        json!({"":3,"0":4,"health":75})
    );
    doc.nodes[0].data.components[0]
        .value
        .as_object_mut()
        .unwrap()
        .remove("health");
    assert!(restore(&saved, &doc, &schema).is_err());
    assert_eq!(scene.to_document().unwrap(), saved);
}

#[test]
fn codec_normalization_cannot_silently_discard_a_targeted_set_or_restore_a_removal() {
    #[derive(Clone, Serialize, Deserialize)]
    struct Canonical {
        #[serde(default)]
        current: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        optional: Option<u32>,
    }
    impl Component for Canonical {
        const TYPE_NAME: &'static str = "test.patch.canonical";
    }
    let (mut doc, _) = source(Value::Null, None);
    doc.nodes[0].data.components = vec![ComponentRecord {
        type_name: Canonical::TYPE_NAME.into(),
        value: json!({"current":100}),
    }];
    let mut schema = ComponentRegistry::new();
    schema
        .register_serde::<Canonical>(Default::default(), |_| Ok(()))
        .unwrap();
    let schema = Arc::new(schema);
    let (scene, _) = live(&doc, &schema);
    let saved = scene.to_document().unwrap();
    for (pointer, change) in [
        (
            "/unknown",
            PrefabComponentEdit::Set {
                was_present: false,
                value: json!(1),
            },
        ),
        (
            "/optional",
            PrefabComponentEdit::Set {
                was_present: false,
                value: Value::Null,
            },
        ),
        ("/current", PrefabComponentEdit::Remove),
    ] {
        let mut bad = saved.clone();
        bad.prefabs[0].component_patches.insert(
            "nodes/door".into(),
            vec![PrefabComponentPatch {
                type_name: Canonical::TYPE_NAME.into(),
                pointer: pointer.into(),
                change,
            }],
        );
        let reason = restore(&bad, &doc, &schema).unwrap_err().to_string();
        assert!(
            reason.contains("codec") && reason.contains(pointer),
            "{reason}"
        );
    }
    assert_eq!(scene.to_document().unwrap(), saved);
}
