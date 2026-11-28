use super::*;

fn view(size: [u32; 2], camera: [f32; 3]) -> View {
    View::new(&Camera::new(camera, [0.; 3]), size).unwrap()
}

#[test]
fn rays_match_projected_points_with_wide_tall_and_high_dpi_viewports() {
    for size in [[1200, 600], [450, 1000], [3840, 2160]] {
        let view = view(size, [2., 1., 6.]);
        let point = DVec3::new(0.3, -0.6, -0.4);
        let pixel = view.screen(point).unwrap();
        let (origin, direction) = view.ray(pixel).unwrap();
        assert!((point - origin).cross(direction).length() < 1e-8);
        assert!(view.screen(DVec3::new(4., 2., 12.)).is_none());
        let mut scene = Scene::new();
        let entity = scene.spawn(Transform::default());
        let frame = Handles::build(
            Target::new(&scene, entity).unwrap(),
            view,
            Mode::Move,
            DVec3::ZERO,
            2.,
        )
        .unwrap();
        let x = &frame.segments[0];
        assert_eq!(frame.hit(x.a.lerp(x.b, 0.8)), Some(0));
        assert_eq!(frame.hit(DVec2::splat(-100.)), None);
    }
}

fn rotate_fixture() -> (Scene, Entity, Entity, DebugInspector, DVec2) {
    let mut scene = Scene::new();
    let parent = scene.spawn(Transform::default().with_scale_xyz([2., 1., 1.]));
    let child = scene.spawn(Transform::default());
    scene.set_parent(child, Some(parent)).unwrap();
    let size = [900, 600];
    let view = view(size, [0., 0., 5.]);
    let pivot = DVec3::ZERO;
    let frame = Handles::build(
        Target::new(&scene, child).unwrap(),
        view,
        Mode::Rotate,
        pivot,
        1.,
    )
    .unwrap();
    let start = frame.segments.first().unwrap().a;
    let mut debug = DebugInspector {
        viewport: Some(size),
        gizmo: Gizmo {
            mode: Mode::Rotate,
            frame: Some(frame),
            drag: None,
        },
        ..Default::default()
    };
    assert!(debug.start_drag(&scene, start.to_array()));
    (scene, parent, child, debug, view.screen(pivot).unwrap())
}

#[test]
fn unrepresentable_world_rotation_preserves_scene_and_edit_history() {
    let (mut scene, _, child, mut debug, c) = rotate_fixture();
    // A 45 degree world-axis rotation would require local shear under this parent.
    debug.move_drag((c + DVec2::new(42., -42.)).to_array());
    assert!(debug.finish_drag(&mut scene).is_err());
    assert_eq!(scene.local_transform(child), Some(Transform::default()));
    assert_eq!(debug.history.counts(), (0, 0));
}
#[test]
fn reparented_or_externally_moved_target_rejects_stale_release() {
    for reparent in [false, true] {
        let (mut scene, parent, child, mut debug, c) = rotate_fixture();
        debug.move_drag((c + DVec2::new(0., -60.)).to_array());
        if reparent {
            scene.set_parent(child, None).unwrap();
        } else {
            scene
                .try_set_local_transform(
                    parent,
                    Transform::default().with_translation([1., 2., 3.]),
                )
                .unwrap();
        }
        let current = scene.world_matrix(child);
        assert!(debug.finish_drag(&mut scene).is_err());
        assert_eq!(scene.world_matrix(child), current);
        assert_eq!(debug.history.counts(), (0, 0));
    }
}

#[test]
fn every_axis_translates_and_rotates_in_world_space_from_an_oblique_view() {
    let view = view([1280, 720], [4., 3., 6.]);
    let mut scene = Scene::new();
    let object = scene.spawn(Transform::default().with_translation([0.4, -0.1, 0.2]));
    let pivot = glam::Vec3::from(scene.local_transform(object).unwrap().translation).as_dvec3();
    for (i, axis) in DVec3::AXES.into_iter().enumerate() {
        let frame = Handles::build(
            Target::new(&scene, object).unwrap(),
            view,
            Mode::Move,
            pivot,
            1.,
        )
        .unwrap();
        let arm = &frame.segments[i];
        let p = arm.a.lerp(arm.b, 0.65);
        assert_eq!(frame.hit(p), Some(i));
        let start_world = pivot + axis * 0.3;
        let mut drag = Drag::start(
            &frame,
            &scene,
            Mode::Move,
            axis,
            view.screen(start_world).unwrap(),
        )
        .unwrap();
        drag.update(view.screen(start_world + axis * 1.25).unwrap())
            .unwrap();
        assert!((drag.delta.w_axis.truncate().as_dvec3() - axis * 1.25).length() < 1e-5);

        let frame = Handles::build(
            Target::new(&scene, object).unwrap(),
            view,
            Mode::Rotate,
            pivot,
            1.,
        )
        .unwrap();
        assert!(
            frame
                .segments
                .iter()
                .filter(|s| s.axis == i)
                .any(|s| frame.hit(s.a.lerp(s.b, 0.5)) == Some(i))
        );
        let radial = DVec3::AXES[(i + 1) % 3];
        let desired = DVec3::AXES[(i + 2) % 3];
        let mut drag = Drag::start(
            &frame,
            &scene,
            Mode::Rotate,
            axis,
            view.screen(pivot + radial).unwrap(),
        )
        .unwrap();
        drag.update(view.screen(pivot + desired).unwrap()).unwrap();
        assert!(
            (drag.delta.as_dmat4().transform_point3(pivot + radial) - (pivot + desired)).length()
                < 1e-5
        );
        assert!((drag.delta.as_dmat4().transform_point3(pivot) - pivot).length() < 1e-5);
    }
}
