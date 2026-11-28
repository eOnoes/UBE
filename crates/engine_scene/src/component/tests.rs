use crate::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

macro_rules! data {
    ($name:ident) => {
        #[derive(Clone, Debug, Eq, PartialEq)]
        struct $name(usize);
        impl Component for $name {
            const TYPE_NAME: &'static str = stringify!($name);
        }
    };
}
data!(A);
data!(B);
data!(C);
data!(D);
data!(Missing);

#[test]
fn asset_binding_revisions_follow_identity_reuse_clones_and_loader_changes() {
    use crate::animator::{Animator, Playback, PlaybackMode};
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default());
    scene.set_model(e, Some(ModelReference::new("a.glb").unwrap()));
    let first = scene.asset_binding_revision();
    let mut branch = scene.clone();
    assert_eq!(first, branch.asset_binding_revision());
    branch.set_model(e, Some(ModelReference::new("b.glb").unwrap()));
    assert_ne!(first, branch.asset_binding_revision());
    assert_eq!(first, scene.asset_binding_revision());
    let mut state = Animator::new(Playback::clip("Walk", PlaybackMode::Loop));
    scene.try_set_animator(e, Some(state.clone())).unwrap();
    let animated = scene.asset_binding_revision();
    assert_ne!(first, animated);
    state.current.phase = 0.5;
    scene.try_set_animator(e, Some(state)).unwrap();
    scene
        .try_set_local_transform(e, Transform::default().with_translation([1., 0., 0.]))
        .unwrap();
    assert_eq!(animated, scene.asset_binding_revision());
    scene
        .try_set_material(e, Some(MaterialReference::new("paint.ubemat").unwrap()))
        .unwrap();
    let material = scene.asset_binding_revision();
    assert_ne!(material, animated);
    scene.try_set_animator(e, None).unwrap();
    assert_ne!(material, scene.asset_binding_revision());
    let before_remove = scene.asset_binding_revision();
    scene.despawn(e);
    let replacement = scene.spawn(Transform::default());
    assert_eq!(replacement.index(), e.index());
    assert_ne!(replacement, e);
    assert_ne!(before_remove, scene.asset_binding_revision());
    assert!(scene.material_entities().is_empty());
}

#[test]
fn mixed_slot_churn_matches_an_independent_entity_value_map() {
    use std::collections::HashMap;
    let mut scene = Scene::new();
    let mut handles = Vec::new();
    let mut expected = HashMap::new();
    let mut seed = 7u64;
    for step in 0..2_000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        if handles.is_empty() || seed.is_multiple_of(4) {
            handles.push(scene.spawn(Transform::default()));
        }
        let entity = handles[(seed as usize >> 8) % handles.len()];
        match (seed >> 32) % 3 {
            0 if scene.contains(entity) => {
                assert_eq!(
                    scene.insert_runtime_component(entity, A(step)).unwrap(),
                    expected.insert(entity, A(step))
                );
            }
            1 => {
                assert_eq!(
                    scene.remove_runtime_component::<A>(entity),
                    expected.remove(&entity)
                );
            }
            _ => {
                scene.despawn(entity);
                expected.remove(&entity);
            }
        }
        if step % 25 == 0 {
            let mut actual = HashMap::new();
            scene.runtime_for_each::<A>(|entity, value| {
                actual.insert(entity, value.clone());
            });
            let mut ordered: Vec<_> = expected
                .iter()
                .map(|(&entity, value)| (entity, value))
                .collect();
            ordered.sort_unstable_by_key(|(entity, _)| entity.index());
            assert_eq!(scene.components_in_slot_order::<A>(), ordered);
            let lookup = scene.component_lookup::<A>();
            for &handle in &handles {
                assert_eq!(lookup(handle), expected.get(&handle));
            }
            assert_eq!(actual, expected);
        }
    }
    let mut actual = HashMap::new();
    scene.runtime_for_each::<A>(|entity, value| {
        actual.insert(entity, value.clone());
    });
    assert_eq!(actual, expected);
}

#[test]
fn lifetime_swap_remove_reuse_and_clone_are_generation_checked() {
    let mut scene = Scene::new();
    let entities: Vec<_> = (0..4).map(|_| scene.spawn(Transform::default())).collect();
    for (index, &entity) in entities.iter().enumerate() {
        assert_eq!(scene.insert_runtime_component(entity, A(index)), Ok(None));
        scene.insert_runtime_component(entity, B(index)).unwrap();
    }
    assert_eq!(
        scene.insert_runtime_component(entities[1], A(8)),
        Ok(Some(A(1)))
    );
    assert_eq!(scene.remove_runtime_component::<A>(entities[1]), Some(A(8)));
    assert_eq!(scene.runtime_component::<A>(entities[3]), Some(&A(3)));
    assert!(scene.despawn(entities[0]));
    let replacement = scene.spawn(Transform::default());
    assert_eq!(replacement.index(), entities[0].index());
    assert_ne!(replacement.generation(), entities[0].generation());
    assert!(!scene.has_runtime_component::<B>(replacement));
    scene.insert_runtime_component(replacement, A(99)).unwrap();
    assert_eq!(
        scene.insert_runtime_component(entities[0], A(7)),
        Err(ComponentError::MissingEntity)
    );
    assert!(scene.runtime_component::<A>(entities[0]).is_none());
    assert!(scene.remove_runtime_component::<A>(entities[0]).is_none());
    let mut copy = scene.clone();
    copy.runtime_component_mut::<A>(replacement).unwrap().0 = 44;
    assert_eq!(scene.runtime_component::<A>(replacement), Some(&A(99)));
    assert_eq!(copy.runtime_component::<A>(replacement), Some(&A(44)));
    assert!(!scene.despawn(entities[0]));
    assert!(scene.has_runtime_component::<A>(replacement));
}

#[test]
fn one_to_four_type_joins_use_smallest_set_and_modify_only_intersection() {
    let mut scene = Scene::new();
    let mut expected = [0; 4];
    for index in 0..100_000 {
        let entity = scene.spawn(Transform::default());
        scene.insert_runtime_component(entity, A(index)).unwrap();
        if index % 2 == 0 {
            scene.insert_runtime_component(entity, B(index)).unwrap();
        }
        if index % 3 == 0 {
            scene.insert_runtime_component(entity, C(index)).unwrap();
        }
        if index % 5 == 0 {
            scene.insert_runtime_component(entity, D(index)).unwrap();
        }
        for (arity, divisor) in [1, 2, 6, 30].into_iter().enumerate() {
            if index % divisor == 0 {
                expected[arity] += 1;
            }
        }
    }
    let one = scene.runtime_for_each::<A>(|_, a| assert!(a.0 < 100_000));
    let two = scene.runtime_for_each2::<B, A>(|_, b, a| assert_eq!(b.0, a.0));
    let three = scene.runtime_for_each3::<A, B, C>(|_, a, b, c| assert_eq!((a.0, b.0), (c.0, c.0)));
    let four = scene.runtime_for_each4::<A, B, C, D>(|_, a, b, c, d| {
        assert_eq!((a.0, b.0, c.0), (d.0, d.0, d.0))
    });
    for (index, stats) in [one, two, three, four].into_iter().enumerate() {
        assert_eq!(stats.matched, expected[index]);
        assert_eq!(stats.probes, stats.candidates * (index + 1));
    }
    assert_eq!(
        [
            one.candidates,
            two.candidates,
            three.candidates,
            four.candidates
        ],
        [100_000, 50_000, 33_334, 20_000]
    );
    let write = scene
        .runtime_for_each4_mut::<A, B, C, D>(|_, a, b, c, d| {
            a.0 += 1;
            b.0 += 1;
            c.0 += 1;
            d.0 += 1;
        })
        .unwrap();
    assert_eq!(write, four);
    assert_eq!(
        scene
            .runtime_for_each3_mut::<D, C, B>(|_, _, _, _| {})
            .unwrap()
            .matched,
        expected[3]
    );
    assert_eq!(
        scene
            .runtime_for_each2_mut::<C, B>(|_, _, _| {})
            .unwrap()
            .matched,
        expected[2]
    );
    assert_eq!(
        scene
            .runtime_for_each_mut::<A>(|entity, a| {
                let original = entity.index() as usize;
                assert_eq!(a.0, original + usize::from(original.is_multiple_of(30)));
            })
            .unwrap()
            .matched,
        100_000
    );
    scene.runtime_for_each4::<A, B, C, D>(|_, a, b, c, d| {
        assert_eq!((a.0, b.0, c.0), (d.0, d.0, d.0))
    });
    scene.runtime_for_each2::<A, B>(|_, a, b| assert_eq!(a.0, b.0));
}

#[test]
fn absent_and_repeated_mutable_types_cannot_invoke_callback_or_modify_data() {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene.insert_runtime_component(entity, A(5)).unwrap();
    let absent = scene.runtime_for_each2_mut::<A, Missing>(|_, _, _| panic!("absent join"));
    assert_eq!(absent, Ok(QueryStats::default()));
    assert_eq!(
        scene.runtime_for_each2_mut::<Missing, Missing>(|_, _, _| panic!("repeated join")),
        Err(ComponentError::RepeatedMutableType)
    );
    assert_eq!(
        scene.runtime_for_each4_mut::<A, Missing, B, A>(|_, _, _, _, _| panic!("repeated join")),
        Err(ComponentError::RepeatedMutableType)
    );
    assert_eq!(scene.runtime_component::<A>(entity), Some(&A(5)));
    assert_eq!(
        scene
            .runtime_for_each2::<A, A>(|_, a, b| assert!(std::ptr::eq(a, b)))
            .matched,
        1
    );
}

#[test]
fn type_name_conflicts_reject_before_mutation() {
    #[derive(Clone)]
    struct Collision;
    impl Component for Collision {
        const TYPE_NAME: &'static str = "A";
    }
    #[derive(Clone)]
    struct Invalid;
    impl Component for Invalid {
        const TYPE_NAME: &'static str = "invalid name";
    }
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene.insert_runtime_component(entity, A(1)).unwrap();
    assert_eq!(
        scene.insert_runtime_component(entity, Collision).err(),
        Some(ComponentError::DuplicateTypeName("A"))
    );
    assert_eq!(
        scene.insert_runtime_component(entity, Invalid).err(),
        Some(ComponentError::InvalidTypeName)
    );
    assert!(!scene.has_runtime_component::<Collision>(entity));
    assert_eq!(scene.runtime_component::<A>(entity), Some(&A(1)));
}

#[test]
fn visits_borrow_values_and_despawn_drops_them() {
    struct Counted(Arc<AtomicUsize>, Arc<AtomicUsize>);
    impl Clone for Counted {
        fn clone(&self) -> Self {
            self.0.fetch_add(1, Ordering::SeqCst);
            Self(self.0.clone(), self.1.clone())
        }
    }
    impl Drop for Counted {
        fn drop(&mut self) {
            self.1.fetch_add(1, Ordering::SeqCst);
        }
    }
    impl Component for Counted {
        const TYPE_NAME: &'static str = "Counted";
    }
    let clones = Arc::new(AtomicUsize::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene
        .insert_runtime_component(entity, Counted(clones.clone(), drops.clone()))
        .unwrap();
    scene.runtime_for_each::<Counted>(|_, _| {});
    scene.runtime_for_each_mut::<Counted>(|_, _| {}).unwrap();
    assert_eq!(clones.load(Ordering::SeqCst), 0);
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    scene.despawn(entity);
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn runtime_only_policy_is_explicit_and_does_not_change_scene_format() {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    let before = serde_json::to_vec(&scene.to_document().unwrap()).unwrap();
    scene.insert_runtime_component(entity, A(42)).unwrap();
    assert_eq!(
        before,
        serde_json::to_vec(&scene.to_document().unwrap()).unwrap()
    );
    let restored = Scene::from_document(&scene.to_document().unwrap()).unwrap();
    assert_eq!(
        restored
            .runtime_for_each::<A>(|_, _| panic!("runtime-only data serialized"))
            .matched,
        0
    );
    assert_eq!(scene.runtime_component::<A>(entity), Some(&A(42)));
}
