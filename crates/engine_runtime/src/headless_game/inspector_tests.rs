#[cfg(feature = "asset-tools")]
mod district;
use super::*;
use engine_platform::{Key, KeyInput};
use std::path::PathBuf;

fn key(host: &mut GameHost, key: Key, pressed: bool) {
    host.app.on_event(PlatformEvent::KeyboardInput(KeyInput {
        key,
        pressed,
        repeat: false,
    }));
    assert!(host.app.error.is_none());
}

fn press(host: &mut GameHost, chord: &[Key]) {
    for &k in chord {
        key(host, k, true);
    }
    for &k in chord.iter().rev() {
        key(host, k, false);
    }
}

fn click_view(
    host: &mut GameHost,
    eye: [f32; 3],
    target: [f32; 3],
    size: [u32; 2],
    cursor: [f64; 2],
) -> Option<Entity> {
    host.app.debug.viewport = Some(size);
    host.app
        .on_mouse_button_at(InputMouseButton::Left, true, Some(cursor));
    let (pixel, toggle) = host.app.debug.pending_pick.take().unwrap();
    let picked = host.pick_view(eye, target, size, pixel).unwrap();
    let app = &mut host.app;
    app.debug
        .apply_viewport_pick(app.simulation.as_ref().unwrap().scene(), picked, toggle);
    picked
}

fn image(host: &mut GameHost) -> Vec<u8> {
    host.capture_view([0., 2., 3.5], [0., 2., 0.], 320, 240)
        .unwrap()
        .rgba8
}

fn distance(host: &GameHost) -> f32 {
    host.app
        .physics
        .as_ref()
        .unwrap()
        .queries()
        .raycast([3., 2., 0.], [-1., 0., 0.], 6., Default::default())
        .unwrap()
        .unwrap()
        .distance
}

#[test]
#[ignore = "offscreen graphics, native inspector command routing, physics, workspace save and reload"]
fn inspector_undo_redo_updates_render_collision_and_saved_scene() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = workspace.join("artifacts/phase-8").join(format!(
        "history-{}",
        engine_core::AssetId::random().unwrap()
    ));
    std::fs::create_dir_all(&out).unwrap();
    let path = out.join("work.scene.json");
    let mut scene = Scene::new();
    let object = scene.spawn(Transform::default().with_translation([0., 2., 0.]));
    scene.set_model(
        object,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    scene.set_collider(object, Some(BoxCollider::new([0.5; 3]).unwrap()));
    let marker = scene.spawn(Transform::default());
    let marker = scene.entity_ref(marker).unwrap();
    let object = scene.entity_ref(object).unwrap();
    let config = AppConfig::new("Inspector history check")
        .with_scene(scene)
        .with_asset_root(workspace.join("assets"))
        .with_workspace_scene_path(&path)
        .with_development_watch(None)
        .with_development_cook_cache(None)
        .without_audio();
    let mut host = GameHost::new(config, [10., 2., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.app.focused = true;
    let initial = image(&mut host);
    let initial_distance = distance(&host);
    press(&mut host, &[Key::F3]);
    press(&mut host, &[Key::ArrowRight]);
    let edited = image(&mut host);
    assert_eq!(initial.len(), 320 * 240 * 4);
    assert!(initial != edited);
    assert!((initial_distance - distance(&host) - 0.1).abs() < 1e-5);
    press(&mut host, &[Key::F5]);
    let disk = engine_scene::load_scene(&path).unwrap();
    assert_eq!(
        disk.local_transform(object.resolved(&disk).unwrap())
            .unwrap()
            .translation,
        [0.1, 2., 0.]
    );
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    assert!(image(&mut host) == initial);
    assert_eq!(initial_distance, distance(&host));
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let before = std::fs::read(&path).unwrap();
        // An editor with a non-delete-sharing handle prevents replacement.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)
            .unwrap();
        press(&mut host, &[Key::F5]);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(image(&mut host) == initial);
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
        drop(held);
        press(&mut host, &[Key::F5]);
        assert_ne!(std::fs::read(&path).unwrap(), before);
    }
    press(&mut host, &[Key::ControlRight, Key::ShiftLeft, Key::Z]);
    assert!(image(&mut host) == edited);
    press(&mut host, &[Key::ControlRight, Key::Z]);
    press(&mut host, &[Key::ControlLeft, Key::Y]);
    assert!(image(&mut host) == edited);
    press(&mut host, &[Key::F5]);
    let id = marker.resolved(host.scene()).unwrap();
    host.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .try_set_local_transform(id, Transform::default().with_scale(2.))
        .unwrap();
    press(&mut host, &[Key::F9]);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        host.poll().unwrap();
        host.app.poll_scene_reload();
        if host
            .scene()
            .local_transform(marker.resolved(host.scene()).unwrap())
            == Some(Transform::default())
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "F9 did not publish the workspace scene"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    assert!(image(&mut host) == edited, "undo crossed scene replacement");
    let changed_pixels = initial
        .as_chunks::<4>()
        .0
        .iter()
        .zip(edited.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    let report = serde_json::json!({"changed_pixels":changed_pixels,"initial_ray_distance":initial_distance,"restored_edit_ray_distance":distance(&host),"undo_image_exact":true,"redo_image_exact":true,"reloaded_history_empty":true});
    std::fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    host.shutdown().unwrap();
    println!("INSPECTOR_HISTORY {}", out.display());
}

#[test]
#[ignore = "offscreen graphics, physical pixel picking and inspector input"]
fn inspector_mouse_picks_front_model_without_collision_and_clears_on_sky() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut scene = Scene::new();
    let back = scene.spawn(Transform::default().with_scale(2.));
    let front = scene.spawn(Transform::default().with_translation([0., 0., 2.]));
    for entity in [back, front] {
        scene.set_model(
            entity,
            Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
        );
        assert!(scene.collider(entity).is_none());
    }
    let config = AppConfig::new("Inspector mouse selection")
        .with_scene(scene)
        .with_asset_root(workspace.join("assets"))
        .with_development_watch(None)
        .with_development_cook_cache(None)
        .without_audio();
    let mut host = GameHost::new(config, [12., 2., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.app.focused = true;
    press(&mut host, &[Key::F3]);
    let eye = [0., 0., 5.];
    let target = [0.; 3];
    let size = [320, 240];
    let click = |host: &mut GameHost, cursor| click_view(host, eye, target, size, cursor);
    assert_eq!(click(&mut host, [160.8, 120.2]), Some(front));
    press(&mut host, &[Key::ArrowRight]);
    assert_eq!(
        host.scene().local_transform(front).unwrap().translation,
        [0.1, 0., 2.]
    );
    assert_eq!(
        host.scene().local_transform(back).unwrap().translation,
        [0.; 3]
    );
    assert_eq!(click(&mut host, [1., 1.]), None);
    press(&mut host, &[Key::ArrowRight]);
    assert_eq!(
        host.scene().local_transform(front).unwrap().translation,
        [0.1, 0., 2.]
    );
    assert_eq!(
        host.scene().local_transform(back).unwrap().translation,
        [0.; 3]
    );
    assert_eq!(
        host.pick_view([0., 0., -5.], target, size, [160, 120])
            .unwrap(),
        Some(back)
    );
    assert!(host.pick_view(eye, target, size, [320, 120]).is_err());
    host.app.on_event(PlatformEvent::Focused(false));
    host.app
        .on_mouse_button_at(InputMouseButton::Left, true, Some([160., 120.]));
    assert!(host.app.debug.pending_pick.is_none());
    host.shutdown().unwrap();
}

#[test]
#[ignore = "offscreen viewport handles, drag preview, physics and transform history"]
fn inspector_drag_moves_and_rotates_parented_objects_with_one_undo_per_gesture() {
    let work = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut scene = Scene::new();
    let parent = scene.spawn(
        Transform::default()
            .with_translation([0., 2., 0.])
            .with_rotation_y(0.4)
            .with_scale(1.25),
    );
    let original = Transform::default().with_scale_xyz([1.15, 0.7, 0.8]);
    let object = scene.spawn(original);
    scene.set_parent(object, Some(parent)).unwrap();
    let child = scene.spawn(
        Transform::default()
            .with_translation([0., 1., 0.])
            .with_scale(0.35),
    );
    scene.set_parent(child, Some(object)).unwrap();
    for e in [object, child] {
        scene.set_model(
            e,
            Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
        );
    }
    scene.set_collider(object, Some(BoxCollider::new([0.5; 3]).unwrap()));
    let config = AppConfig::new("Inspector drag")
        .with_scene(scene)
        .with_asset_root(work.join("assets"))
        .with_development_watch(None)
        .with_development_cook_cache(None)
        .without_audio();
    let mut host = GameHost::new(config, [10., 2., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.app.focused = true;
    press(&mut host, &[Key::F3]);
    let size = [1280, 720];
    let camera = engine_render::Camera::new([0., 2., 5.], [0., 2., 0.]);
    let handles = |host: &mut GameHost| {
        let app = &mut host.app;
        let scene = app.simulation.as_ref().unwrap().scene();
        app.debug.apply_pick(scene, Some(object), false);
        let (_, mut output) = app.ui.frame(size[0], size[1], 1., |ctx| {
            app.debug.show_handles(ctx, scene, &camera, size);
            app.debug.draw(ctx, scene, app.assets.registry());
        });
        assert!(output.shapes.iter().any(|clipped| {
            matches!(&clipped.shape, egui::Shape::LineSegment {points,stroke} if
                [egui::Color32::LIGHT_RED,egui::Color32::LIGHT_GREEN,egui::Color32::LIGHT_BLUE].contains(&stroke.color)
                && points.iter().all(|p|p.x>500. && p.x<750. && p.y>235. && p.y<485.))
        }),"no visible handle strokes around the expected world pivot");
        output.textures_delta.clear();
        app.debug.viewport = Some(size);
    };
    let button = |host: &mut GameHost, down, p| {
        host.app
            .on_mouse_button_at(InputMouseButton::Left, down, Some(p));
    };
    let local = |h: &GameHost| h.scene().local_transform(object).unwrap();
    let initial = image(&mut host);
    let ray = distance(&host);
    handles(&mut host);
    button(&mut host, true, [695., 360.]);
    assert!(host.app.debug.dragging());
    for x in [710., 720., 735., 750.] {
        host.app.on_cursor_position(Some([x, 360.]));
    }
    let preview = image(&mut host);
    assert!(preview != initial);
    assert_eq!(local(&host), original);
    assert_eq!(distance(&host), ray);
    button(&mut host, false, [750., 360.]);
    let moved = local(&host);
    assert_ne!(moved, original);
    assert_eq!(moved.rotation, original.rotation);
    assert_eq!(moved.scale, original.scale);
    assert!(image(&mut host) == preview);
    assert!(distance(&host) < ray);
    let world = glam::Mat4::from_cols_array_2d(&host.scene().world_matrix(object).unwrap());
    assert!(
        world.w_axis.x > 0.2 && (world.w_axis.y - 2.).abs() < 1e-5 && world.w_axis.z.abs() < 1e-5
    );
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    assert_eq!(local(&host), original);
    assert!(image(&mut host) == initial);
    assert_eq!(distance(&host), ray);
    press(&mut host, &[Key::ControlLeft, Key::Y]);
    assert_eq!(local(&host), moved);
    press(&mut host, &[Key::ControlLeft, Key::Z]);

    press(&mut host, &[Key::R]);
    handles(&mut host);
    button(&mut host, true, [700., 360.]);
    assert!(host.app.debug.dragging());
    host.app.on_cursor_position(Some([640., 300.]));
    let rotation_preview = image(&mut host);
    assert!(rotation_preview != initial);
    button(&mut host, false, [640., 300.]);
    let rotated = local(&host);
    assert_ne!(rotated.rotation, original.rotation);
    let rotation_result = image(&mut host);
    let pixel_changes = rotation_result
        .as_chunks::<4>()
        .0
        .iter()
        .zip(rotation_preview.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(pixel_changes, 0, "rotation preview changed on release");
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    assert_eq!(local(&host), original);

    press(&mut host, &[Key::G]);
    for cancel in 0..5 {
        handles(&mut host);
        button(&mut host, true, [695., 360.]);
        host.app.on_cursor_position(Some([748., 360.]));
        assert!(host.app.debug.dragging());
        match cancel {
            0 => press(&mut host, &[Key::Escape]),
            1 => host.app.on_cursor_position(None),
            2 => {
                host.app
                    .on_event(PlatformEvent::Resized(engine_platform::WindowSize {
                        width: 1280,
                        height: 720,
                    }));
            }
            3 => {
                button(&mut host, false, [50., 50.]);
            }
            _ => {
                host.app.on_event(PlatformEvent::Focused(false));
                host.app.on_event(PlatformEvent::Focused(true));
            }
        }
        assert!(!host.app.debug.dragging());
        assert!(image(&mut host) == initial);
        assert_eq!(local(&host), original);
    }
    press(&mut host, &[Key::ControlLeft, Key::Y]);
    assert_eq!(local(&host), rotated);
    println!(
        "Inspector drag: committed translation {} m; rotation preview differed in {} pixels after publication",
        world.w_axis.x, pixel_changes
    );
    host.shutdown().unwrap();
}

#[test]
#[ignore = "GPU selection, grouped drag, collision, render preview and grouped undo"]
fn inspector_group_drag_moves_two_roots_and_the_selected_child_exactly_once() {
    let work = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut scene = Scene::new();
    let root = scene.spawn(
        Transform::default()
            .with_translation([-1.65, 2., 0.])
            .with_rotation_y(0.2),
    );
    let child = scene.spawn(
        Transform::default()
            .with_translation([0., 1.2, 0.])
            .with_scale(0.55),
    );
    scene.set_parent(child, Some(root)).unwrap();
    let active = scene.spawn(Transform::default().with_translation([0., 2., 0.]));
    for e in [root, child, active] {
        scene.set_model(
            e,
            Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
        );
        scene.set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()));
    }
    let config = AppConfig::new("Group drag")
        .with_scene(scene)
        .with_asset_root(work.join("assets"))
        .with_development_watch(None)
        .with_development_cook_cache(None)
        .without_audio();
    let mut host = GameHost::new(config, [10., 2., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.app.focused = true;
    press(&mut host, &[Key::F3]);
    let eye = [0., 2., 8.];
    let target = [0., 2., 0.];
    let size = [1280, 720];
    let camera = host.inspection_camera(eye, target).unwrap();
    let clip = glam::Mat4::from_cols_array_2d(&camera.view_projection(1280. / 720.));
    let pixel = |h: &GameHost, e| {
        let w = h.scene().world_matrix(e).unwrap()[3];
        let p = clip.project_point3(glam::Vec3::new(w[0], w[1], w[2]));
        [f64::from((1. + p.x) * 640.), f64::from((1. - p.y) * 360.)]
    };
    let click = |h: &mut GameHost, e, shift| {
        let pos = pixel(h, e);
        h.app.debug.viewport = Some(size);
        if shift {
            key(h, Key::ShiftLeft, true);
        }
        h.app
            .on_mouse_button_at(InputMouseButton::Left, true, Some(pos));
        if shift {
            key(h, Key::ShiftLeft, false);
        }
        let (pix, toggle) = h.app.debug.pending_pick.take().unwrap();
        assert_eq!(toggle, shift);
        let picked = h.pick_view(eye, target, size, pix).unwrap();
        assert_eq!(picked, Some(e));
        let app = &mut h.app;
        app.debug
            .apply_pick(app.simulation.as_ref().unwrap().scene(), picked, toggle);
    };
    click(&mut host, root, false);
    click(&mut host, child, true);
    click(&mut host, active, true);
    let world = |h: &GameHost, e| {
        glam::Mat4::from_cols_array_2d(&h.scene().world_matrix(e).unwrap())
            .w_axis
            .truncate()
    };
    let capture = |h: &mut GameHost| h.capture_view(eye, target, 480, 270).unwrap().rgba8;
    let before = [root, child, active].map(|e| world(&host, e));
    let original = capture(&mut host);
    let ray = distance(&host);
    let child_local = host.scene().local_transform(child).unwrap();
    let app = &mut host.app;
    let scene = app.simulation.as_ref().unwrap().scene();
    let (_, mut overlay) = app.ui.frame(size[0], size[1], 1., |ctx| {
        app.debug.show_handles(ctx, scene, &camera, size);
        app.debug.draw(ctx, scene, app.assets.registry());
    });
    overlay.textures_delta.clear();
    for entity in [root, child, active] {
        let [x, y] = pixel(&host, entity);
        let expected = egui::pos2(x as f32, y as f32);
        assert!(
            overlay
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape,egui::Shape::Circle(c)
            if c.stroke.color==egui::Color32::WHITE && c.center.distance(expected)<0.5)),
            "missing selection marker at {expected:?}"
        );
    }
    host.app
        .on_mouse_button_at(InputMouseButton::Left, true, Some([695., 360.]));
    assert!(host.app.debug.dragging());
    host.app.on_cursor_position(Some([750., 360.]));
    let preview = capture(&mut host);
    assert!(preview != original);
    assert_eq!(distance(&host), ray);
    host.app
        .on_mouse_button_at(InputMouseButton::Left, false, Some([750., 360.]));
    let after = [root, child, active].map(|e| world(&host, e));
    let delta = after[2] - before[2];
    assert!(delta.x > 0.2 && delta.y.abs() < 1e-5 && delta.z.abs() < 1e-5);
    for (a, b) in after.into_iter().zip(before) {
        assert!((a - b - delta).length() < 1e-5);
    }
    assert_eq!(host.scene().local_transform(child), Some(child_local));
    let committed = capture(&mut host);
    assert!(preview == committed);
    assert!((ray - distance(&host) - delta.x).abs() < 1e-4);
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    assert!(capture(&mut host) == original);
    assert_eq!(ray, distance(&host));
    press(&mut host, &[Key::ControlLeft, Key::Y]);
    assert!(capture(&mut host) == committed);
    press(&mut host, &[Key::BracketRight]);
    let spun = world(&host, root);
    let expected =
        after[2] + glam::Quat::from_rotation_y(15f32.to_radians()) * (after[0] - after[2]);
    assert!((spun - expected).length() < 1e-5);
    assert!((world(&host, active) - after[2]).length() < 1e-5);
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    assert!(capture(&mut host) == committed);
    println!(
        "Group drag: three selected, two roots, displacement {:.6} m, exact preview and undo images",
        delta.x
    );
    host.shutdown().unwrap();
}

#[test]
#[ignore = "offscreen game host, inspector keyboard and Unicode input, workspace save/reload"]
fn inspector_field_editor_rejects_invalid_values_and_reloads_game_data() {
    use engine_scene::{
        Component, ComponentField, ComponentFieldKind, ComponentInspection, ComponentRegistry,
    };
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct CrateContents {
        supplies: u32,
        label: String,
        destination: Option<engine_scene::EntityRef>,
    }
    impl Component for CrateContents {
        const TYPE_NAME: &'static str = "game.crate.v1";
    }
    let mut schema = ComponentRegistry::new();
    schema
        .register_serde::<CrateContents>(
            ComponentInspection {
                label: "Supply crate".into(),
                fields: [
                    ("supplies", ComponentFieldKind::Integer),
                    ("label", ComponentFieldKind::Text),
                    ("destination", ComponentFieldKind::EntityReference),
                ]
                .into_iter()
                .map(|(name, kind)| ComponentField {
                    name: name.into(),
                    label: name.into(),
                    kind,
                })
                .collect(),
            },
            |v| {
                if v.supplies <= 100 {
                    Ok(())
                } else {
                    Err("Crate holds at most 100".into())
                }
            },
        )
        .unwrap();
    let mut scene = Scene::with_component_registry(std::sync::Arc::new(schema));
    let entity = scene.spawn(Transform::default());
    scene.set_model(
        entity,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    let door = scene.spawn(Transform::default().with_translation([0., 0., 2.]));
    scene.set_model(
        door,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    let door_ref = scene.entity_ref(door).unwrap();
    let initial = CrateContents {
        supplies: 8,
        label: "Depot".into(),
        destination: None,
    };
    scene.insert_component(entity, initial.clone()).unwrap();
    let target = scene.entity_ref(entity).unwrap();
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let path = workspace.join("artifacts/phase-8").join(format!(
        "crate-{}/work.scene.json",
        engine_core::AssetId::random().unwrap()
    ));
    let config = AppConfig::new("Inspector component check")
        .with_scene(scene)
        .with_asset_root(workspace.join("assets"))
        .with_workspace_scene_path(&path)
        .with_development_watch(None)
        .with_development_cook_cache(None)
        .without_audio();
    let mut host = GameHost::new(config, [10., 2., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.app.focused = true;
    let read = |host: &GameHost| {
        host.scene()
            .runtime_component::<CrateContents>(target.resolved(host.scene()).unwrap())
            .unwrap()
            .clone()
    };
    press(&mut host, &[Key::F3]);
    press(&mut host, &[Key::ArrowRight]);
    press(&mut host, &[Key::K]);
    assert!(host.app.debug.fields_open());
    press(&mut host, &[Key::Enter]);
    host.app.on_text_input("101");
    press(&mut host, &[Key::Enter]);
    assert_eq!(read(&host), initial);
    press(&mut host, &[Key::ControlLeft, Key::A]);
    host.app.on_text_input("18");
    press(&mut host, &[Key::Enter]);
    assert_eq!(read(&host).supplies, 18);
    press(&mut host, &[Key::Tab]);
    press(&mut host, &[Key::Enter]);
    host.app.on_text_input("Dépôt 北");
    press(&mut host, &[Key::Enter]);
    press(&mut host, &[Key::Tab]);
    press(&mut host, &[Key::Enter]);
    host.app.on_text_input("987654");
    press(&mut host, &[Key::Enter]);
    assert!(read(&host).destination.is_none());
    let hit = click_view(&mut host, [0., 0., 5.], [0.; 3], [320, 240], [160., 120.]);
    assert_eq!(hit, Some(door));
    assert!(read(&host).destination.is_none(), "picking stages the edit");
    press(&mut host, &[Key::Enter]);
    assert_eq!(read(&host).destination.as_ref(), Some(&door_ref));
    press(&mut host, &[Key::Escape]);
    let saved = read(&host);
    assert_eq!(saved.destination.as_ref(), Some(&door_ref));
    assert_eq!(saved.label, "Dépôt 北");
    assert_eq!(saved.supplies, 18);
    press(&mut host, &[Key::F5]);
    assert!(path.is_file());
    for _ in 0..4 {
        press(&mut host, &[Key::ControlLeft, Key::Z]);
    }
    assert_eq!(read(&host), initial);
    assert_eq!(
        host.scene().local_transform(entity).unwrap(),
        Transform::default()
    );
    for _ in 0..4 {
        press(&mut host, &[Key::ControlLeft, Key::Y]);
    }
    assert_eq!(read(&host), saved);
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    press(&mut host, &[Key::F9]);
    let deadline = Instant::now() + Duration::from_secs(30);
    while read(&host) != saved {
        assert!(
            Instant::now() < deadline,
            "F9 did not restore game-authored fields"
        );
        host.poll().unwrap();
        host.app.poll_scene_reload();
        std::thread::sleep(Duration::from_millis(5));
    }
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    assert_eq!(read(&host), saved);
    assert_eq!(
        read(&host)
            .destination
            .unwrap()
            .resolved(host.scene())
            .unwrap(),
        door_ref.resolved(host.scene()).unwrap()
    );
    host.shutdown().unwrap();
}

#[test]
#[ignore = "offscreen inspector prefab palette, GPU publication, collision, undo and workspace reload"]
fn inspector_prefab_palette_places_removes_and_restores_resource_ready_instances() {
    use engine_scene::{PREFAB_FORMAT_VERSION, PrefabDocument, PrefabNode, PrefabNodeData};
    fn finish(host: &mut GameHost) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while host.app.debug.prefabs_active() {
            host.poll().unwrap();
            assert!(Instant::now() < deadline, "pending editor prefab");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = workspace.join("artifacts/phase-8").join(format!(
        "placed-{}",
        engine_core::AssetId::random().unwrap()
    ));
    let assets = out.join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::copy(
        workspace.join("assets/models/BoxTextured.glb"),
        assets.join("crate.glb"),
    )
    .unwrap();
    let source = PrefabDocument {
        version: PREFAB_FORMAT_VERSION,
        id: engine_core::AssetId::random().unwrap(),
        mounts: vec![],
        nodes: vec![
            PrefabNode {
                key: "frame".into(),
                name: "Frame".into(),
                parent: None,
                data: Default::default(),
            },
            PrefabNode {
                key: "crate".into(),
                name: "Crate".into(),
                parent: Some("frame".into()),
                data: PrefabNodeData {
                    model: Some("crate.glb".into()),
                    collider: Some(BoxCollider::new([0.5; 3]).unwrap()),
                    ..Default::default()
                },
            },
        ],
    };
    let mut broken = source.clone();
    broken.id = engine_core::AssetId::random().unwrap();
    broken.nodes[1].data.model = Some("broken.glb".into());
    std::fs::write(assets.join("broken.glb"), b"not a glTF file").unwrap();
    for (name, doc) in [
        ("good", Some(&source)),
        ("bad", None),
        ("broken", Some(&broken)),
    ] {
        let path = assets.join(format!("{name}.prefab.json"));
        let bytes = doc
            .map(|d| serde_json::to_vec(d).unwrap())
            .unwrap_or_else(|| b"invalid".to_vec());
        let id = doc
            .map(|d| d.id)
            .unwrap_or_else(|| engine_core::AssetId::random().unwrap());
        std::fs::write(path, bytes).unwrap();
        std::fs::write(
            assets.join(format!("{name}.prefab.json.meta")),
            format!(r#"{{"id":"{id}","importer":"prefab","settings":{{}}}}"#),
        )
        .unwrap();
    }
    engine_assets::create_metadata(
        &engine_assets::AssetRoot::discover(Some(&assets)).unwrap(),
        &[],
    )
    .unwrap();
    let path = out.join("workspace.scene.json");
    let mut scene = Scene::new();
    let marker = scene.spawn(Transform::default().with_translation([0., 2., 0.]));
    let district_id = scene.persistent_id(marker).unwrap();
    let cell = engine_scene::WorldCell {
        grid: [0, 0],
        root: district_id,
        scene: scene.unload_cell(district_id).unwrap(),
    };
    scene.configure_world_cells(vec![cell], 32., 0, 1).unwrap();
    scene
        .advance_world_cells([0., 0.], &Default::default())
        .unwrap();
    let marker = scene.find_persistent(district_id).unwrap();
    let config = AppConfig::new("Prefab palette check")
        .with_scene(scene)
        .with_asset_root(&assets)
        .with_workspace_scene_path(&path)
        .with_development_watch(None)
        .with_development_cook_cache(None)
        .without_audio();
    let mut host = GameHost::new(config, [10., 2., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.app.focused = true;
    let initial = image(&mut host);
    press(&mut host, &[Key::F3]);
    press(&mut host, &[Key::Tab]);
    // The registered, malformed first source must leave the existing world untouched.
    press(&mut host, &[Key::P]);
    press(&mut host, &[Key::Enter]);
    finish(&mut host);
    assert_eq!(host.scene().entities(), vec![marker]);
    // A valid definition with an unreadable model must also fail before publication.
    press(&mut host, &[Key::P]);
    press(&mut host, &[Key::Tab]);
    press(&mut host, &[Key::Enter]);
    finish(&mut host);
    assert_eq!(host.scene().entities(), vec![marker]);
    // Cancel a valid request before its first upload and retry it.
    press(&mut host, &[Key::P]);
    press(&mut host, &[Key::ArrowUp]);
    press(&mut host, &[Key::Enter]);
    press(&mut host, &[Key::Escape]);
    assert!(!host.app.debug.prefabs_active());
    assert_eq!(host.scene().entities(), vec![marker]);
    press(&mut host, &[Key::P]);
    host.app.on_text_input("GOOdX");
    press(&mut host, &[Key::Enter]);
    assert!(host.app.debug.prefabs_active());
    press(&mut host, &[Key::Backspace]);
    press(&mut host, &[Key::Enter]);
    assert_eq!(host.scene().prefab_assets().count(), 0);
    finish(&mut host);
    let document = host.scene().to_document().unwrap();
    assert_eq!(document.prefabs.len(), 1);
    let anchor = document.prefabs[0].root;
    let root = host.scene().find_persistent(anchor).unwrap();
    assert_eq!(host.scene().parent(root), Some(marker));
    let child = host.scene().prefab_member(root, "nodes/crate").unwrap();
    let before = image(&mut host);
    assert!(initial != before);
    let dist = distance(&host);
    press(&mut host, &[Key::F5]);
    let disk: engine_scene::SceneDocument =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(disk.prefabs[0].root, anchor);
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    finish(&mut host);
    assert!(child.resolved(host.scene()).is_none());
    assert!(image(&mut host) == initial);
    press(&mut host, &[Key::ControlLeft, Key::Y]);
    finish(&mut host);
    assert!(child.resolved(host.scene()).is_some());
    assert!(image(&mut host) == before);
    assert_eq!(distance(&host), dist);
    press(&mut host, &[Key::ArrowRight]);
    let moved = image(&mut host);
    assert!(moved != before);
    press(&mut host, &[Key::Delete]);
    finish(&mut host);
    assert_eq!(host.scene().entities(), vec![marker]);
    press(&mut host, &[Key::ControlLeft, Key::Z]);
    finish(&mut host);
    assert!(image(&mut host) == moved);
    press(&mut host, &[Key::F9]);
    let deadline = Instant::now() + Duration::from_secs(30);
    while host
        .scene()
        .local_transform(host.scene().find_persistent(anchor).unwrap())
        .unwrap()
        .translation[0]
        != 0.
    {
        assert!(Instant::now() < deadline, "F9 did not reload placed prefab");
        host.poll().unwrap();
        host.app.poll_scene_reload();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(child.resolved(host.scene()).is_some());
    assert!(image(&mut host) == before);
    host.shutdown().unwrap();
}
