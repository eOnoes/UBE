use super::*;
pub(super) fn run(out: &Path, root: &AssetRoot) {
    use std::process::{Command, Stdio};
    let mut process = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "acceptance::meshes::restart::mesh_process_probe",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("UBE_MESH_RESTART_OUT", out)
        .env("UBE_MESH_RESTART_ASSETS", root.path())
        .stdout(Stdio::from(
            fs::File::create_new(out.join("mesh-restart.stdout.log")).unwrap(),
        ))
        .stderr(Stdio::from(
            fs::File::create_new(out.join("mesh-restart.stderr.log")).unwrap(),
        ))
        .spawn()
        .unwrap();
    let pid = process.id();
    assert_ne!(pid, std::process::id());
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        if let Some(status) = process.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            process.kill().unwrap();
            process.wait().unwrap();
            panic!("Owned mesh reader PID {pid} timed out; retained logs");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    fs::write(out.join("mesh-restart-process.json"), serde_json::to_vec_pretty(&serde_json::json!({
        "pid":pid,"parent_pid":std::process::id(),"exit_code":status.code(),"separate_process":true,
    })).unwrap()).unwrap();
    assert!(status.success(), "fresh mesh reader failed; retained logs");
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("mesh-restart-report.json")).unwrap()).unwrap();
    assert_eq!(report["passed"], true);
    assert_eq!(report["pid"], pid);
    assert!(
        fs::read_to_string(out.join("mesh-restart.stdout.log"))
            .unwrap()
            .contains("1 passed; 0 failed;")
    );
}
#[test]
#[ignore = "child-only fresh OS-process packed mesh reader; launched by parent acceptance"]
fn mesh_process_probe() {
    let out = PathBuf::from(std::env::var_os("UBE_MESH_RESTART_OUT").expect("child-only output"))
        .canonicalize()
        .unwrap();
    assert_eq!(
        out.parent(),
        Some(workspace().join("artifacts/phase-4").as_path())
    );
    let assets =
        PathBuf::from(std::env::var_os("UBE_MESH_RESTART_ASSETS").expect("child-only assets"))
            .canonicalize()
            .unwrap();
    assert!(assets.starts_with(&out));
    assert_eq!(assets.file_name().unwrap(), "mesh-game.pak");
    assert!(!out.join("source").exists());
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    let handle = SaveHandle::new();
    let (configuration, _) = config(&root, &out, handle.clone());
    let mut host = GameHost::new(configuration, [0., 1., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let expected = fs::read(out.join("mesh-saved-snapshot.json")).unwrap();
    assert_ne!(
        serde_json::to_vec_pretty(&serde_json::to_value(host.snapshot().unwrap()).unwrap())
            .unwrap(),
        expected
    );
    handle.load("demo").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let actual = serde_json::to_value(host.snapshot().unwrap()).unwrap();
    let actual = serde_json::to_vec_pretty(&actual).unwrap();
    fs::write(out.join("mesh-process-restored-snapshot.json"), &actual).unwrap();
    assert!(
        actual == expected,
        "restored snapshot wire bytes differ; retained both JSON inputs"
    );
    assert_eq!(
        frame(&mut host, &out, "mesh-process-restored"),
        fs::read(out.join("mesh-saved.rgba")).unwrap()
    );
    host.tick().unwrap(); // real callback queries and restored body dynamics
    let continued = serde_json::to_value(host.snapshot().unwrap()).unwrap();
    let continued = serde_json::to_vec_pretty(&continued).unwrap();
    let expected = fs::read(out.join("mesh-continued-snapshot.json")).unwrap();
    assert_eq!(continued, expected);
    fs::write(out.join("mesh-process-continued-snapshot.json"), &continued).unwrap();
    assert_eq!(
        frame(&mut host, &out, "mesh-process-continued"),
        fs::read(out.join("mesh-cold-continued.rgba")).unwrap()
    );
    zero(host.shutdown().unwrap());
    fs::write(
        out.join("mesh-restart-report.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "passed":true,"pid":std::process::id(),"fresh_native_process":true,
            "complete_saved_payload_equal":true,"continued_payload_equal":true,
            "restored_and_continued_pixels_equal":true,"actual_callback_queries":true,
            "source_assets_offline":true,"shutdown_zero":true,
            "window_created":false,"physical_device_opened":false,
        }))
        .unwrap(),
    )
    .unwrap();
}
