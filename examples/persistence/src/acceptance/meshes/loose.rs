//! Public facade only: exported cooked collision in an ordinary loose root.
use super::*;
const COOKED: &str = "models/collision-only.ubem";
pub(in crate::acceptance) fn fixture(out: &Path) -> AssetRoot {
    assert_eq!(
        out.canonicalize().unwrap().parent(),
        Some(workspace().join("artifacts/phase-4").as_path())
    );
    // Reuse the public offline cooker/pack reader to obtain portable UBEM bytes.
    // Runtime cases below cannot resolve the cooking pack or original source.
    let packed = packed_fixture(out);
    let bytes = packed.read_view(COLLISION, 4 * 1024 * 1024).unwrap();
    assert!(bytes.starts_with(b"UBEMDL\0\0"));
    let loose = out.join("loose");
    fs::create_dir(&loose).unwrap();
    fs::create_dir(loose.join("models")).unwrap();
    fs::create_dir(loose.join("prefabs")).unwrap();
    for path in [
        "models/BoxTextured.glb",
        "models/BoxTextured.glb.meta",
        PREFAB_PATH,
        "prefabs/persistence-building.prefab.json.meta",
        "budgets.toml",
    ] {
        fs::copy(out.join("source-offline").join(path), loose.join(path)).unwrap();
    }
    fs::write(loose.join(COOKED), &*bytes).unwrap();
    let mut meta: serde_json::Value = serde_json::from_slice(
        &fs::read(out.join("source-offline").join(format!("{COLLISION}.meta"))).unwrap(),
    )
    .unwrap();
    meta["importer"] = serde_json::json!("model");
    fs::write(
        loose.join(format!("{COOKED}.meta")),
        serde_json::to_vec_pretty(&meta).unwrap(),
    )
    .unwrap();
    drop(bytes);
    drop(packed);
    fs::rename(out.join("mesh-game.pak"), out.join("cook-pack-offline.pak")).unwrap();
    let root = AssetRoot::discover(Some(&loose)).unwrap();
    assert!(!root.is_packed() && !root.is_captured());
    assert!(!root.path().join(COLLISION).exists());
    root
}
fn snapshot(host: &GameHost) -> Vec<u8> {
    serde_json::to_vec_pretty(&serde_json::to_value(host.snapshot().unwrap()).unwrap()).unwrap()
}
#[test]
#[ignore = "explicit loose cooked mesh complete save, cold owner and fresh OS-process restoration"]
fn loose_cooked_mesh_saved_session_restores_and_continues_in_a_fresh_process() {
    let out = output();
    let root = fixture(&out);
    let handle = SaveHandle::new();
    let (config, _) = config_at(&root, &out, handle.clone(), COOKED);
    let mut host = GameHost::new(config, [0., 1., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    for _ in 0..8 {
        host.tick().unwrap();
    }
    press(&mut host, &[InputKey::E, InputKey::R]);
    let id = handle.save("demo").unwrap();
    host.tick().unwrap();
    let saved = event(&mut host, &handle);
    assert_eq!(saved.request_id, id);
    assert!(matches!(
        saved.result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let expected = snapshot(&host);
    fs::write(out.join("loose-saved-snapshot.json"), &expected).unwrap();
    let pixels = frame(&mut host, &out, "loose-saved");
    for _ in 0..30 {
        host.tick().unwrap();
    }
    assert_ne!(snapshot(&host), expected);
    let id = handle.load("demo").unwrap();
    host.tick().unwrap();
    let loaded = event(&mut host, &handle);
    assert_eq!(loaded.request_id, id);
    assert!(matches!(
        loaded.result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let actual = snapshot(&host);
    fs::write(out.join("loose-restored-snapshot.json"), &actual).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(frame(&mut host, &out, "loose-restored"), pixels);
    zero(host.shutdown().unwrap());
    let cold_handle = SaveHandle::new();
    let (config, _) = config_at(&root, &out, cold_handle.clone(), COOKED);
    let mut cold = GameHost::new(config, [0., 1., 8.]).unwrap();
    cold.wait_ready(Duration::from_secs(30)).unwrap();
    assert_ne!(snapshot(&cold), expected);
    cold_handle.load("demo").unwrap();
    cold.tick().unwrap();
    assert!(matches!(
        event(&mut cold, &cold_handle).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let actual = snapshot(&cold);
    fs::write(out.join("loose-cold-restored-snapshot.json"), &actual).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(frame(&mut cold, &out, "loose-cold-restored"), pixels);
    cold.tick().unwrap();
    fs::write(out.join("loose-continued-snapshot.json"), snapshot(&cold)).unwrap();
    frame(&mut cold, &out, "loose-cold-continued");
    zero(cold.shutdown().unwrap());
    process(&out, &root);
    fs::write(out.join("loose-save-report.json"),serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"loose_root":true,"raw_collision_source_absent":true,"cooking_pack_offline":true,
        "complete_saved_and_cold_payload_equal":true,"fresh_os_process":true,"continued_payload_and_pixels_equal":true,
        "actual_callback_queries":true,"shutdown_zero":true,"window_created":false,"physical_device_opened":false
    })).unwrap()).unwrap();
    println!("LOOSE_MESH_SAVE_ACCEPTANCE {}", out.display());
}
fn process(out: &Path, root: &AssetRoot) {
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "acceptance::meshes::loose::loose_mesh_process_probe",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("UBE_LOOSE_MESH_OUT", out)
        .env("UBE_LOOSE_MESH_ROOT", root.path())
        .stdout(Stdio::from(
            fs::File::create_new(out.join("loose-reader.stdout.log")).unwrap(),
        ))
        .stderr(Stdio::from(
            fs::File::create_new(out.join("loose-reader.stderr.log")).unwrap(),
        ))
        .spawn()
        .unwrap();
    let pid = child.id();
    assert_ne!(pid, std::process::id());
    let end = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= end {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("Owned loose mesh reader {pid} timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    fs::write(out.join("loose-process.json"),serde_json::to_vec_pretty(&serde_json::json!({"pid":pid,"parent_pid":std::process::id(),"exit_code":status.code(),"separate_process":true})).unwrap()).unwrap();
    assert!(
        status.success(),
        "loose mesh child failed; inspect retained logs"
    );
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("loose-reader-report.json")).unwrap()).unwrap();
    assert_eq!(report["passed"], true);
    assert_eq!(report["pid"], pid);
    assert!(
        fs::read_to_string(out.join("loose-reader.stdout.log"))
            .unwrap()
            .contains("1 passed; 0 failed;")
    );
}
#[test]
#[ignore = "child-only loose mesh saved-session reader; parent supplies its fixture"]
fn loose_mesh_process_probe() {
    let out = PathBuf::from(std::env::var_os("UBE_LOOSE_MESH_OUT").expect("child-only output"))
        .canonicalize()
        .unwrap();
    assert_eq!(
        out.parent(),
        Some(workspace().join("artifacts/phase-4").as_path())
    );
    let path = PathBuf::from(std::env::var_os("UBE_LOOSE_MESH_ROOT").expect("child-only root"))
        .canonicalize()
        .unwrap();
    assert_eq!(path, out.join("loose"));
    assert!(!path.join(COLLISION).exists() && !out.join("mesh-game.pak").exists());
    let root = AssetRoot::discover(Some(&path)).unwrap();
    assert!(!root.is_packed());
    let handle = SaveHandle::new();
    let (config, _) = config_at(&root, &out, handle.clone(), COOKED);
    let mut host = GameHost::new(config, [0., 1., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let expected = fs::read(out.join("loose-saved-snapshot.json")).unwrap();
    assert_ne!(snapshot(&host), expected);
    handle.load("demo").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let actual = snapshot(&host);
    fs::write(out.join("loose-process-restored-snapshot.json"), &actual).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(
        frame(&mut host, &out, "loose-process-restored"),
        fs::read(out.join("loose-saved.rgba")).unwrap()
    );
    host.tick().unwrap();
    let actual = snapshot(&host);
    fs::write(out.join("loose-process-continued-snapshot.json"), &actual).unwrap();
    assert_eq!(
        actual,
        fs::read(out.join("loose-continued-snapshot.json")).unwrap()
    );
    assert_eq!(
        frame(&mut host, &out, "loose-process-continued"),
        fs::read(out.join("loose-cold-continued.rgba")).unwrap()
    );
    zero(host.shutdown().unwrap());
    fs::write(out.join("loose-reader-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"pid":std::process::id(),
        "complete_payload_equal":true,"continued_payload_equal":true,"restored_and_continued_pixels_equal":true,"actual_callback_queries":true,"shutdown_zero":true})).unwrap()).unwrap();
}
#[test]
#[ignore = "explicit loose cooked mesh exact physics/query/game and rendered record/replay"]
fn loose_cooked_meshes_replay_actual_queries_motion_and_pixels() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = fixture(&out);
    let trace = out.join("loose-meshes.jsonl");
    let input = ReplayInput::capture(
        &InputSystem::new(InputMap::default()).unwrap().consume(),
        [0., 0.],
    )
    .unwrap();
    for replay in [false, true] {
        let (config, _) = config_at(&root, &out, SaveHandle::new(), COOKED);
        let label = if replay { "replay" } else { "record" };
        let shots = [1, 10, 20, 60]
            .into_iter()
            .map(|tick| {
                let shot =
                    ScreenshotRequest::new(tick, out.join(format!("{label}-{tick}.png")), 256, 192);
                if replay {
                    shot.compare_to(
                        out.join(format!("record-{tick}.png")),
                        ImageTolerance::default(),
                    )
                } else {
                    shot
                }
            })
            .collect();
        let session = if replay {
            LiveSessionConfig::replay(&trace, out.join("replay-report.json"))
        } else {
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 60)
        }
        .with_screenshots(shots);
        let result = headless::run(
            config.with_playtest_session(session),
            HeadlessScript::new(
                [0., 1., 8.],
                if replay {
                    vec![]
                } else {
                    vec![input.clone(); 60]
                },
            ),
        )
        .unwrap();
        assert!(result.passed && result.completed_ticks == 60);
        assert!(result.screenshots.iter().all(|shot| shot.passed));
        assert!(!result.window_created && !result.physical_device_opened);
    }
    for tick in [1, 10, 20, 60] {
        assert_eq!(
            fs::read(out.join(format!("record-{tick}.png"))).unwrap(),
            fs::read(out.join(format!("replay-{tick}.png"))).unwrap()
        );
    }
    assert!(
        !root.is_packed()
            && !root.path().join(COLLISION).exists()
            && !out.join("mesh-game.pak").exists()
    );
    println!("LOOSE_MESH_REPLAY_ACCEPTANCE {}", out.display());
}
