use super::*;
use engine::{
    save_backend::{SaveBackend, SaveBackendFactory},
    save_fs::{NativeSaveFs, SaveFile, SaveFs},
    save_store::AtomicStore,
};
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
};
struct ObservedFs {
    inner: NativeSaveFs,
    mode: Arc<AtomicU8>,
}
fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "injected coordinator IO denial",
    )
}
impl SaveFs for ObservedFs {
    type File = fs::File;
    type Lock = <NativeSaveFs as SaveFs>::Lock;
    fn lock(&self, file: &SaveFile, shared: bool) -> io::Result<Self::Lock> {
        self.inner.lock(file, shared)
    }
    fn open_read(&self, file: &SaveFile, limit: usize) -> io::Result<Option<Self::File>> {
        if self.mode.load(Ordering::SeqCst) == 2 {
            return Err(denied());
        }
        self.inner.open_read(file, limit)
    }
    fn create_new(&self, file: &SaveFile) -> io::Result<Self::File> {
        self.inner.create_new(file)
    }
    fn sync(&self, file: &Self::File) -> io::Result<()> {
        self.inner.sync(file)
    }
    fn close(&self, file: Self::File) -> io::Result<()> {
        self.inner.close(file)
    }
    fn replace(&self, from: &SaveFile, to: &SaveFile) -> io::Result<()> {
        if self.mode.load(Ordering::SeqCst) == 1 {
            return Err(denied());
        }
        self.inner.replace(from, to)
    }
    fn remove(&self, file: &SaveFile) -> io::Result<()> {
        self.inner.remove(file)
    }
}
struct ObservedFactory {
    mode: Arc<AtomicU8>,
    threads: Arc<Mutex<Vec<String>>>,
}
impl SaveBackendFactory for ObservedFactory {
    fn open(&self, root: &Path, codec: GameSaveCodec) -> Result<Box<dyn SaveBackend>, String> {
        let thread = std::thread::current();
        self.threads
            .lock()
            .unwrap()
            .push(thread.name().unwrap_or("unnamed").to_owned());
        if self.mode.load(Ordering::SeqCst) == 4 {
            panic!("injected backend factory panic");
        }
        if self.mode.load(Ordering::SeqCst) == 3 {
            return Err("injected backend creation denial".into());
        }
        Ok(Box::new(AtomicStore::new(
            ObservedFs {
                inner: NativeSaveFs::new(root).map_err(|e| e.to_string())?,
                mode: self.mode.clone(),
            },
            codec,
        )))
    }
}
#[test]
#[ignore = "explicit real coordinator worker injection and active game/pixel/input preservation"]
fn coordinator_backend_failures_preserve_the_running_game_and_complete_previous_save() {
    let out = output();
    let root = source(&out);
    let handle = SaveHandle::new();
    let mode = Arc::new(AtomicU8::new(0));
    let threads = Arc::new(Mutex::new(Vec::new()));
    let config =
        configuration(&root, &out, handle.clone()).with_save_backend_factory(ObservedFactory {
            mode: mode.clone(),
            threads: threads.clone(),
        });
    let mut host = GameHost::new(config, [-4., 1., -4.9]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    press(&mut host, &[InputKey::F6]);
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let saves = out.join("data/tests/public-persistence/saves");
    let original = ["demo.save", "demo.bak1", "demo.bak2"]
        .map(|name| (name, fs::read(saves.join(name)).unwrap()));
    press(&mut host, &[InputKey::E, InputKey::R]);
    let working_pixels = frame(&mut host, &out, "working");
    host.key(InputKey::D, true).unwrap();
    for (failure, key) in [
        (1, InputKey::F6),
        (2, InputKey::F7),
        (3, InputKey::F6),
        (4, InputKey::F6),
    ] {
        mode.store(failure, Ordering::SeqCst);
        press(&mut host, &[key]);
        let expected = host.snapshot().unwrap().encode().unwrap();
        let rejected = event(&mut host, &handle);
        assert!(rejected.result.is_err(), "{rejected:?}");
        assert_eq!(host.snapshot().unwrap().encode().unwrap(), expected);
        assert_eq!(
            frame(&mut host, &out, &format!("rejected-{failure}")),
            working_pixels
        );
        for (name, bytes) in &original {
            assert_eq!(fs::read(saves.join(name)).unwrap(), *bytes);
        }
        let x = host.player().position[0];
        host.tick().unwrap();
        assert!(host.player().position[0] > x);
    }
    host.key(InputKey::D, false).unwrap();
    mode.store(0, Ordering::SeqCst);
    assert_eq!(
        threads.lock().unwrap().as_slice(),
        [
            "ube-save-io",
            "ube-save-io",
            "ube-save-io",
            "ube-save-io",
            "ube-save-io"
        ]
    );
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
    fs::write(out.join("backend-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"worker_factory_off_owner_thread":true,
        "publication_read_factory_and_panic_failures_tested":4,"active_snapshot_pixels_and_held_input_preserved":true,"all_previous_recovery_files_unchanged":true,"managed_cpu_gpu_zero":true,
        "full_per_operation_certificate":false,"process_kill_certificate":false})).unwrap()).unwrap();
    println!("PUBLIC_COORDINATOR_BACKEND_ACCEPTANCE {}", out.display());
}
