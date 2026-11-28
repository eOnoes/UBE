use super::*;
use crate::district::{self, DistrictManifest};
use serde_json::json;

mod crossing;

fn configuration(
    root: &AssetRoot,
    out: &Path,
    handle: SaveHandle,
) -> (AppConfig, DistrictManifest) {
    let (scene, game, manifest) = district::create(root, handle.clone()).unwrap();
    let data = out.join("data");
    fs::create_dir_all(&data).unwrap();
    let config = AppConfig::new("Depot Row persistence acceptance")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "district-persistence")
        .unwrap()
        .with_user_data_base(&data)
        .with_save_control(handle.clone(), "0.1")
        .with_save_factory(Factory(handle))
        .with_game_plugin(game)
        .with_input_map(input_map().unwrap())
        .with_camera_mode(CameraMode::ThirdPerson)
        .with_development_cook_cache(None)
        .with_simulation_seed(72)
        .without_audio();
    (config, manifest)
}

fn verify_manifest(host: &GameHost, manifest: &DistrictManifest) {
    let scene = host.scene();
    assert_eq!(manifest.name, "Depot Row");
    assert_eq!(manifest.buildings.len(), 12);
    assert_eq!(manifest.props.len(), 12);
    assert_eq!(scene.prefab_assets().count(), 24);
    for owner in &manifest.buildings {
        assert!(owner.resolved(scene).is_some());
    }
    for (index, owner) in manifest.props.iter().enumerate() {
        let entity = owner.resolved(scene).unwrap();
        let value = scene.component::<Container>(entity).unwrap();
        assert_eq!(value.supplies, 0);
        let expected = if index == 0 {
            &manifest.functional_containers[0]
        } else {
            &manifest.props[index - 1]
        };
        assert_eq!(value.partner.id(), expected.id());
        assert_eq!(value.partner.resolved(scene), expected.resolved(scene));
        assert!(value.partner.resolved(scene).is_some());
    }
    assert!(manifest.added_barricade.resolved(scene).is_some());
    assert!(manifest.removed_member.resolved(scene).is_none());
    let door = manifest.pinned_door.resolved(scene).unwrap();
    let expected = Transform::default()
        .with_rotation_y(std::f32::consts::FRAC_PI_4)
        .rotation;
    assert_eq!(scene.local_transform(door).unwrap().rotation, expected);
}

fn wide(host: &mut GameHost, out: &Path, name: &str) -> Vec<u8> {
    let f = host
        .capture_view([30., 32., 38.], [0., 0., 4.], 768, 512)
        .unwrap();
    assert!(f.draw_calls > 0 && f.triangles > 0);
    fs::write(out.join(format!("{name}.rgba")), &f.rgba8).unwrap();
    image::save_buffer(
        out.join(format!("{name}.png")),
        &f.rgba8,
        f.width,
        f.height,
        image::ColorType::Rgba8,
    )
    .unwrap();
    f.rgba8
}
fn snapshot(host: &GameHost) -> Vec<u8> {
    host.snapshot().unwrap().encode().unwrap()
}
fn finish(host: GameHost) {
    let stats = host.shutdown().unwrap();
    assert_eq!(
        (
            stats.live,
            stats.cpu_bytes,
            stats.gpu_bytes,
            stats.outstanding_jobs
        ),
        (0, 0, 0, 0)
    );
}

fn run(out: &Path, root: &AssetRoot) {
    let handle = SaveHandle::new();
    let (config, manifest) = configuration(root, out, handle.clone());
    let mut host = GameHost::new(config, [-4., 1., -4.9]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    verify_manifest(&host, &manifest);
    fs::write(
        out.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    let baseline = host.scene().to_document().unwrap();
    let intact = baseline
        .prefabs
        .iter()
        .find(|p| p.root == manifest.buildings[2].id())
        .unwrap()
        .clone();
    let closed = frame(&mut host, out, "near-closed");
    wide(&mut host, out, "wide-closed");
    press(&mut host, &[InputKey::E, InputKey::R]);
    let state: State =
        serde_json::from_slice(&host.snapshot().unwrap().game().unwrap().bytes).unwrap();
    assert!(state.open);
    assert_eq!(state.carried, 1);
    press(&mut host, &[InputKey::F6]);
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Saved {
            generation: 1,
            completed_tick: 2,
            ..
        })
    ));
    verify_manifest(&host, &manifest);
    let expected = snapshot(&host);
    let player = host.player();
    let view = host.capture(192, 128).unwrap().rgba8;
    fs::write(out.join("saved-player-view.rgba"), &view).unwrap();
    fs::write(out.join("saved-snapshot.json"), &expected).unwrap();
    let saved_doc = host.scene().to_document().unwrap();
    assert_eq!(
        saved_doc
            .prefabs
            .iter()
            .find(|p| p.root == manifest.buildings[2].id())
            .unwrap(),
        &intact
    );
    let near = frame(&mut host, out, "near-saved");
    assert_ne!(closed, near);
    let saved = wide(&mut host, out, "wide-saved");
    press(&mut host, &[InputKey::E, InputKey::R, InputKey::D]);
    assert_ne!(snapshot(&host), expected);
    assert_ne!(frame(&mut host, out, "near-changed"), near);
    wide(&mut host, out, "wide-changed");
    press(&mut host, &[InputKey::F7]);
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Loaded {
            generation: 1,
            completed_tick: 2,
            ..
        })
    ));
    assert_eq!(snapshot(&host), expected);
    assert_eq!(host.player(), player);
    assert_eq!(host.capture(192, 128).unwrap().rgba8, view);
    verify_manifest(&host, &manifest);
    assert_eq!(wide(&mut host, out, "wide-loaded"), saved);
    assert_eq!(frame(&mut host, out, "near-loaded"), near);
    fs::write(out.join("loaded-snapshot.json"), snapshot(&host)).unwrap();
    finish(host);

    restart(out, root, "acceptance::district::district_process_probe");
    fs::write(
        out.join("district-report.json"),
        serde_json::to_vec_pretty(&json!({
            "passed":true,"name":"Depot Row","building_instances":12,"prop_instances":12,
            "independent_authored_addition_removal_override":true,"linked_registered_props":12,
            "intact_other_instance":true,"complete_live_and_cold_snapshots_equal":true,
            "real_near_and_wide_frames_equal":true,"managed_shutdown_zero":true,
            "window_created":false,"physical_device_opened":false,
            "os_process_restart_certified":true,"district_performance_certified":false
        }))
        .unwrap(),
    )
    .unwrap();
}

fn restart(out: &Path, root: &AssetRoot, probe: &str) {
    use std::process::{Command, Stdio};
    let mut process = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            probe,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("UBE_DISTRICT_RESTART_OUT", out)
        .env("UBE_DISTRICT_RESTART_ASSETS", root.path())
        .stdout(Stdio::from(
            fs::File::create_new(out.join("restart.stdout.log")).unwrap(),
        ))
        .stderr(Stdio::from(
            fs::File::create_new(out.join("restart.stderr.log")).unwrap(),
        ))
        .spawn()
        .unwrap();
    let pid = process.id();
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(status) = process.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            process.kill().unwrap();
            process.wait().unwrap();
            panic!("Owned district reader PID {pid} timed out; retained restart logs");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    fs::write(
        out.join("restart-process.json"),
        serde_json::to_vec_pretty(&json!({"pid":pid,"parent_pid":std::process::id(),
            "exit_code":status.code(),"separate_process":true}))
        .unwrap(),
    )
    .unwrap();
    assert!(
        status.success(),
        "Fresh district reader failed; retained restart logs"
    );
    assert!(
        fs::read_to_string(out.join("restart.stdout.log"))
            .unwrap()
            .contains("1 passed; 0 failed;")
    );
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("restart-report.json")).unwrap()).unwrap();
    assert_eq!(report["passed"], true);
    assert_eq!(report["pid"], pid);
}

fn restart_inputs() -> (PathBuf, AssetRoot) {
    let out =
        PathBuf::from(std::env::var_os("UBE_DISTRICT_RESTART_OUT").expect("child-only output"))
            .canonicalize()
            .unwrap();
    assert_eq!(
        out.parent(),
        Some(workspace().join("artifacts/phase-4").as_path())
    );
    let assets =
        PathBuf::from(std::env::var_os("UBE_DISTRICT_RESTART_ASSETS").expect("child-only assets"))
            .canonicalize()
            .unwrap();
    assert!(assets.starts_with(&out));
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    (out, root)
}

#[test]
#[ignore = "child-only fresh-process district reader; launched by district acceptance"]
fn district_process_probe() {
    let (out, root) = restart_inputs();
    let manifest: DistrictManifest =
        serde_json::from_slice(&fs::read(out.join("manifest.json")).unwrap()).unwrap();
    let expected = fs::read(out.join("saved-snapshot.json")).unwrap();
    let handle = SaveHandle::new();
    let (config, fresh) = configuration(&root, &out, handle.clone());
    assert_eq!(
        serde_json::to_value(&fresh).unwrap(),
        serde_json::to_value(&manifest).unwrap()
    );
    let mut host = GameHost::new(config, [0., 1., 18.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    assert_ne!(snapshot(&host), expected);
    handle.load("demo").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Loaded {
            generation: 1,
            completed_tick: 2,
            ..
        })
    ));
    assert_eq!(snapshot(&host), expected);
    assert_eq!(
        host.capture(192, 128).unwrap().rgba8,
        fs::read(out.join("saved-player-view.rgba")).unwrap()
    );
    verify_manifest(&host, &manifest);
    assert_eq!(
        wide(&mut host, &out, "wide-cold"),
        fs::read(out.join("wide-saved.rgba")).unwrap()
    );
    assert_eq!(
        frame(&mut host, &out, "near-cold"),
        fs::read(out.join("near-saved.rgba")).unwrap()
    );
    fs::write(out.join("cold-snapshot.json"), snapshot(&host)).unwrap();
    let codec = GameSaveCodec::new(
        save_format::GameIdentity::new("tests", "district-persistence").unwrap(),
    );
    let saves = out.join("data/tests/district-persistence/saves");
    for name in ["demo.save", "demo.bak1", "demo.bak2"] {
        let record = fs::read(saves.join(name)).unwrap();
        let (header, payload) = codec.decode(&record).unwrap();
        assert_eq!(header.generation, 1);
        assert_eq!(payload, expected);
    }
    finish(host);
    fs::write(
        out.join("restart-report.json"),
        serde_json::to_vec_pretty(&json!({
            "passed":true,"pid":std::process::id(),"fresh_native_process":true,
            "complete_payload_equal":true,"three_recovery_records_equal":true,
            "near_wide_player_frames_equal":true,"all_manifest_references_checked":true,
            "managed_shutdown_zero":true,"window_created":false,"physical_device_opened":false
        }))
        .unwrap(),
    )
    .unwrap();
}

fn source_with_prop(out: &Path) -> AssetRoot {
    let root = source(out);
    for name in [
        district::PROP_PATH,
        "prefabs/persistence-district-prop.prefab.json.meta",
    ] {
        fs::copy(
            workspace().join("assets").join(name),
            root.path().join(name),
        )
        .unwrap();
    }
    root
}

#[test]
#[ignore = "explicit full authored district persistence and real wide/near GPU acceptance"]
fn authored_district_live_save_and_cold_reload_preserve_every_instance() {
    let out = output();
    let root = source_with_prop(&out);
    run(&out, &root);
    println!("PUBLIC_DISTRICT_ACCEPTANCE {}", out.display());
}

#[cfg(feature = "asset-tools")]
#[test]
#[ignore = "explicit source-free packaged district persistence and real GPU acceptance"]
fn packaged_authored_district_restores_without_source_files() {
    let out = output();
    let root = source_with_prop(&out);
    let pack = out.join("district.pak");
    let assets = AssetRegistry::scan(&root).unwrap();
    let mut file = fs::File::create_new(&pack).unwrap();
    asset_tools::build_pack_with_registry(
        &root,
        &assets,
        &out.join("cook"),
        &Default::default(),
        registry().unwrap(),
        &mut file,
    )
    .unwrap();
    drop(file);
    drop(root);
    let from = out.join("source");
    let to = out.join("source-offline");
    assert_eq!(from.parent(), Some(out.as_path()));
    assert_eq!(to.parent(), Some(out.as_path()));
    assert!(!to.exists());
    fs::rename(from, to).unwrap();
    let root = AssetRoot::discover(Some(&pack)).unwrap();
    run(&out, &root);
    println!("PUBLIC_PACKAGED_DISTRICT_ACCEPTANCE {}", out.display());
}
