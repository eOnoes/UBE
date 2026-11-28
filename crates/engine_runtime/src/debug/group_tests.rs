use super::*;
use engine_scene::Transform;

#[test]
fn rejected_group_world_rotation_and_out_of_bounds_move_leave_every_target_untouched() {
    let mut scene = Scene::new();
    let first = scene.spawn(Transform::default());
    let parent = scene.spawn(Transform::default().with_scale_xyz([2., 1., 1.]));
    let last = scene.spawn(Transform::default().with_translation([1., 0., 0.]));
    scene.set_parent(last, Some(parent)).unwrap();
    let mut editor = DebugInspector::default();
    editor.apply_pick(&scene, Some(first), false);
    editor.apply_pick(&scene, Some(last), true);
    for edit in [
        DebugEdit::RotateY(0.6),
        DebugEdit::Translate([engine_scene::MAX_COORDINATE, 0., 0.]),
    ] {
        let before = scene.to_document().unwrap();
        scene.take_physics_changes();
        assert!(editor.apply_edit(&mut scene, edit).is_err());
        assert_eq!(scene.to_document().unwrap(), before);
        assert!(scene.take_physics_changes().is_empty());
        assert_eq!(editor.history.counts(), (0, 0));
    }
}

#[test]
fn group_history_rejects_stale_members_and_changed_inherited_relationship_without_partial_undo() {
    let mut scene = Scene::new();
    let a = scene.spawn(Transform::default());
    let intermediate = scene.spawn(Transform::default());
    let child = scene.spawn(Transform::default());
    let b = scene.spawn(Transform::default());
    scene.set_parent(intermediate, Some(a)).unwrap();
    scene.set_parent(child, Some(intermediate)).unwrap();
    let mut editor = DebugInspector::default();
    for (i, e) in [a, child, b].into_iter().enumerate() {
        editor.apply_pick(&scene, Some(e), i > 0);
    }
    editor
        .apply_edit(&mut scene, DebugEdit::Translate([1., 0., 0.]))
        .unwrap();
    let moved = scene.local_transform(b).unwrap();
    for change_hierarchy in [false, true] {
        if change_hierarchy {
            scene.set_parent(intermediate, None).unwrap();
        } else {
            scene
                .try_set_local_transform(b, Transform::default().with_scale(2.))
                .unwrap();
        }
        let before = scene.to_document().unwrap();
        assert!(editor.apply_history(&mut scene, HistoryStep::Undo).is_err());
        assert_eq!(scene.to_document().unwrap(), before);
        assert_eq!(editor.history.counts(), (1, 0));
        if change_hierarchy {
            scene.set_parent(intermediate, Some(a)).unwrap();
        } else {
            scene.try_set_local_transform(b, moved).unwrap();
        }
    }
    editor.apply_pick(&scene, None, false);
    editor.apply_history(&mut scene, HistoryStep::Undo).unwrap();
    assert_eq!(
        editor
            .selected
            .iter()
            .map(|r| r.resolved(&scene).unwrap())
            .collect::<Vec<_>>(),
        [a, child, b]
    );
    editor.apply_history(&mut scene, HistoryStep::Redo).unwrap();
    assert_eq!(scene.local_transform(child).unwrap(), Transform::default());
}

#[test]
fn shift_tab_adds_invisible_entities_and_shift_click_toggles_the_active_member() {
    let mut scene = Scene::new();
    let a = scene.spawn(Transform::default());
    let b = scene.spawn(Transform::default());
    let mut editor = DebugInspector::default();
    assert_eq!(editor.cycle_selection(&scene, false), Some(a));
    assert_eq!(editor.cycle_selection(&scene, true), Some(b));
    editor.apply_pick(&scene, None, true);
    assert_eq!(editor.selected.len(), 2);
    editor.apply_pick(&scene, Some(b), true);
    assert_eq!(editor.selected_entity(&scene), Some(a));
    editor.apply_pick(&scene, Some(a), true);
    assert_eq!(editor.selected_entity(&scene), None);
}

#[test]
fn group_scale_preserves_proportions_and_inherits_the_keyboard_bounds() {
    let mut scene = Scene::new();
    let a = scene.spawn(
        Transform::default()
            .with_scale_xyz([4., 1., 1.])
            .with_translation([-2., 0., 0.]),
    );
    let b = scene.spawn(Transform::default().with_translation([1., 0., 0.]));
    let child = scene.spawn(Transform::default());
    scene.set_parent(child, Some(a)).unwrap();
    let mut editor = DebugInspector::default();
    for (i, e) in [a, child, b].into_iter().enumerate() {
        editor.apply_pick(&scene, Some(e), i > 0);
    }
    let initial = scene.to_document().unwrap();
    editor
        .apply_edit(&mut scene, DebugEdit::MultiplyScale(3.))
        .unwrap();
    let t = scene.local_transform(a).unwrap();
    assert_eq!(t.scale, [10., 2.5, 2.5]);
    assert_eq!(t.translation, [-6.5, 0., 0.]);
    assert_eq!(scene.local_transform(b).unwrap().translation, [1., 0., 0.]);
    assert_eq!(scene.local_transform(child), Some(Transform::default()));
    editor
        .apply_edit(&mut scene, DebugEdit::MultiplyScale(2.))
        .unwrap();
    assert_eq!(editor.history.counts(), (1, 0));
    editor.apply_history(&mut scene, HistoryStep::Undo).unwrap();
    assert_eq!(scene.to_document().unwrap(), initial);
}
