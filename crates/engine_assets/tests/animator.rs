use engine_assets::{
    AssetRoot,
    rig::{AnimatedModel, load_animated_gltf, playback::*},
};
use engine_scene::{Scene, Transform};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn model() -> AnimatedModel {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    load_animated_gltf(
        &AssetRoot::discover(Some(&folder)).unwrap(),
        "two-skins.gltf",
    )
    .unwrap()
}
fn track(phase: f64, rate: f32, mode: PlaybackMode) -> Playback {
    Playback {
        phase,
        rate,
        ..Playback::clip("Reach", mode)
    }
}
fn height(model: &AnimatedModel, pose: &engine_assets::rig::RigPose) -> f32 {
    pose.node_world(model.geometry().graph.node_named("Hand").unwrap())
        .unwrap()
        .w_axis
        .y
}

fn marked(name: &str, mode: PlaybackMode) -> Playback {
    let mut playback = track(0., 1., mode);
    playback.markers = [(0.5, format!("{name}.half")), (1., format!("{name}.end"))]
        .map(|(phase, name)| AnimationMarker { phase, name })
        .into();
    playback
}

#[test]
fn root_motion_unwraps_cycles_blends_travel_and_retains_vertical_pose() {
    // Rotate the source rig so its animated local Y translation also moves horizontally.
    let folder = std::env::temp_dir().join(format!(
        "ube-root-curves-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    fs::create_dir(&folder).unwrap();
    let mut doc: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/two-skins.gltf")).unwrap();
    let angle = -std::f32::consts::FRAC_PI_8;
    doc["nodes"][0]["rotation"] = serde_json::json!([0., 0., angle.sin(), angle.cos()]);
    fs::write(
        folder.join("travel.gltf"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    let rig =
        load_animated_gltf(&AssetRoot::discover(Some(&folder)).unwrap(), "travel.gltf").unwrap();
    let joint = rig.geometry().graph.node_named("Spacer").unwrap();
    let rest = rig.geometry().graph.node_world(joint).unwrap()[3];
    let rate = std::f32::consts::FRAC_1_SQRT_2;
    let near = |actual: f32, expected: f32| {
        assert!(
            (actual - expected).abs() < 0.00002,
            "{actual} vs {expected}"
        )
    };
    let mut state = Animator::new(track(0.75, 1., PlaybackMode::Loop));
    let authored = rig.step_animator(&mut state.clone(), 0.5).unwrap();
    assert_eq!(authored.root_displacement, None);
    state.root_motion = Some("Spacer".into());
    let frame = rig.step_animator(&mut state, 5.).unwrap();
    let delta = frame.root_displacement.unwrap();
    near(delta[0], 5. * rate);
    assert_eq!([delta[1], delta[2]], [0., 0.]);
    assert_eq!(state.current.phase, 0.25);
    for (alpha, phase) in [(0., 0.75), (0.5, 0.5), (1., 0.25)] {
        let pos = frame
            .pose(&rig, alpha)
            .unwrap()
            .node_world(joint)
            .unwrap()
            .w_axis;
        near(pos.x, rest[0]);
        near(pos.y, rest[1] + 2. * phase * rate);
    }
    let saved: Animator = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert_eq!(
        rig.animator_pose(&saved).unwrap().node_world(joint),
        frame.pose(&rig, 1.).unwrap().node_world(joint)
    );
    state.current.rate = 0.;
    assert_eq!(
        rig.step_animator(&mut state, 1.).unwrap().root_displacement,
        Some([0.; 3])
    );
    state
        .crossfade(track(0.2, 1., PlaybackMode::Once), 0.5)
        .unwrap();
    state
        .crossfade(track(0.9, 2., PlaybackMode::Once), 0.5)
        .unwrap();
    // The first fade contributes 0.25 m. The second contributes 0.25 m from
    // the source plus 0.02 m before the destination one-shot finishes.
    let mut split = state.clone();
    let small_steps = (0..10)
        .map(|_| {
            rig.step_animator(&mut split, 0.1)
                .unwrap()
                .root_displacement
                .unwrap()[0]
        })
        .sum::<f32>();
    let whole = rig
        .step_animator(&mut state, 1.)
        .unwrap()
        .root_displacement
        .unwrap()[0];
    near(whole, 0.52 * rate);
    near(whole, small_steps);
    assert_eq!(
        rig.step_animator(&mut state, 1.).unwrap().root_displacement,
        Some([0.; 3])
    );
    state.root_motion = Some("not present".into());
    let before = state.clone();
    assert!(rig.step_animator(&mut state, 0.1).is_err());
    assert_eq!(state, before);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn markers_cross_loops_and_saved_boundaries_exactly_once() {
    let model = model();
    let mut state = Animator::new(marked("step", PlaybackMode::Loop));
    let hits = model.step_animator(&mut state, 4.).unwrap().markers;
    assert_eq!(
        hits.iter()
            .map(|h| (&*h.name, h.offset_seconds))
            .collect::<Vec<_>>(),
        [
            ("step.half", 1.),
            ("step.end", 2.),
            ("step.half", 3.),
            ("step.end", 4.)
        ]
    );
    assert_eq!(state.current.phase, 0.);
    let mut restored: Animator =
        serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(
        model
            .step_animator(&mut restored, 0.)
            .unwrap()
            .markers
            .is_empty()
    );
    assert_eq!(
        model.step_animator(&mut restored, 1.).unwrap().markers,
        hits[..1]
    );
    restored.current.rate = 0.;
    assert!(
        model
            .step_animator(&mut restored, 20.)
            .unwrap()
            .markers
            .is_empty()
    );
    let mut once = Animator::new(marked("step", PlaybackMode::Once));
    assert_eq!(
        model.step_animator(&mut once, 10.).unwrap().markers,
        hits[..2]
    );
    assert!(
        model
            .step_animator(&mut once, 1.)
            .unwrap()
            .markers
            .is_empty()
    );
}

#[test]
fn queued_fades_and_joint_layers_deliver_only_active_markers_in_time_order() {
    let model = model();
    let mut state = Animator::new(marked("source", PlaybackMode::Loop));
    let mut base = marked("base", PlaybackMode::Loop);
    base.phase = 0.25;
    state.crossfade(base, 0.5).unwrap();
    state
        .crossfade(marked("queued", PlaybackMode::Loop), 0.75)
        .unwrap();
    let mut layer = marked("layer", PlaybackMode::Loop);
    layer.rate = 2.;
    state.layer = Some(AnimationLayer {
        root: engine_scene::ModelNodeSelector::Name("Hand".into()),
        track: layer,
        weight: 1.,
    });
    let hits = model.step_animator(&mut state, 1.5).unwrap().markers;
    assert_eq!(
        hits.iter()
            .map(|h| (&*h.name, h.offset_seconds, h.slot))
            .collect::<Vec<_>>(),
        [
            ("base.half", 0.5, AnimationSlot::Base),
            ("layer.half", 0.5, AnimationSlot::Layer),
            ("layer.end", 1., AnimationSlot::Layer),
            ("queued.half", 1.5, AnimationSlot::Base),
            ("layer.half", 1.5, AnimationSlot::Layer)
        ]
    );
}

#[test]
fn invalid_markers_and_excessive_crossings_leave_the_original_clock_untouched() {
    let model = model();
    let mut state = Animator::new(marked("loop", PlaybackMode::Loop));
    let old = state.clone();
    assert!(model.step_animator(&mut state, 1e20).is_err());
    assert_eq!(state, old);
    for invalid in [0., f64::NAN, 1.1] {
        state.current.markers[0].phase = invalid;
        assert!(state.validate().is_err());
    }
    state = old;
    state.current.markers.reverse();
    assert!(state.validate().is_err());
}

#[test]
fn speed_blends_synchronize_clips_of_different_lengths_and_clamp_at_endpoints() {
    use serde_json::{Value, json};
    let mut fixture: Value = serde_json::from_str(include_str!("fixtures/two-skins.gltf")).unwrap();
    let directory = std::env::temp_dir().join(format!("ube-speed-blend-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let samples = [0_f32, 1., 0., 1., 0., 4., 5., 0.];
    let bytes: Vec<_> = samples.into_iter().flat_map(f32::to_le_bytes).collect();
    fs::write(directory.join("stride.bin"), bytes).unwrap();
    fixture["buffers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"byteLength": 32, "uri": "stride.bin"}));
    fixture["bufferViews"].as_array_mut().unwrap().extend([
        json!({"buffer":1, "byteOffset":0, "byteLength":8}),
        json!({"buffer":1, "byteOffset":8, "byteLength":24}),
    ]);
    fixture["accessors"].as_array_mut().unwrap().extend([
        json!({"bufferView":8,"type":"SCALAR","componentType":5126,"count":2,"min":[0],"max":[1]}),
        json!({"bufferView":9,"type":"VEC3","componentType":5126,"count":2}),
    ]);
    fixture["animations"][0]["extras"] = json!({"ube_markers":[{"phase":0.5,"name":"reach"}]});
    let mut stride = fixture["animations"][0].clone();
    stride["extras"] = json!({"ube_markers":[{"phase":0.5,"name":"stride"}]});
    stride["name"] = json!("Stride");
    stride["samplers"][0] = json!({"input":8,"output":9});
    fixture["animations"].as_array_mut().unwrap().push(stride);
    let path = directory.join("gait.gltf");
    fs::write(&path, serde_json::to_vec(&fixture).unwrap()).unwrap();
    let root = AssetRoot::discover(Some(&directory)).unwrap();
    let model = load_animated_gltf(&root, "gait.gltf").unwrap();
    for (speed, half_cycle, expected_y) in [
        (-1., 1., 5.),
        (0., 1., 5.),
        (2., 0.75, 5.5),
        (4., 0.5, 6.),
        (7., 0.5, 6.),
    ] {
        let mut playback = track(0., 1., PlaybackMode::Loop);
        playback.motion = Motion::SpeedBlend {
            speed,
            points: vec![
                BlendPoint {
                    speed: 0.,
                    clip: "Reach".into(),
                },
                BlendPoint {
                    speed: 4.,
                    clip: "Stride".into(),
                },
            ],
        };
        let mut inherited = Animator::new(playback.clone());
        let hits = model
            .step_animator(&mut inherited, half_cycle)
            .unwrap()
            .markers;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, if speed < 2. { "reach" } else { "stride" });
        playback.markers.push(AnimationMarker {
            name: "contact".into(),
            phase: 0.5,
        });
        let mut state = Animator::new(playback);
        let mut driven = state.clone();
        driven.root_motion = Some("Spacer".into());
        driven.layer = Some(AnimationLayer {
            root: "Spacer".into(),
            track: track(0., 0., PlaybackMode::Once),
            weight: 1.,
        });
        let travel = model
            .step_animator(&mut driven, half_cycle)
            .unwrap()
            .root_displacement;
        assert_eq!(travel, Some([speed.clamp(0., 4.) * 0.5, 0., 0.]));
        let frame = model.step_animator(&mut state, half_cycle).unwrap();
        assert_eq!(frame.markers.len(), 1);
        assert_eq!(frame.markers[0].offset_seconds, half_cycle);
        assert_eq!(frame.markers[0].name, "contact");
        assert_eq!(state.current.phase, 0.5);
        assert_eq!(height(&model, &frame.pose(&model, 1.).unwrap()), expected_y);
    }
    fixture["animations"][1]["name"] = json!("Reach");
    fs::write(&path, serde_json::to_vec(&fixture).unwrap()).unwrap();
    let ambiguous = load_animated_gltf(&root, "gait.gltf").unwrap();
    assert!(
        ambiguous
            .resolve_clip(&ClipRef::Name("Reach".into()))
            .is_err()
    );
    assert_eq!(ambiguous.resolve_clip(&ClipRef::Index(1)).unwrap(), 1);
    fs::remove_file(path).unwrap();
    fs::remove_file(directory.join("stride.bin")).unwrap();
    fs::remove_dir(directory).unwrap();
}
#[test]
fn sample_worker_has_looping_gaits_and_a_grounded_terminal_fall() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let model = load_animated_gltf(
        &AssetRoot::discover(Some(&folder)).unwrap(),
        "models/StreetWorker.glb",
    )
    .unwrap();
    let graph = &model.geometry().graph;
    let head = graph.node_named("Head").unwrap();
    for (clip, mode) in [
        ("Idle", PlaybackMode::Loop),
        ("Walk", PlaybackMode::Loop),
        ("Run", PlaybackMode::Loop),
        ("Attack", PlaybackMode::Once),
        ("Death", PlaybackMode::Once),
    ] {
        let state = Animator::new(Playback::clip(clip, mode));
        let id = model.resolve_clip(&clip.into()).unwrap();
        let duration = f64::from(model.clips()[id].duration_seconds);
        for sample in 0..=16 {
            let mut playing = state.clone();
            let frame = model
                .step_animator(&mut playing, duration * f64::from(sample) / 16.)
                .unwrap();
            let pose = frame.pose(&model, 1.).unwrap();
            let mut floor = f32::INFINITY;
            for instance in graph.instances() {
                let palette = model.joint_palette(&pose, instance.node).unwrap();
                let vertices = &model.geometry().meshes[instance.primitive].vertices;
                for (v, w) in vertices
                    .iter()
                    .zip(model.influences(instance.primitive).unwrap())
                {
                    let y = (0..4)
                        .map(|k| {
                            w.weights[k]
                                * palette[w.joints[k] as usize]
                                    .transform_point3(v.position.into())
                                    .y
                        })
                        .sum::<f32>();
                    floor = floor.min(y);
                }
            }
            assert!(floor.abs() < 0.003, "{clip} at {sample}/16: floor {floor}");
            if sample == 16 {
                assert_eq!(
                    frame.completions.len(),
                    usize::from(mode == PlaybackMode::Once)
                );
                let head_height = pose.node_world(head).unwrap().w_axis.y;
                if clip == "Death" {
                    assert!(head_height < 0.45);
                } else {
                    assert!(head_height > 1.35);
                }
            }
        }
    }
}

#[test]
fn independent_clocks_loop_pause_complete_once_and_interpolate_locally() {
    let model = model();
    let mut a = Animator::new(track(0.75, 1., PlaybackMode::Loop));
    let mut b = Animator::new(track(0.75, 2., PlaybackMode::Once));
    let frame = model.step_animator(&mut a, 1.).unwrap();
    assert_eq!(a.current.phase, 0.25);
    assert_eq!(b.current.phase, 0.75);
    assert!(frame.completions.is_empty());
    assert_eq!(height(&model, &frame.pose(&model, 0.).unwrap()), 5.5);
    assert_eq!(height(&model, &frame.pose(&model, 0.5).unwrap()), 5.);
    assert_eq!(height(&model, &frame.pose(&model, 1.).unwrap()), 4.5);
    assert!(frame.pose(&model, f32::NAN).is_err());
    let frame = model.step_animator(&mut b, 0.5).unwrap();
    assert_eq!(b.current.phase, 1.);
    assert_eq!(frame.completions.len(), 1);
    assert_eq!(frame.completions[0].slot, AnimationSlot::Base);
    assert!(
        model
            .step_animator(&mut b, 1.)
            .unwrap()
            .completions
            .is_empty()
    );
    a.current.rate = 0.;
    let before = a.clone();
    model.step_animator(&mut a, 100.).unwrap();
    assert_eq!(a, before);
}

#[test]
fn fade_queue_splits_a_tick_at_its_boundary_and_masks_only_the_selected_subtree() {
    let model = model();
    let mut state = Animator::new(track(0., 0., PlaybackMode::Loop));
    state
        .crossfade(track(1., 0., PlaybackMode::Once), 1.)
        .unwrap();
    state
        .crossfade(track(0.25, 0., PlaybackMode::Loop), 0.5)
        .unwrap();
    let mut split = state.clone();
    model.step_animator(&mut state, 1.25).unwrap();
    for dt in [0.25, 0.5, 0.25, 0.25] {
        model.step_animator(&mut split, dt).unwrap();
    }
    assert_eq!(state, split);
    assert_eq!(height(&model, &model.animator_pose(&state).unwrap()), 5.25);
    model.step_animator(&mut state, 0.25).unwrap();
    assert!(state.fade.is_none() && state.queued.is_none());
    assert_eq!(height(&model, &model.animator_pose(&state).unwrap()), 4.5);
    let base = state.clone();
    state.layer = Some(AnimationLayer {
        root: "Mesh A".into(),
        track: track(0.75, 1., PlaybackMode::Once),
        weight: 0.5,
    });
    assert_eq!(height(&model, &model.animator_pose(&state).unwrap()), 4.5);
    state.layer.as_mut().unwrap().root = "Spacer".into();
    assert_eq!(height(&model, &model.animator_pose(&state).unwrap()), 5.);
    let frame = model.step_animator(&mut state, 0.5).unwrap();
    assert_eq!(frame.completions[0].slot, AnimationSlot::Layer);
    assert_eq!(frame.completions.len(), 1);
    assert_eq!(state.current, base.current);
    assert_eq!(height(&model, &frame.pose(&model, 1.).unwrap()), 5.25);
}

#[test]
fn scene_file_restores_a_midfade_in_a_fresh_process() {
    const ENV: &str = "UBE_TEST_ANIMATOR_SCENE";
    let model = model();
    if let Some(path) = std::env::var_os(ENV) {
        let scene = engine_scene::load_scene(PathBuf::from(path)).unwrap();
        let (entity, state) = scene.animators().next().unwrap();
        assert_eq!(scene.model(entity).unwrap().as_str(), "two-skins.gltf");
        let mut restored = state.clone();
        assert_eq!(
            height(&model, &model.animator_pose(&restored).unwrap()),
            4.25
        );
        model.step_animator(&mut restored, 0.5).unwrap();
        assert_eq!(
            height(&model, &model.animator_pose(&restored).unwrap()),
            4.75
        );
        return;
    }
    let mut state = Animator::new(track(0., 0., PlaybackMode::Loop));
    state
        .crossfade(track(1., 0., PlaybackMode::Once), 2.)
        .unwrap();
    model.step_animator(&mut state, 0.25).unwrap();
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default());
    scene.set_model(
        e,
        Some(engine_scene::ModelReference::new("two-skins.gltf").unwrap()),
    );
    scene.try_set_animator(e, Some(state.clone())).unwrap();
    let path = std::env::temp_dir().join(format!("ube-midfade-{}.scene.json", std::process::id()));
    engine_scene::save_scene(&path, &scene).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "scene_file_restores_a_midfade_in_a_fresh_process",
            "--nocapture",
        ])
        .env(ENV, &path)
        .output()
        .unwrap();
    fs::remove_file(path).unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stdout)
    );
    let mut bad = state.clone();
    bad.fade.as_mut().unwrap().elapsed = 2.;
    assert!(scene.try_set_animator(e, Some(bad)).is_err());
    assert_eq!(scene.animator(e), Some(&state));
    scene.try_set_animator(e, None).unwrap();
    assert_eq!(scene.animators().count(), 0);
}

#[test]
fn invalid_motion_or_clock_does_not_advance_the_actor() {
    let model = model();
    let mut state = Animator::new(track(0.125, 1., PlaybackMode::Loop));
    for dt in [-1., f64::NAN, f64::INFINITY] {
        let before = state.clone();
        assert!(model.step_animator(&mut state, dt).is_err());
        assert_eq!(state, before);
    }
    state.current.motion = Motion::SpeedBlend {
        speed: 0.,
        points: vec![
            BlendPoint {
                speed: 0.,
                clip: "Reach".into(),
            },
            BlendPoint {
                speed: 3.,
                clip: "Absent".into(),
            },
        ],
    };
    let before = state.clone();
    assert!(model.step_animator(&mut state, 0.1).is_err());
    assert_eq!(state, before);
}
