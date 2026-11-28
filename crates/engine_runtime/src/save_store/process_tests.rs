//! Actual child-process probe driven by tools/save_torture.py. No window/device/profile access.
use super::*;
use crate::{
    save_format::{GameIdentity, GameSaveCodec},
    save_fs::NativeSaveFs,
};
use engine_scene::{Component, ComponentRegistry, EntityRef, PersistentId, Scene, Transform};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Container {
    target: EntityRef,
    items: u64,
}
impl Component for Container {
    const TYPE_NAME: &'static str = "save.probe.container.v1";
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProbeGame {
    generation: u8,
    target: EntityRef,
    padding: Vec<u8>,
}
impl crate::GamePlugin for ProbeGame {
    fn save_state(&self) -> Result<crate::save_runtime::GameSaveState, String> {
        Ok(crate::save_runtime::GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(self).map_err(|e| e.to_string())?,
        })
    }
}
struct ProbeFactory;
impl crate::save_runtime::GameSaveFactory for ProbeFactory {
    fn prepare(
        &self,
        state: &crate::save_runtime::GameSaveState,
        scene: &Scene,
        _: &crate::save_runtime::SessionState,
    ) -> Result<Box<dyn crate::GamePlugin>, String> {
        if state.version != 1 {
            return Err("unsupported probe game state".into());
        }
        let game: ProbeGame = serde_json::from_slice(&state.bytes).map_err(|e| e.to_string())?;
        if !(1..=4).contains(&game.generation) || game.target.resolved(scene).is_none() {
            return Err("invalid probe game state".into());
        }
        Ok(Box::new(game))
    }
}
fn registry() -> Arc<ComponentRegistry> {
    let mut registry = ComponentRegistry::new();
    registry
        .register_serde::<Container>(Default::default(), |v| {
            if v.items > 4 {
                Err("probe item limit".into())
            } else {
                Ok(())
            }
        })
        .unwrap();
    Arc::new(registry)
}
fn payload(value: u8) -> Vec<u8> {
    let mut scene = Scene::with_component_registry(registry());
    let owner = scene.spawn(Transform {
        translation: [f32::from(value), 0.0, 0.0],
        ..Default::default()
    });
    let target = scene.spawn(Transform::default());
    scene.set_parent(target, Some(owner)).unwrap();
    scene
        .insert_component(
            owner,
            Container {
                target: scene.entity_ref(target).unwrap(),
                items: u64::from(value),
            },
        )
        .unwrap();
    let session = crate::save_runtime::SessionState {
        physics_events: Default::default(),
        player_actor: None,
        seed: 0x1234567800000000 + u64::from(value),
        completed_tick: u64::from(value) * 60,
        rng_version: crate::SimulationTick::ALGORITHM_VERSION,
        fixed_step_nanos: crate::simulation::SIMULATION_STEP.as_nanos() as u64,
        character: Default::default(),
        camera: Default::default(),
        motor: engine_physics::CharacterState {
            position: [f32::from(value), 4., 2.],
            stance: engine_physics::PlayerStance::Crouching,
            vertical_velocity: -2.,
            grounded: false,
        },
        view: crate::save_runtime::ViewState {
            yaw: 0.2,
            pitch: -0.3,
            mode: crate::CameraMode::ThirdPerson,
            sprint_energy: f32::from(value) + 30.,
            sprinting: false,
        },
    };
    let game = ProbeGame {
        generation: value,
        target: scene.entity_ref(target).unwrap(),
        padding: vec![value; 70000],
    };
    crate::save_runtime::SaveSnapshot::capture(&scene, session, Some(&game))
        .unwrap()
        .encode()
        .unwrap()
}
fn validate_payload(codec: &GameSaveCodec, record: &StoredRecord) -> u64 {
    let (header, saved) =
        crate::save_runtime::SaveSnapshot::decode_record(codec, &record.bytes).unwrap();
    let value = header.generation;
    assert!((1..=4).contains(&value));
    assert_eq!(header.game_version, "probe-1");
    assert_eq!(header.unix_millis, value * 1000);
    assert_eq!(header.playtime_millis, value * 1000);
    assert_eq!(saved.session().completed_tick, value * 60);
    assert_eq!(saved.session().seed, 0x1234567800000000 + value);
    let scene = Scene::from_document_with_registry(saved.scene(), registry()).unwrap();
    assert_eq!(scene.entities().len(), 2);
    assert_eq!(scene.identity_state().next_ordinary, 3);
    let owner = scene
        .find_persistent(PersistentId::new(1).unwrap())
        .unwrap();
    let target = scene
        .find_persistent(PersistentId::new(2).unwrap())
        .unwrap();
    assert_eq!(scene.parent(target), Some(owner));
    assert_eq!(
        scene.local_transform(owner).unwrap().translation[0],
        value as f32
    );
    let container = scene.component::<Container>(owner).unwrap();
    assert_eq!(container.items, value);
    assert_eq!(container.target.resolved(&scene), Some(target));
    let expected = saved.session().clone();
    let ready = saved
        .prepare(
            registry(),
            &engine_scene::PrefabLibrary::new(registry()),
            Some(&ProbeFactory),
        )
        .unwrap();
    assert_eq!(ready.session().unwrap(), expected);
    assert_eq!(ready.player().position, [value as f32, 4., 2.]);
    assert_eq!(
        ready.player().stance,
        engine_physics::PlayerStance::Crouching
    );
    assert_eq!(ready.player().sprint_energy, value as f32 + 30.);
    let state = ready.game().unwrap().save_state().unwrap();
    let game: ProbeGame = serde_json::from_slice(&state.bytes).unwrap();
    assert_eq!(u64::from(game.generation), value);
    assert_eq!(game.padding, vec![value as u8; 70000]);
    assert!(game.target.resolved(ready.scene()).is_some());
    value
}
#[derive(Default)]
struct Steps {
    index: usize,
    gate: usize,
}
#[derive(Clone)]
struct Observer(Arc<Mutex<Steps>>);
impl Observer {
    fn hit(&self, label: &str, phase: &str) {
        let (index, gate) = {
            let mut state = self.0.lock().unwrap();
            state.index += 1;
            (state.index, state.gate)
        };
        println!(
            "SAVE_IO {}",
            serde_json::json!({"index":index,"label":label,"phase":phase})
        );
        io::stdout().flush().unwrap();
        if gate == index {
            println!("SAVE_GATE {index}");
            io::stdout().flush().unwrap();
            let _ = io::stdin().read(&mut [0]);
            panic!("kill gate resumed unexpectedly");
        }
    }
    fn around<T>(&self, label: &str, operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        self.hit(label, "before");
        let result = operation();
        self.hit(label, "after");
        result
    }
}
fn role(file: &SaveFile) -> &'static str {
    match file.as_str().rsplit('.').next().unwrap() {
        "save" | "primary" => "primary",
        "bak1" | "backup1" => "backup1",
        "bak2" | "backup2" => "backup2",
        "lock" => "lock",
        _ => panic!("unrecognized protocol file"),
    }
}
struct ObservedFs {
    inner: NativeSaveFs,
    observer: Observer,
}
struct ObservedFile {
    inner: fs::File,
    observer: Observer,
    role: &'static str,
}
impl Read for ObservedFile {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.observer
            .around(&format!("read:{}", self.role), || self.inner.read(bytes))
    }
}
impl Write for ObservedFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.observer
            .around(&format!("write:{}", self.role), || self.inner.write(bytes))
    }
    fn flush(&mut self) -> io::Result<()> {
        self.observer
            .around(&format!("flush:{}", self.role), || self.inner.flush())
    }
}
impl ObservedFs {
    fn wrap(&self, inner: fs::File, role: &'static str) -> ObservedFile {
        ObservedFile {
            inner,
            observer: self.observer.clone(),
            role,
        }
    }
}
impl SaveFs for ObservedFs {
    type File = ObservedFile;
    type Lock = fs::File;
    fn lock(&self, file: &SaveFile, shared: bool) -> io::Result<Self::Lock> {
        self.observer
            .around("lock", || self.inner.lock(file, shared))
    }
    fn open_read(&self, file: &SaveFile, limit: usize) -> io::Result<Option<Self::File>> {
        self.observer.around(&format!("open:{}", role(file)), || {
            self.inner
                .open_read(file, limit)
                .map(|v| v.map(|v| self.wrap(v, role(file))))
        })
    }
    fn create_new(&self, file: &SaveFile) -> io::Result<Self::File> {
        self.observer.around(&format!("create:{}", role(file)), || {
            self.inner
                .create_new(file)
                .map(|v| self.wrap(v, role(file)))
        })
    }
    fn sync(&self, file: &Self::File) -> io::Result<()> {
        self.observer.around(&format!("sync:{}", file.role), || {
            self.inner.sync(&file.inner)
        })
    }
    fn close(&self, file: Self::File) -> io::Result<()> {
        self.observer.around(&format!("close:{}", file.role), || {
            self.inner.close(file.inner)
        })
    }
    fn replace(&self, from: &SaveFile, to: &SaveFile) -> io::Result<()> {
        self.observer.around(&format!("replace:{}", role(to)), || {
            self.inner.replace(from, to)
        })
    }
    fn remove(&self, file: &SaveFile) -> io::Result<()> {
        self.observer.around(&format!("remove:{}", role(file)), || {
            self.inner.remove(file)
        })
    }
}
#[test]
#[ignore = "actual process probe; run tools/save_torture.py"]
fn native_save_process_probe() {
    let root =
        PathBuf::from(std::env::var_os("UBE_SAVE_PROBE_ROOT").expect("isolated root required"));
    let allowed = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/phase-4")
        .canonicalize()
        .unwrap();
    let fs = NativeSaveFs::new(root).unwrap();
    let relative = fs
        .root()
        .strip_prefix(&allowed)
        .expect("probe must stay inside phase-4 artifacts");
    assert!(relative.components().count() >= 2);
    assert!(
        relative
            .components()
            .next()
            .unwrap()
            .as_os_str()
            .to_string_lossy()
            .starts_with("save-torture-")
    );
    let codec = GameSaveCodec::new(GameIdentity::new("tests", "process-survival").unwrap());
    let slot = SlotName::new("slot").unwrap();
    let mode = std::env::var("UBE_SAVE_PROBE_MODE").unwrap();
    match mode.as_str() {
        "seed" => {
            let store = AtomicStore::new(fs, codec.clone());
            for value in 1..=3 {
                let bytes = payload(value);
                let receipt = store
                    .commit(&slot, |n| {
                        crate::save_runtime::SaveSnapshot::decode(&bytes)
                            .unwrap()
                            .encode_record(&codec, n, "probe-1", n * 1000)
                            .map_err(|e| e.to_string())
                    })
                    .unwrap();
                assert_eq!(receipt.generation, u64::from(value));
            }
            println!("SAVE_SEEDED");
        }
        "write" => {
            let gate = std::env::var("UBE_SAVE_PROBE_GATE")
                .unwrap()
                .parse()
                .unwrap();
            let store = AtomicStore::new(
                ObservedFs {
                    inner: fs,
                    observer: Observer(Arc::new(Mutex::new(Steps {
                        gate,
                        ..Default::default()
                    }))),
                },
                codec.clone(),
            );
            let bytes = payload(4);
            let receipt = store
                .commit(&slot, |n| {
                    crate::save_runtime::SaveSnapshot::decode(&bytes)
                        .unwrap()
                        .encode_record(&codec, n, "probe-1", n * 1000)
                        .map_err(|e| e.to_string())
                })
                .unwrap();
            assert_eq!(receipt.generation, 4);
            assert!(receipt.cleanup_warnings.is_empty());
            println!("SAVE_WRITTEN");
        }
        "read" => {
            let store = AtomicStore::new(fs, codec.clone());
            let set = store.recover(&slot).unwrap();
            assert!(set.issues.is_empty(), "{:?}", set.issues);
            assert_eq!(set.candidates.len(), 3);
            let generations: Vec<_> = set
                .candidates
                .iter()
                .map(|r| validate_payload(&codec, r))
                .collect();
            println!(
                "SAVE_RECOVERED {}",
                serde_json::json!({"generations": generations, "source":format!("{:?}",set.candidates[0].source)})
            );
        }
        "blocked" => {
            let store = AtomicStore::new(fs, codec);
            assert!(matches!(
                store.recover(&slot),
                Err(StoreError::Io {
                    operation: "reader lock",
                    ..
                })
            ));
            println!("SAVE_LOCK_BLOCKED");
        }
        _ => panic!("unknown probe mode"),
    }
}
