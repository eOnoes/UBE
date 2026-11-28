use super::*;
use engine::{headless_game::GameHost, save_control::SaveOutcome};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

fn ticks(host: &mut GameHost, count: usize) {
    for _ in 0..count {
        host.tick().unwrap();
    }
}

fn animator<'a>(host: &'a GameHost, id: &EntityRef) -> &'a Animator {
    let scene = host.scene();
    let actor = id.resolved(scene).unwrap();
    scene
        .children(actor)
        .unwrap()
        .iter()
        .find_map(|e| scene.animator(*e))
        .unwrap()
}

fn position(host: &GameHost, id: &EntityRef) -> [f32; 4] {
    host.scene()
        .world_matrix(id.resolved(host.scene()).unwrap())
        .unwrap()[3]
}

fn capture(
    host: &mut GameHost,
    id: &EntityRef,
    offset: [f32; 3],
    aim_y: f32,
    name: &str,
) -> Vec<u8> {
    let [x, y, z, _] = position(host, id);
    let frame = host
        .capture_view(
            [x + offset[0], y + offset[1], z + offset[2]],
            [x, y + aim_y, z],
            480,
            320,
        )
        .unwrap();
    if let Some(dir) = std::env::var_os("UBE_STREET_ACTION_FRAMES") {
        let dir = PathBuf::from(dir);
        fs::create_dir_all(&dir).unwrap();
        let mut ppm = b"P6\n480 320\n255\n".to_vec();
        for px in frame.rgba8.as_chunks::<4>().0 {
            ppm.extend_from_slice(&px[..3]);
        }
        fs::write(dir.join(format!("{name}.ppm")), ppm).unwrap();
    }
    frame.rgba8
}

fn finish(host: &mut GameHost, handle: &SaveHandle, request: u64) -> SaveOutcome {
    let limit = Instant::now() + Duration::from_secs(45);
    loop {
        host.poll().unwrap();
        if let Some(event) = handle.poll().unwrap().pop() {
            assert_eq!(event.request_id, request);
            return event.result.unwrap();
        }
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn is_clip(a: &Animator, name: &str) -> bool {
    matches!(&a.current.motion,Motion::Clip{clip:ClipRef::Name(n)} if n==name)
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn street_actions_use_input_hold_death_and_restore_mid_clip() {
    let folder =
        std::env::temp_dir().join(format!("ube-street-actions-{}", AssetId::random().unwrap()));
    let assets = std::env::var_os("UBE_STREET_ACTION_PACK")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
            let root = folder.join("assets");
            fs::create_dir_all(root.join("models")).unwrap();
            for model in [MODEL, WORKER] {
                for name in [model.to_owned(), format!("{model}.meta")] {
                    fs::copy(original.join(&name), root.join(&name)).unwrap();
                }
            }
            root
        });
    let handle = SaveHandle::new();
    let (scene, game) = create(handle.clone()).unwrap();
    let player = game.state.player.clone();
    let npc = game.state.npc.clone();
    let player_frame =
        |host: &mut GameHost, name: &str| capture(host, &player, [1.8, 0.35, 2.], 0., name);
    // The NPC starts in a narrow passage beside the stairs. Look along it.
    let npc_frame =
        |host: &mut GameHost, name: &str| capture(host, &npc, [0., 2.5, 2.], -0.45, name);
    let cfg = config(scene, game, &assets, &folder, handle.clone()).unwrap();
    let mut host = GameHost::new(cfg, START).unwrap();
    host.wait_ready(Duration::from_secs(45)).unwrap();
    ticks(&mut host, 12);
    host.key(InputKey::S, true).unwrap();
    ticks(&mut host, 12);
    let gait = |host: &GameHost| match animator(host, &player).current.motion {
        Motion::SpeedBlend { speed, .. } => speed,
        _ => panic!("expected locomotion"),
    };
    assert!(gait(&host) > 2.5);
    player_frame(&mut host, "walk");
    host.key(InputKey::ShiftLeft, true).unwrap();
    ticks(&mut host, 12);
    assert!(gait(&host) > 4.5);
    player_frame(&mut host, "run");
    host.key(InputKey::ShiftLeft, false).unwrap();
    host.key(InputKey::S, false).unwrap();
    ticks(&mut host, 3);
    let idle = player_frame(&mut host, "idle");
    host.key(InputKey::F, true).unwrap();
    ticks(&mut host, 1);
    host.key(InputKey::F, false).unwrap();
    let intent = |h: &GameHost| {
        *h.scene()
            .nav_agent(npc.resolved(h.scene()).unwrap())
            .unwrap()
    };
    assert!(intent(&host).goal.is_some());
    host.key(InputKey::J, true).unwrap();
    host.key(InputKey::K, true).unwrap();
    ticks(&mut host, 1);
    host.key(InputKey::K, false).unwrap();
    host.key(InputKey::F, true).unwrap();
    host.key(InputKey::N, true).unwrap();
    ticks(&mut host, 1);
    host.key(InputKey::F, false).unwrap();
    host.key(InputKey::N, false).unwrap();
    ticks(&mut host, 21);
    let request = handle.save("street-actions").unwrap();
    ticks(&mut host, 1);
    assert!(matches!(
        finish(&mut host, &handle, request),
        SaveOutcome::Saved { generation: 1, .. }
    ));
    let saved = [
        animator(&host, &player).clone(),
        animator(&host, &npc).clone(),
    ];
    assert!(is_clip(&saved[0], "Attack") && is_clip(&saved[1], "Death"));
    assert!(
        saved
            .iter()
            .all(|a| a.current.phase > 0. && a.current.phase < 1.)
    );
    assert!(intent(&host).goal.is_none());
    let attack = player_frame(&mut host, "attack");
    let falling = npc_frame(&mut host, "falling");
    assert!(attack != idle);
    let center = position(&host, &npc);
    ticks(&mut host, 115);
    // Holding the attack key through completion must not restart it.
    assert!(gait(&host) < 0.05);
    let dead = animator(&host, &npc);
    assert!(is_clip(dead, "Death") && dead.current.phase == 1.);
    let on_ground = npc_frame(&mut host, "down");
    assert!(on_ground != falling);
    assert_eq!(position(&host, &npc)[0], center[0]);
    assert_eq!(position(&host, &npc)[2], center[2]);
    host.shutdown().unwrap();

    struct Bootstrap;
    impl GamePlugin for Bootstrap {}
    let handle = SaveHandle::new();
    let cfg = config(
        Scene::with_component_registry(registry().unwrap()),
        Bootstrap,
        &assets,
        &folder,
        handle.clone(),
    )
    .unwrap();
    let mut fresh = GameHost::new(cfg, START).unwrap();
    fresh.wait_ready(Duration::from_secs(45)).unwrap();
    let request = handle.load("street-actions").unwrap();
    ticks(&mut fresh, 1);
    assert!(matches!(
        finish(&mut fresh, &handle, request),
        SaveOutcome::Loaded { generation: 1, .. }
    ));
    assert_eq!(animator(&fresh, &player), &saved[0]);
    assert_eq!(animator(&fresh, &npc), &saved[1]);
    assert!(player_frame(&mut fresh, "attack-restored") == attack);
    assert!(npc_frame(&mut fresh, "falling-restored") == falling);
    ticks(&mut fresh, 115);
    assert!(gait(&fresh) < 0.05);
    assert!(npc_frame(&mut fresh, "down-restored") == on_ground);
    assert!(intent(&fresh).goal.is_none());
    fresh.key(InputKey::K, true).unwrap();
    ticks(&mut fresh, 1);
    fresh.key(InputKey::K, false).unwrap();
    ticks(&mut fresh, 12);
    assert!(matches!(
        animator(&fresh, &npc).current.motion,
        Motion::SpeedBlend { .. }
    ));
    fresh.key(InputKey::F, true).unwrap();
    ticks(&mut fresh, 1);
    assert!(intent(&fresh).goal.is_some());
    fresh.shutdown().unwrap();
    fs::remove_dir_all(folder).unwrap();
}
