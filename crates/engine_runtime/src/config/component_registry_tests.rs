use super::*;
use crate::{
    Component, ComponentCodec, ComponentError, ComponentInspection, ComponentRegistry,
    ComponentValue,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
#[derive(Clone)]
struct Value(u64);
impl Component for Value {
    const TYPE_NAME: &'static str = "test.config.value";
}
fn register(registry: &mut ComponentRegistry) -> Result<(), ComponentError> {
    registry.register_persistent::<Value>(
        ComponentInspection::default(),
        ComponentCodec {
            encode: |value| Ok(ComponentValue::from(value.0)),
            decode: |value| {
                value
                    .as_u64()
                    .map(Value)
                    .ok_or("unsigned value required".into())
            },
        },
        |_| Ok(()),
    )
}
struct Plugin(Arc<AtomicUsize>);
impl GamePlugin for Plugin {
    fn register_components(
        &mut self,
        registry: &mut ComponentRegistry,
    ) -> Result<(), ComponentError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        register(registry)
    }
}
#[test]
fn game_registration_runs_once_and_binds_the_initial_scene_schema() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut config = AppConfig::new("schema")
        .with_scene(Scene::new())
        .with_game_plugin(Plugin(calls.clone()));
    config.prepare_component_registry().unwrap();
    config.prepare_component_registry().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let mut scene = config.take_initial_scene().unwrap();
    assert!(Arc::ptr_eq(
        scene.component_registry(),
        config.component_registry()
    ));
    let entity = scene.spawn(crate::Transform::default());
    scene.insert_component(entity, Value(17)).unwrap();
    assert_eq!(
        scene.to_document().unwrap().entities[0].components[0].value,
        ComponentValue::from(17)
    );
}
#[test]
fn duplicate_game_registration_preserves_the_supplied_schema_and_scene() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut registry = ComponentRegistry::new();
    register(&mut registry).unwrap();
    let original = Arc::new(registry);
    let mut config = AppConfig::new("schema")
        .with_scene(Scene::with_component_registry(original.clone()))
        .with_game_plugin(Plugin(calls));
    assert_eq!(
        config.prepare_component_registry(),
        Err(ComponentError::AlreadyRegistered(Value::TYPE_NAME))
    );
    assert!(Arc::ptr_eq(config.component_registry(), &original));
    assert!(Arc::ptr_eq(
        config.take_initial_scene().unwrap().component_registry(),
        &original
    ));
}
