use super::publish;
use crate::{Scene, Transform, load_scene, save_scene, save_scene_atomic};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "ube-scene-test-{}",
        engine_core::AssetId::random().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}

fn complete_snapshots(dir: &Path) -> (PathBuf, Vec<u8>, Vec<u8>) {
    let path = dir.join("城 block.scene.json");
    let mut scene = Scene::new();
    save_scene_atomic(&path, &scene).unwrap();
    let old = fs::read(&path).unwrap();
    scene.spawn(Transform::default());
    let expected = dir.join("expected");
    save_scene(&expected, &scene).unwrap();
    let new = fs::read(&expected).unwrap();
    fs::remove_file(expected).unwrap();
    (path, old, new)
}

#[test]
fn failed_partial_write_leaves_previous_image_or_absent_name() {
    let dir = scratch();
    let (path, old, new) = complete_snapshots(&dir);
    for target in [&path, &dir.join("first.json")] {
        let error = publish(target, |file| {
            file.write_all(&new[..new.len() / 2])?;
            Err(io::Error::other("injected failed write"))
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "injected failed write");
        assert_eq!(fs::read(&path).unwrap(), old);
        assert!(!dir.join("first.json").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }
    publish(&path, |file| file.write_all(&new)).unwrap();
    assert_eq!(fs::read(&path).unwrap(), new);
    load_scene(&path).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn two_writers_only_publish_complete_snapshots() {
    use std::sync::mpsc;
    let dir = scratch();
    let (path, old, first) = complete_snapshots(&dir);
    let mut second = first.clone();
    second.push(b'\n');
    thread::scope(|scope| {
        let start = |bytes: &[u8], ready: mpsc::Sender<()>, finish: mpsc::Receiver<()>| {
            publish(&path, |file| {
                let (a, b) = bytes.split_at(bytes.len() / 2);
                file.write_all(a)?;
                ready.send(()).unwrap();
                finish.recv_timeout(Duration::from_secs(30)).unwrap();
                file.write_all(b)
            })
            .unwrap();
        };
        let (ready, events) = mpsc::channel();
        let (go1, wait1) = mpsc::channel();
        let (go2, wait2) = mpsc::channel();
        let a_ready = ready.clone();
        let first_bytes = &first;
        let second_bytes = &second;
        let a = scope.spawn(move || start(first_bytes, a_ready, wait1));
        let b = scope.spawn(move || start(second_bytes, ready, wait2));
        for _ in 0..2 {
            events.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), old);
        go1.send(()).unwrap();
        a.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), first);
        go2.send(()).unwrap();
        b.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), second);
    });
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn killing_writer_before_publish_preserves_scene_and_allows_retry() {
    const CHILD: &str = "UBE_TEST_WORKSPACE_SAVE_KILL_DIR";
    if let Some(dir) = std::env::var_os(CHILD) {
        let dir = PathBuf::from(dir);
        publish(&dir.join("城 block.scene.json"), |file| {
            file.write_all(b"{\"partial\":")?;
            file.sync_all()?;
            fs::write(dir.join("ready"), [])?;
            thread::sleep(Duration::from_secs(30));
            Err(io::Error::other("parent did not stop writer"))
        })
        .unwrap();
        return;
    }
    let dir = scratch();
    let (path, old, new) = complete_snapshots(&dir);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", thread::current().name().unwrap()])
        .env(CHILD, &dir)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !dir.join("ready").exists() && Instant::now() < deadline {
        assert!(
            child.try_wait().unwrap().is_none(),
            "writer exited before staging"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let ready = dir.join("ready").exists();
    let during = fs::read(&path);
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(ready, "child never staged its partial write");
    assert_eq!(during.unwrap(), old);
    assert_eq!(fs::read(&path).unwrap(), old);
    load_scene(&path).unwrap();
    publish(&path, |file| file.write_all(&new)).unwrap();
    assert_eq!(fs::read(&path).unwrap(), new);
    load_scene(&path).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn replacement_preserves_inherited_and_protected_windows_access_lists() {
    let dir = scratch();
    let (path, _, new) = complete_snapshots(&dir);
    let name = path.file_name().unwrap();
    let acl = |arguments: &[&str]| {
        let result = Command::new("icacls.exe")
            .current_dir(&dir)
            .arg(name)
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "icacls: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    for protected in [false, true] {
        if protected {
            // Freeze the fixture's existing permissions, keeping its rules.
            acl(&["/inheritance:d"]);
        }
        acl(&["/save", "before.acl"]);
        publish(&path, |file| file.write_all(&new)).unwrap();
        acl(&["/save", "after.acl"]);
        assert!(
            fs::read(dir.join("before.acl")).unwrap() == fs::read(dir.join("after.acl")).unwrap(),
            "access rules or inheritance flags changed (protected = {protected})"
        );
    }
    assert_eq!(fs::read(&path).unwrap(), new);
    fs::remove_dir_all(dir).unwrap();
}
