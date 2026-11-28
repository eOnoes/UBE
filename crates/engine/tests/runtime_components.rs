//! A game consumer uses only the public facade.
use engine::{Component, ComponentError, Scene, Transform};
use engine::{ComponentCodec, ComponentInspection, ComponentRegistry, ComponentValue};

#[derive(Clone)]
struct Nearby(usize);
impl Component for Nearby {
    const TYPE_NAME: &'static str = "example.nearby.v1";
}

#[test]
fn game_defined_runtime_data_uses_public_scene_and_borrowed_queries() {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene.insert_runtime_component(entity, Nearby(3)).unwrap();
    assert_eq!(
        scene
            .runtime_for_each_mut::<Nearby>(|_, value| value.0 += 2)
            .unwrap()
            .matched,
        1
    );
    assert_eq!(scene.runtime_component::<Nearby>(entity).unwrap().0, 5);
    assert_eq!(
        scene
            .runtime_for_each2_mut::<Nearby, Nearby>(|_, _, _| {})
            .err(),
        Some(ComponentError::RepeatedMutableType)
    );
    assert!(scene.despawn(entity));
    assert!(scene.runtime_component::<Nearby>(entity).is_none());
}

#[test]
fn game_owned_codec_round_trips_through_public_registry_and_staged_apply() {
    let mut registry = ComponentRegistry::new();
    registry
        .register_persistent::<Nearby>(
            ComponentInspection::default(),
            ComponentCodec {
                encode: |value| Ok(ComponentValue::from(value.0 as u64)),
                decode: |value| {
                    usize::try_from(value.as_u64().ok_or("expected unsigned integer")?)
                        .map(Nearby)
                        .map_err(|error| error.to_string())
                },
            },
            |value| {
                if value.0 <= 100 {
                    Ok(())
                } else {
                    Err("too many nearby entities".into())
                }
            },
        )
        .unwrap();
    let mut scene = Scene::with_component_registry(std::sync::Arc::new(registry.clone()));
    let from = scene.spawn(Transform::default());
    let to = scene.spawn(Transform::default());
    scene.insert_component(from, Nearby(12)).unwrap();
    let records = registry.capture_entity(&scene, from).unwrap();
    let candidate = registry.prepare_records(records).unwrap();
    assert!(!scene.has_runtime_component::<Nearby>(to));
    candidate.apply(&mut scene, to).unwrap();
    assert_eq!(scene.runtime_component::<Nearby>(to).unwrap().0, 12);
}
