//! Ordered native IO observation in the real public game coordinator.
use super::*;
use engine::{
    save_backend::{SaveBackend, SaveBackendFactory},
    save_fs::{NativeSaveFs, SaveFile, SaveFs},
    save_store::{AtomicStore, SlotName},
};
use std::{
    io::{self, Read, Write},
    sync::{Arc, Mutex},
};
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct IoEvent {
    index: usize,
    label: String,
    phase: String,
}
#[derive(Default)]
struct PlanState {
    enabled: bool,
    events: Vec<IoEvent>,
    fail: Option<usize>,
    gate: usize,
    emit: bool,
    failed: bool,
    short_writes: bool,
    zero_write: bool,
    corrupt_staged: bool,
}
#[derive(Clone, Default)]
struct Plan(Arc<Mutex<PlanState>>);
impl Plan {
    fn arm(&self, fail: Option<usize>, gate: usize, emit: bool) {
        *self.0.lock().unwrap() = PlanState {
            enabled: true,
            fail,
            gate,
            emit,
            ..Default::default()
        };
    }
    fn disarm(&self) {
        self.0.lock().unwrap().enabled = false;
    }
    fn events(&self) -> Vec<IoEvent> {
        self.0.lock().unwrap().events.clone()
    }
    fn hit(&self, label: &str, phase: &str) -> io::Result<()> {
        let (event, emit, gate, fail) = {
            let mut state = self.0.lock().unwrap();
            if !state.enabled {
                return Ok(());
            }
            let event = IoEvent {
                index: state.events.len() + 1,
                label: label.into(),
                phase: phase.into(),
            };
            let fail = state.fail == Some(event.index);
            state.failed |= fail;
            state.events.push(event.clone());
            (event, state.emit, state.gate == state.events.len(), fail)
        };
        if emit {
            println!("COORD_IO {}", serde_json::to_string(&event).unwrap());
            io::stdout().flush()?;
        }
        if gate {
            println!("COORD_GATE {}", event.index);
            io::stdout().flush()?;
            let mut line = String::new();
            if io::stdin().read_line(&mut line)? == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "probe parent closed its gate",
                ));
            }
        }
        if fail {
            return Err(io::Error::new(
                if label.starts_with("write:") {
                    io::ErrorKind::StorageFull
                } else {
                    io::ErrorKind::PermissionDenied
                },
                format!("injected coordinator {label} {phase}"),
            ));
        }
        Ok(())
    }
}
fn name(file: &SaveFile) -> String {
    let name = file.as_str();
    if let Some((_, role)) = name.rsplit_once('.')
        && name.contains(".txn-")
    {
        format!("temp-{role}")
    } else {
        name.into()
    }
}
struct ObservedFile {
    inner: fs::File,
    label: String,
    plan: Plan,
}
impl Read for ObservedFile {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let label = format!("read:{}", self.label);
        self.plan.hit(&label, "before")?;
        let result = self.inner.read(bytes);
        if self.plan.0.lock().unwrap().corrupt_staged
            && self.label.starts_with("temp-")
            && let Ok(n) = result
            && n > 0
        {
            bytes[n - 1] ^= 1;
        }
        self.plan.hit(&label, "after")?;
        result
    }
}
impl Write for ObservedFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let label = format!("write:{}", self.label);
        self.plan.hit(&label, "before")?;
        let (short, zero) = {
            let state = self.plan.0.lock().unwrap();
            (state.short_writes, state.zero_write)
        };
        let result = if zero {
            Ok(0)
        } else {
            self.inner.write(
                &bytes[..if short {
                    bytes.len().min(257)
                } else {
                    bytes.len()
                }],
            )
        };
        self.plan.hit(&label, "after")?;
        result
    }
    fn flush(&mut self) -> io::Result<()> {
        let label = format!("flush:{}", self.label);
        self.plan.hit(&label, "before")?;
        let result = self.inner.flush();
        self.plan.hit(&label, "after")?;
        result
    }
}
struct ObservedFs {
    inner: NativeSaveFs,
    plan: Plan,
}
impl SaveFs for ObservedFs {
    type File = ObservedFile;
    type Lock = <NativeSaveFs as SaveFs>::Lock;
    fn lock(&self, file: &SaveFile, shared: bool) -> io::Result<Self::Lock> {
        let label = format!("lock:{}", name(file));
        self.plan.hit(&label, "before")?;
        let result = self.inner.lock(file, shared);
        self.plan.hit(&label, "after")?;
        result
    }
    fn open_read(&self, file: &SaveFile, limit: usize) -> io::Result<Option<Self::File>> {
        let label = format!("open:{}", name(file));
        self.plan.hit(&label, "before")?;
        let result = self.inner.open_read(file, limit);
        self.plan.hit(&label, "after")?;
        result.map(|f| {
            f.map(|inner| ObservedFile {
                inner,
                label: name(file),
                plan: self.plan.clone(),
            })
        })
    }
    fn create_new(&self, file: &SaveFile) -> io::Result<Self::File> {
        let label = format!("create:{}", name(file));
        self.plan.hit(&label, "before")?;
        let result = self.inner.create_new(file);
        self.plan.hit(&label, "after")?;
        result.map(|inner| ObservedFile {
            inner,
            label: name(file),
            plan: self.plan.clone(),
        })
    }
    fn sync(&self, file: &Self::File) -> io::Result<()> {
        let label = format!("sync:{}", file.label);
        self.plan.hit(&label, "before")?;
        let result = self.inner.sync(&file.inner);
        self.plan.hit(&label, "after")?;
        result
    }
    fn close(&self, file: Self::File) -> io::Result<()> {
        let label = format!("close:{}", file.label);
        self.plan.hit(&label, "before")?;
        let result = self.inner.close(file.inner);
        self.plan.hit(&label, "after")?;
        result
    }
    fn replace(&self, from: &SaveFile, to: &SaveFile) -> io::Result<()> {
        let label = format!("replace:{}", name(to));
        self.plan.hit(&label, "before")?;
        let result = self.inner.replace(from, to);
        self.plan.hit(&label, "after")?;
        result
    }
    fn remove(&self, file: &SaveFile) -> io::Result<()> {
        let label = format!("remove:{}", name(file));
        self.plan.hit(&label, "before")?;
        let result = self.inner.remove(file);
        self.plan.hit(&label, "after")?;
        result
    }
}
struct ObservedFactory(Plan);
impl SaveBackendFactory for ObservedFactory {
    fn open(&self, root: &Path, codec: GameSaveCodec) -> Result<Box<dyn SaveBackend>, String> {
        assert_eq!(std::thread::current().name(), Some("ube-save-io"));
        Ok(Box::new(AtomicStore::new(
            ObservedFs {
                inner: NativeSaveFs::new(root).map_err(|e| e.to_string())?,
                plan: self.0.clone(),
            },
            codec,
        )))
    }
}
const FILES: [&str; 3] = ["demo.save", "demo.bak1", "demo.bak2"];
fn saves(out: &Path) -> PathBuf {
    out.join("data/tests/public-persistence/saves")
}
fn codec() -> GameSaveCodec {
    GameSaveCodec::new(save_format::GameIdentity::new("tests", "public-persistence").unwrap())
}
fn open(out: &Path, plan: Plan) -> (GameHost, SaveHandle) {
    let root = if out.join("source").is_dir() {
        AssetRoot::discover(Some(&out.join("source"))).unwrap()
    } else {
        source(out)
    };
    let handle = SaveHandle::new();
    let config =
        configuration(&root, out, handle.clone()).with_save_backend_factory(ObservedFactory(plan));
    let mut host = GameHost::new(config, [-4., 1., -4.9]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    (host, handle)
}
fn pixels(host: &mut GameHost) -> Vec<u8> {
    let frame = host
        .capture_view([0., 5., 9.], [0., 1., -4.], 384, 256)
        .unwrap();
    assert!(frame.draw_calls > 0 && frame.triangles > 0);
    frame.rgba8
}
fn remember(host: &mut GameHost, out: &Path, generation: u64) {
    assert_eq!(host.completed_tick(), generation * 2);
    fs::write(
        out.join(format!("expected-{generation}.json")),
        host.snapshot().unwrap().encode().unwrap(),
    )
    .unwrap();
    fs::write(
        out.join(format!("expected-{generation}.rgba")),
        pixels(host),
    )
    .unwrap();
}
fn seed(host: &mut GameHost, handle: &SaveHandle, out: &Path) {
    for generation in 1..=3 {
        press(host, &[InputKey::E, InputKey::R, InputKey::D]);
        press(host, &[InputKey::F6]);
        assert!(
            matches!(event(host,handle).result,Ok(SaveOutcome::Saved{generation:g,completed_tick:t,..}) if g==generation && t==generation*2)
        );
        remember(host, out, generation);
    }
    fs::write(
        saves(out).join("unrelated-user-data.txt"),
        b"must survive unchanged",
    )
    .unwrap();
}
fn restore_three(host: &mut GameHost, handle: &SaveHandle, out: &Path) {
    press(host, &[InputKey::F7]);
    assert!(matches!(
        event(host, handle).result,
        Ok(SaveOutcome::Loaded {
            generation: 3,
            completed_tick: 6,
            ..
        })
    ));
    assert_eq!(
        host.snapshot().unwrap().encode().unwrap(),
        fs::read(out.join("expected-3.json")).unwrap()
    );
}
fn change(host: &mut GameHost) {
    press(host, &[InputKey::E, InputKey::R, InputKey::D]);
    host.key(InputKey::D, true).unwrap();
}
fn close(host: GameHost) {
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
fn records(out: &Path) -> Vec<u64> {
    assert_eq!(
        fs::read(saves(out).join("unrelated-user-data.txt")).unwrap(),
        b"must survive unchanged"
    );
    let root = AssetRoot::discover(Some(&out.join("source"))).unwrap();
    let components = registry().unwrap();
    let mut library = PrefabLibrary::new(components.clone());
    let doc: PrefabDocument =
        serde_json::from_slice(&fs::read(root.path().join(PREFAB_PATH)).unwrap()).unwrap();
    library.insert(&doc).unwrap();
    FILES
        .iter()
        .map(|name| {
            let bytes = fs::read(saves(out).join(name)).unwrap();
            let (header, payload) = codec().decode(&bytes).unwrap();
            let expected =
                fs::read(out.join(format!("expected-{}.json", header.generation))).unwrap();
            assert_eq!(payload, expected);
            let (_, snapshot) =
                save_runtime::SaveSnapshot::decode_record(&codec(), &bytes).unwrap();
            let prepared = snapshot
                .prepare(
                    components.clone(),
                    &library,
                    Some(&Factory(SaveHandle::new())),
                )
                .unwrap();
            assert_eq!(
                prepared.session().unwrap().completed_tick,
                header.generation * 2
            );
            header.generation
        })
        .collect()
}
fn probe_root() -> PathBuf {
    let supplied =
        std::env::var_os("UBE_COORD_PROBE_ROOT").expect("explicit coordinator probe root");
    let root = NativeSaveFs::new(PathBuf::from(supplied))
        .unwrap()
        .root()
        .to_path_buf();
    let base = workspace()
        .join("artifacts/phase-4")
        .canonicalize()
        .unwrap();
    assert!(
        root.starts_with(&base) && root != base,
        "probe root must be an owned phase-4 child"
    );
    root
}
#[test]
#[ignore = "child-process real GameHost/coordinator/GPU probe driven by coordinator_torture.py"]
fn coordinator_process_probe() {
    let out = probe_root();
    let mode = std::env::var("UBE_COORD_PROBE_MODE").unwrap();
    if mode == "blocked" {
        let store = AtomicStore::new(NativeSaveFs::new(saves(&out)).unwrap(), codec());
        assert!(store.recover(&SlotName::new("demo").unwrap()).is_err());
        println!("COORD_LOCK_BLOCKED");
        return;
    }
    let plan = Plan::default();
    let (mut host, handle) = open(&out, plan.clone());
    match mode.as_str() {
        "seed" => {
            seed(&mut host, &handle, &out);
            println!("COORD_SEEDED");
        }
        "write" => {
            restore_three(&mut host, &handle, &out);
            change(&mut host);
            let gate = std::env::var("UBE_COORD_PROBE_GATE")
                .unwrap()
                .parse()
                .unwrap();
            plan.arm(None, gate, true);
            press(&mut host, &[InputKey::F6]);
            assert!(matches!(
                event(&mut host, &handle).result,
                Ok(SaveOutcome::Saved {
                    generation: 4,
                    completed_tick: 8,
                    ..
                })
            ));
            plan.disarm();
            remember(&mut host, &out, 4);
            println!("COORD_WRITTEN");
        }
        "read" => {
            let generations = records(&out);
            let highest = *generations.iter().max().unwrap();
            press(&mut host, &[InputKey::F7]);
            let loaded = event(&mut host, &handle);
            assert!(
                matches!(loaded.result,Ok(SaveOutcome::Loaded{generation:g,completed_tick:t,..}) if g==highest && t==highest*2)
            );
            assert_eq!(
                host.snapshot().unwrap().encode().unwrap(),
                fs::read(out.join(format!("expected-{highest}.json"))).unwrap()
            );
            assert_eq!(
                pixels(&mut host),
                fs::read(out.join(format!("expected-{highest}.rgba"))).unwrap()
            );
            frame(&mut host, &out, "reader-loaded");
            let source = match &loaded.result {
                Ok(SaveOutcome::Loaded { source, .. }) => format!("{source:?}"),
                _ => unreachable!(),
            };
            println!(
                "COORD_RECOVERED {}",
                serde_json::json!({"generations":generations,"source":source,"loaded_generation":highest,"completed_tick":host.completed_tick(),"full_snapshot_and_player_match":true,"actual_gpu_pixels_match":true,"all_records_privately_prepared":true,"window_created":false,"physical_device_opened":false})
            );
        }
        _ => panic!("unknown probe mode"),
    }
    close(host);
}
#[test]
#[ignore = "exhaustive before/after native SaveFs errors through the real coordinator and GPU game"]
fn every_coordinator_save_and_load_io_failure_preserves_complete_state() {
    let out = output();
    let plan = Plan::default();
    let (mut host, handle) = open(&out, plan.clone());
    seed(&mut host, &handle, &out);
    let originals = FILES.map(|name| (name, fs::read(saves(&out).join(name)).unwrap()));
    restore_three(&mut host, &handle, &out);
    change(&mut host);
    plan.arm(None, 0, false);
    press(&mut host, &[InputKey::F6]);
    assert!(event(&mut host, &handle).result.is_ok());
    plan.disarm();
    remember(&mut host, &out, 4);
    let write_events = plan.events();
    for (name, bytes) in &originals {
        fs::write(saves(&out).join(name), bytes).unwrap();
    }
    plan.arm(None, 0, false);
    press(&mut host, &[InputKey::F7]);
    assert!(event(&mut host, &handle).result.is_ok());
    plan.disarm();
    let read_events = plan.events();
    let mut results = Vec::new();
    for (kind, baseline, key) in [
        ("save", &write_events, InputKey::F6),
        ("load", &read_events, InputKey::F7),
    ] {
        for point in 1..=baseline.len() {
            for (name, bytes) in &originals {
                fs::write(saves(&out).join(name), bytes).unwrap();
            }
            restore_three(&mut host, &handle, &out);
            change(&mut host);
            let working = pixels(&mut host);
            plan.arm(Some(point), 0, false);
            press(&mut host, &[key]);
            let expected = host.snapshot().unwrap().encode().unwrap();
            let outcome = event(&mut host, &handle);
            plan.disarm();
            let observed = plan.events();
            assert!(
                plan.0.lock().unwrap().failed,
                "fault was not reached {kind} {point}"
            );
            assert_eq!(
                &observed[..point],
                &baseline[..point],
                "IO prefix changed {kind} {point}"
            );
            let directory = format!("fault-{kind}-{point:03}");
            let case = out.join(&directory);
            fs::create_dir(&case).unwrap();
            fs::write(case.join("active-before.json"), &expected).unwrap();
            fs::write(
                case.join("active-after.json"),
                host.snapshot().unwrap().encode().unwrap(),
            )
            .unwrap();
            let after = pixels(&mut host);
            image::save_buffer(
                case.join("after.png"),
                &after,
                384,
                256,
                image::ColorType::Rgba8,
            )
            .unwrap();
            for name in FILES {
                fs::copy(saves(&out).join(name), case.join(name)).unwrap();
            }
            let loaded_generation = match &outcome.result {
                Ok(SaveOutcome::Loaded { generation, .. }) => Some(*generation),
                _ => None,
            };
            match &outcome.result {
                Ok(SaveOutcome::Loaded { generation, .. }) => {
                    assert_eq!(
                        host.snapshot().unwrap().encode().unwrap(),
                        fs::read(out.join(format!("expected-{generation}.json"))).unwrap()
                    );
                    assert_eq!(
                        pixels(&mut host),
                        fs::read(out.join(format!("expected-{generation}.rgba"))).unwrap()
                    );
                    let x = host.player().position[0];
                    host.tick().unwrap();
                    // Contact settling can round an idle coordinate by a few ULPs;
                    // a retained D contributor moves roughly0.05 units per tick.
                    assert!(
                        (host.player().position[0] - x).abs() < 1e-5,
                        "successful fallback must discard held input"
                    );
                }
                _ => {
                    assert_eq!(host.snapshot().unwrap().encode().unwrap(), expected);
                    assert_eq!(pixels(&mut host), working);
                    let x = host.player().position[0];
                    host.tick().unwrap();
                    assert!(host.player().position[0] > x);
                }
            }
            let generations = records(&out);
            assert!(generations.iter().max().is_some_and(|g| *g == 3 || *g == 4));
            results.push(serde_json::json!({"kind":kind,"event":baseline[point-1],"generations":generations,"reported_success":outcome.result.is_ok(),"directory":directory,"loaded_generation":loaded_generation}));
        }
    }
    close(host);
    fs::write(out.join("coordinator-faults.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"save_events":write_events,"load_events":read_events,"cases":results,"full_runtime_and_gpu":true})).unwrap()).unwrap();
    println!("COORDINATOR_FAULT_ACCEPTANCE {}", out.display());
}

#[test]
#[ignore = "real coordinator partial/zero-write and staged read-back corruption controls"]
fn coordinator_short_zero_and_corrupt_readback_controls() {
    let out = output();
    let plan = Plan::default();
    let (mut host, handle) = open(&out, plan.clone());
    seed(&mut host, &handle, &out);
    let originals = FILES.map(|name| (name, fs::read(saves(&out).join(name)).unwrap()));
    for mode in [0, 1, 2] {
        *plan.0.lock().unwrap() = PlanState::default();
        for (name, bytes) in &originals {
            fs::write(saves(&out).join(name), bytes).unwrap();
        }
        restore_three(&mut host, &handle, &out);
        change(&mut host);
        {
            let mut state = plan.0.lock().unwrap();
            state.short_writes = mode == 0;
            state.zero_write = mode == 1;
            state.corrupt_staged = mode == 2;
        }
        press(&mut host, &[InputKey::F6]);
        let expected = host.snapshot().unwrap().encode().unwrap();
        let working = pixels(&mut host);
        let result = event(&mut host, &handle);
        assert_eq!(host.snapshot().unwrap().encode().unwrap(), expected);
        assert_eq!(pixels(&mut host), working);
        if mode == 0 {
            assert!(matches!(
                result.result,
                Ok(SaveOutcome::Saved { generation: 4, .. })
            ));
            remember(&mut host, &out, 4);
            assert_eq!(records(&out), [4, 3, 2]);
        } else {
            assert!(result.result.is_err());
            for (name, bytes) in &originals {
                assert_eq!(fs::read(saves(&out).join(name)).unwrap(), *bytes);
            }
        }
    }
    close(host);
    println!("COORDINATOR_WRITE_CONTROLS_ACCEPTANCE {}", out.display());
}
#[test]
#[ignore = "real coordinator damaged checksum fallback and all-invalid/future-file preservation"]
fn coordinator_damaged_and_future_records_keep_usable_game_state() {
    let out = output();
    let plan = Plan::default();
    let (mut host, handle) = open(&out, plan);
    seed(&mut host, &handle, &out);
    let original = fs::read(saves(&out).join("demo.save")).unwrap();
    let mut damaged = original.clone();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(saves(&out).join("demo.save"), &damaged).unwrap();
    press(&mut host, &[InputKey::F7]);
    let loaded = event(&mut host, &handle);
    assert!(
        matches!(loaded.result,Ok(SaveOutcome::Loaded{generation:2,source:save_store::RecoverySource::Backup1,ref issues,..}) if !issues.is_empty())
    );
    assert_eq!(
        host.snapshot().unwrap().encode().unwrap(),
        fs::read(out.join("expected-2.json")).unwrap()
    );
    assert_eq!(
        pixels(&mut host),
        fs::read(out.join("expected-2.rgba")).unwrap()
    );
    for name in FILES {
        fs::write(saves(&out).join(name), &damaged).unwrap();
    }
    host.key(InputKey::D, true).unwrap();
    press(&mut host, &[InputKey::F7]);
    let expected = host.snapshot().unwrap().encode().unwrap();
    let working = pixels(&mut host);
    assert!(event(&mut host, &handle).result.is_err());
    assert_eq!(host.snapshot().unwrap().encode().unwrap(), expected);
    assert_eq!(pixels(&mut host), working);
    let mut future = original;
    future[8..12].copy_from_slice(&999u32.to_le_bytes());
    for name in FILES {
        fs::write(saves(&out).join(name), &future).unwrap();
    }
    press(&mut host, &[InputKey::F6]);
    let expected = host.snapshot().unwrap().encode().unwrap();
    let rejected = event(&mut host, &handle);
    assert!(rejected.result.is_err());
    assert_eq!(host.snapshot().unwrap().encode().unwrap(), expected);
    for name in FILES {
        assert_eq!(fs::read(saves(&out).join(name)).unwrap(), future);
    }
    let x = host.player().position[0];
    host.tick().unwrap();
    assert!(host.player().position[0] > x);
    assert_eq!(
        fs::read(saves(&out).join("unrelated-user-data.txt")).unwrap(),
        b"must survive unchanged"
    );
    close(host);
    println!("COORDINATOR_BAD_RECORD_ACCEPTANCE {}", out.display());
}
