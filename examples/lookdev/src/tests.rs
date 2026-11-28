mod shadow_walk;

use super::*;
use engine::{AssetRegistry, AssetServerConfig, ComponentRegistry, headless_game::GameHost};
use std::{fs, path::PathBuf, sync::Arc, time::Duration};

fn open(root: &Path, saved: Option<&Path>) -> GameHost {
    open_shadow(root, saved, true, true)
}
fn open_shadow(
    root: &Path,
    saved: Option<&Path>,
    sun_shadow: bool,
    flashlight_shadow: bool,
) -> GameHost {
    let mut cfg = config(root)
        .unwrap()
        .with_asset_server_config(AssetServerConfig {
            development_cook_cache: None,
            ..Default::default()
        });
    {
        let render = cfg.render_settings();
        cfg = cfg.with_render_settings(RenderSettings {
            sun_shadow: render.sun_shadow.filter(|_| sun_shadow),
            flashlight_shadow,
            ..render
        });
    }
    if let Some(scene) = saved {
        cfg = cfg.with_scene(engine::load_scene(scene).unwrap());
    }
    let mut host = GameHost::from_config(cfg).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.tick().unwrap();
    host
}
fn lights_on(host: &GameHost) -> bool {
    host.scene()
        .lights()
        .find_map(|(_, light)| match light {
            SceneLight::Spot {
                intensity,
                camera_relative: true,
                ..
            } => Some(*intensity > 0.),
            _ => None,
        })
        .unwrap()
}
const W: u32 = 640;
const H: u32 = 360;
fn room(host: &mut GameHost) -> Vec<u8> {
    host.capture_view([-4., 1.6, 1.8], [-4., 1.5, -2.5], W, H)
        .unwrap()
        .rgba8
}
fn fence_view(host: &mut GameHost) -> Vec<u8> {
    host.capture_view([0., 0.9, 6.9], [0., 0.9, 4.2], W, H)
        .unwrap()
        .rgba8
}
fn check_door_shadow(root: &Path, opened: &Path, folder: &Path) -> Vec<u8> {
    let mut scene = engine::load_scene(opened).unwrap();
    let mut doors = engine_modular_kit::KitDoors::bind(&scene).unwrap();
    doors.set_open(&mut scene, false).unwrap();
    let closed = folder.join("closed.scene.json");
    engine::save_scene(&closed, &scene).unwrap();
    let mut shots = Vec::new();
    for (saved, enabled) in [
        (opened, false),
        (&closed, false),
        (opened, true),
        (&closed, true),
    ] {
        let mut host = open_shadow(root, Some(saved), enabled, false);
        let frame = host
            .capture_view([-3.2, 2.0, 0.1], [-4.0, 0.15, 3.3], W, H)
            .unwrap();
        shots.push(frame.rgba8);
        host.shutdown().unwrap();
    }
    let receiver_pixels = (0..(W * H) as usize)
        .filter(|n| {
            let i = 4 * n;
            shots[0][i..i + 3] == shots[1][i..i + 3]
                && shots[2][i..i + 3]
                    .iter()
                    .zip(&shots[3][i..i + 3])
                    .any(|(a, b)| a.abs_diff(*b) > 5)
        })
        .count();
    for (name, img) in [
        "door-open-unshadowed",
        "door-closed-unshadowed",
        "door-open-shadowed",
        "door-closed-shadowed",
    ]
    .into_iter()
    .zip(&shots)
    {
        image::save_buffer(
            folder.join(format!("{name}.png")),
            img,
            W,
            H,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    println!("moving the authored door changed shadows on {receiver_pixels} receiver pixels");
    assert!(
        receiver_pixels > 150,
        "moving the door must change light on other surfaces"
    );
    shots.pop().unwrap()
}
fn check_flashlight_door(root: &Path, opened: &Path, folder: &Path) {
    let closed = folder.join("closed.scene.json");
    let mut frames = Vec::new();
    for (scene, shadows) in [
        (opened, false),
        (closed.as_path(), false),
        (opened, true),
        (closed.as_path(), true),
    ] {
        let mut host = open_shadow(root, Some(scene), false, shadows);
        assert!(!lights_on(&host));
        host.key(InputKey::E, true).unwrap();
        host.tick().unwrap();
        assert!(lights_on(&host));
        let view = host
            .capture_view([-3.2, 1.65, 0.1], [-4., 0.3, 3.3], W, H)
            .unwrap();
        assert_eq!(view.flashlight_shadow.draw_calls > 0, shadows);
        frames.push(view.rgba8);
        host.shutdown().unwrap();
    }
    let reopened = (0..W as usize * H as usize)
        .filter(|pixel| {
            let i = pixel * 4;
            // Only count surfaces with identical color before introducing the shadow.
            frames[0][i..i + 3] == frames[1][i..i + 3]
                && frames[2][i].saturating_sub(frames[3][i]) > 5
        })
        .count();
    println!(
        "opening the authored door restored the flashlight on {reopened} visible receiver pixels"
    );
    for (name, pixels) in ["open-control", "closed-control", "open", "closed"]
        .into_iter()
        .zip(&frames)
    {
        image::save_buffer(
            folder.join(format!("flash-door-{name}.png")),
            pixels,
            W,
            H,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    assert!(
        reopened > 15,
        "expected the opened door to admit the beam onto other visible surfaces"
    );
}
fn check_fence(root: &Path, saved: &Path, folder: &Path, panel: &[u8]) {
    let mut scene = engine::load_scene(saved).unwrap();
    let fence = scene
        .entities()
        .into_iter()
        .find(|&e| {
            scene
                .model(e)
                .is_some_and(|m| m.as_str() == "models/ChainLinkFence.glb")
        })
        .unwrap();
    assert_eq!(
        scene.collider(fence).unwrap().half_extents(),
        [1.25, 0.9, 0.04]
    );
    scene.set_model(fence, None);
    let path = folder.join("no-fence.scene.json");
    engine::save_scene(&path, &scene).unwrap();
    let mut reference = open(root, Some(&path));
    let bare = fence_view(&mut reference);
    reference.shutdown().unwrap();
    // Every patch in the body of the panel shows both solid wire and unchanged background.
    for y in (120..240).step_by(30) {
        for x in (230..410).step_by(30) {
            let mut wire = 0;
            for row in y..y + 30 {
                for col in x..x + 30 {
                    let i = (row * W as usize + col) * 4;
                    wire += usize::from(panel[i..i + 4] != bare[i..i + 4]);
                }
            }
            assert!(
                (60..650).contains(&wire),
                "patch {x},{y}: {wire} wire pixels"
            );
        }
    }
}
fn replay_lamp(root: &Path, folder: &Path) {
    use engine::{
        InputSystem,
        playtest::{
            ReplayInput,
            headless::{self, HeadlessScript},
            live::LiveSessionConfig,
            screenshots::ScreenshotRequest,
        },
    };
    let trace = folder.join("flashlight.jsonl");
    for replay in [false, true] {
        let mode = if replay { "replay" } else { "record" };
        let cfg = config(root)
            .unwrap()
            .with_asset_server_config(AssetServerConfig {
                development_cook_cache: None,
                ..Default::default()
            });
        let mut input = InputSystem::new(controls().unwrap()).unwrap();
        let mut steps = Vec::new();
        let report = folder.join(format!("{mode}.json"));
        let session = if replay {
            LiveSessionConfig::replay(&trace, report)
        } else {
            for tick in 1..=3 {
                if tick > 1 {
                    input.key(InputKey::E, tick == 2, false);
                }
                steps.push(ReplayInput::capture(&input.consume(), [0., 0.]).unwrap());
            }
            LiveSessionConfig::record(&trace, report, 3)
        };
        let shots = [1u64, 3]
            .into_iter()
            .map(|tick| {
                let shot =
                    ScreenshotRequest::new(tick, folder.join(format!("{mode}-{tick}.png")), W, H);
                if replay {
                    shot.compare_to(
                        folder.join(format!("record-{tick}.png")),
                        Default::default(),
                    )
                } else {
                    shot
                }
            })
            .collect();
        let report = headless::run(
            cfg.with_playtest_session(session.with_screenshots(shots)),
            HeadlessScript::new([-4., 0.92, 1.8], steps),
        )
        .unwrap();
        assert!(
            report.passed
                && report.screenshots.len() == 2
                && report.screenshots.iter().all(|s| s.passed),
            "{report:?}"
        );
    }
    let center = |tick| {
        image::open(folder.join(format!("record-{tick}.png")))
            .unwrap()
            .to_rgba8()
            .get_pixel(W / 2, H / 2)[0]
    };
    assert!(center(1) > center(3).saturating_add(20));
}
fn render(root: &Path, folder: &Path) -> Vec<Vec<u8>> {
    fs::create_dir(folder).unwrap();
    let mut host = open(root, None);
    assert_eq!(host.scene().lights().count(), 5);
    assert!(lights_on(&host));
    let [x, _, z] = host.player().position;
    assert!(
        (x + 4.).abs() < 0.01 && (z - 8.).abs() < 0.01,
        "unexpected doorstep approach: {x}, {z}"
    );
    let approach = host.capture(W, H).unwrap().rgba8;
    host.key(InputKey::W, true).unwrap();
    for _ in 0..240 {
        host.tick().unwrap();
        if host.player().position[2] < 1.8 {
            break;
        }
    }
    host.key(InputKey::W, false).unwrap();
    let position = host.player().position;
    assert!(
        position[2] < 1.8 && (position[0] + 4.).abs() < 0.2 && (0.65..1.4).contains(&position[1]),
        "doorway traversal ended at {position:?}"
    );
    let inside = host.capture(W, H).unwrap().rgba8;
    assert!(inside != approach);
    println!(
        "Walked through the open door to {position:?} at tick {}",
        host.completed_tick()
    );
    let on = room(&mut host);
    host.key(InputKey::E, true).unwrap();
    host.tick().unwrap();
    assert!(!lights_on(&host));
    host.key(InputKey::E, false).unwrap();
    host.tick().unwrap();
    let off = room(&mut host);
    let exterior = host
        .capture_view([1., 2.3, 10.], [-2., 1.9, 0.], W, H)
        .unwrap()
        .rgba8;
    let skyline = host
        .capture_view([-16., 4.4, -16.], [-9., 6.1, -8.], W, H)
        .unwrap()
        .rgba8;
    let panel = fence_view(&mut host);
    for (name, mode) in [
        ("off", engine::AntiAliasing::Off),
        ("fxaa", engine::AntiAliasing::Fxaa),
        ("msaa4", engine::AntiAliasing::Msaa4),
    ] {
        let active = host.set_anti_aliasing(mode).unwrap();
        let frame = host
            .capture_view([-9., 3.1, -9.], [-2., 4.3, -1.], W, H)
            .unwrap()
            .rgba8;
        image::save_buffer(
            folder.join(format!("edges-{name}.png")),
            &frame,
            W,
            H,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let fence = fence_view(&mut host);
        image::save_buffer(
            folder.join(format!("fence-{name}.png")),
            &fence,
            W,
            H,
            image::ColorType::Rgba8,
        )
        .unwrap();
        println!("edge comparison requested {mode:?}, active {active:?}");
    }
    assert!(
        fence_view(&mut host) == panel,
        "returning to the startup mode changed the fence"
    );

    let saved = folder.join("saved.scene.json");
    engine::save_scene(&saved, host.scene()).unwrap();
    host.shutdown().unwrap();
    check_fence(root, &saved, folder, &panel);
    let closed = check_door_shadow(root, &saved, folder);
    check_flashlight_door(root, &saved, folder);
    shadow_walk::check(root, &saved, folder);
    let mut restored = open(root, Some(&saved));
    assert!(!lights_on(&restored));
    assert!(
        room(&mut restored) == off,
        "cold scene load changed the unlit room"
    );
    restored.key(InputKey::E, true).unwrap();
    restored.tick().unwrap();
    assert!(lights_on(&restored));
    assert!(
        room(&mut restored) == on,
        "re-enabling the restored lamp changed its beam"
    );
    restored.shutdown().unwrap();
    replay_lamp(root, folder);
    let changed = on
        .as_chunks::<4>()
        .0
        .iter()
        .zip(off.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    let center = ((H / 2 * W + W / 2) * 4) as usize;
    println!(
        "flashlight changed {changed} pixels, center {:?} -> {:?}",
        &off[center..center + 3],
        &on[center..center + 3]
    );
    assert!(changed > (W * H / 20) as usize && on[center] > off[center].saturating_add(20));
    for (label, pixels) in [
        ("fence", &panel),
        ("approach", &approach),
        ("walked-inside", &inside),
        ("exterior", &exterior),
        ("dusk-skyline", &skyline),
        ("interior-on", &on),
        ("interior-off", &off),
    ] {
        image::save_buffer(
            folder.join(format!("{label}.png")),
            pixels,
            W,
            H,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
    vec![exterior, off, on, approach, inside, panel, closed, skyline]
}
#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn authored_dusk_and_flashlight_survive_scene_save_and_a_source_free_pack() {
    let temp = std::env::temp_dir().join(format!(
        "ube-lighting-{}",
        engine::AssetId::random().unwrap()
    ));
    let work = std::env::var_os("UBE_LOOKDEV_EVIDENCE").map_or_else(|| temp.clone(), PathBuf::from);
    fs::create_dir_all(&work).unwrap();
    let assets = work.join("assets");
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    for file in [
        SCENE,
        "models/ModularBuilding.glb",
        "models/ModularPavement.glb",
        "models/ChainLinkFence.glb",
    ] {
        for path in [file.to_owned(), format!("{file}.meta")] {
            let dest = assets.join(&path);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::copy(source.join(path), dest).unwrap();
        }
    }
    let loose = render(&assets, &work.join("loose"));
    let pack = work.join("lookdev.pak");
    {
        let root = AssetRoot::discover(Some(&assets)).unwrap();
        engine::asset_tools::build_pack_with_registry(
            &root,
            &AssetRegistry::scan(&root).unwrap(),
            &work.join("cook"),
            &Default::default(),
            Arc::new(ComponentRegistry::new()),
            &mut fs::File::create_new(&pack).unwrap(),
        )
        .unwrap();
    }
    fs::rename(&assets, work.join("offline")).unwrap();
    let packed = render(&pack, &work.join("packed"));
    for (a, b) in loose.iter().zip(packed) {
        assert!(
            a == &b,
            "cooked lighting image differs from authored source"
        );
    }
    if work == temp {
        fs::remove_dir_all(temp).unwrap();
    }
}
