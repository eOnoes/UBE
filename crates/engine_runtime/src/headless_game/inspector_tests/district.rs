use super::*;
use engine_assets::{AssetRegistry, AssetRoot, world_catalog::WorldCatalog};
use engine_scene::{
    PersistentId, PrefabDocument, PrefabNode, PrefabNodeData, WorldCell, WorldCellFile,
};
use std::{fs, path::Path};

const CATALOG: &str = "districts/city.world.json";
const PROBE: &str = "UBE_TEST_COLD_DISTRICT_DIR";

fn fixture(out: &Path) -> (PathBuf, Vec<WorldCellFile>) {
    let assets = out.join("assets");
    fs::create_dir_all(assets.join("districts")).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb"),
        assets.join("crate.glb"),
    )
    .unwrap();
    let data = PrefabNodeData {
        model: Some("crate.glb".into()),
        collider: Some(BoxCollider::new([0.5; 3]).unwrap()),
        ..Default::default()
    };
    let prefab = PrefabDocument {
        version: 1,
        id: engine_core::AssetId::random().unwrap(),
        mounts: vec![],
        nodes: vec![PrefabNode {
            key: "crate".into(),
            name: "Crate".into(),
            parent: None,
            data,
        }],
    };
    fs::write(
        assets.join("crate.prefab.json"),
        serde_json::to_vec(&prefab).unwrap(),
    )
    .unwrap();
    fs::write(
        assets.join("crate.prefab.json.meta"),
        serde_json::to_vec(&serde_json::json!({"importer":"prefab","id":prefab.id,"settings":{}}))
            .unwrap(),
    )
    .unwrap();
    let mut scene = Scene::new();
    let mut files = Vec::new();
    for grid in [0, 1] {
        let anchor = scene.spawn(Transform::default().with_translation([grid as f32 * 8., 0., 0.]));
        let prop = scene.spawn(Transform::default().with_translation([0., 2., 0.]));
        scene.set_model(prop, Some(ModelReference::new("crate.glb").unwrap()));
        scene.set_collider(prop, Some(BoxCollider::new([0.5; 3]).unwrap()));
        scene.set_parent(prop, Some(anchor)).unwrap();
        let root = scene.persistent_id(anchor).unwrap();
        let cell = WorldCell {
            grid: [grid, 0],
            root,
            scene: scene.unload_cell(root).unwrap(),
        };
        let (file, bytes) = cell
            .encode_file(format!("districts/row-{grid}.scene.json"))
            .unwrap();
        fs::write(assets.join(&file.path), bytes).unwrap();
        files.push(file);
    }
    let catalog = WorldCatalog {
        version: 1,
        cell_size: 8.,
        load_radius: 0,
        retain_radius: 1,
        files: files.clone(),
    };
    fs::write(
        assets.join(CATALOG),
        serde_json::to_vec_pretty(&catalog).unwrap(),
    )
    .unwrap();
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    engine_assets::create_metadata(&root, &[]).unwrap();
    (assets, files)
}
fn host(path: &Path, grid: i32) -> GameHost {
    let config = AppConfig::new("District authoring check")
        .with_asset_root(path)
        .with_scene(Scene::new())
        .with_world_catalog(CATALOG)
        .with_development_watch(None)
        .with_development_cook_cache(None)
        .without_audio();
    let mut host = GameHost::new(config, [grid as f32 * 8. + 3., 2., 3.]).unwrap();
    pump(&mut host);
    host.app.focused = true;
    host
}
fn pump(host: &mut GameHost) {
    host.wait_ready(Duration::from_secs(20)).unwrap();
    host.tick().unwrap();
    host.wait_ready(Duration::from_secs(20)).unwrap();
}
fn pick(host: &mut GameHost, x: f32) -> Entity {
    host.pick_view([x, 2., 3.5], [x, 2., 0.], [320, 240], [160, 120])
        .unwrap()
        .expect("rendered selectable crate")
}
fn distance_at(host: &GameHost, x: f32) -> f32 {
    host.app
        .physics
        .as_ref()
        .unwrap()
        .queries()
        .raycast([x + 3., 2., 0.], [-1., 0., 0.], 6., Default::default())
        .unwrap()
        .unwrap()
        .distance
}
fn publish(host: &mut GameHost) {
    press(host, &[Key::ControlLeft, Key::ShiftLeft, Key::S]);
}

fn district_cold_reader(root: &Path) {
    let input: (PathBuf, PersistentId, PersistentId, f32) =
        serde_json::from_slice(&fs::read(root.join("expected.json")).unwrap()).unwrap();
    let (source, member, east, west_distance) = input;
    let mut west = host(&source, 0);
    let hit = pick(&mut west, 1.5);
    assert_eq!(west.scene().persistent_id(hit), Some(member));
    assert!(west.scene().prefab_anchor(hit).is_some());
    assert!((distance_at(&west, 0.) - west_distance).abs() < 0.001);
    west.shutdown().unwrap();
    let mut neighbor = host(&source, 1);
    let hit = pick(&mut neighbor, 8.);
    assert_eq!(neighbor.scene().persistent_id(hit), Some(east));
    assert!((distance_at(&neighbor, 8.) - 2.5).abs() < 0.001);
    assert_eq!(neighbor.scene().prefab_assets().count(), 0);
    neighbor.shutdown().unwrap();
}

#[test]
#[ignore = "district inspector publication, locked catalog, packaged and fresh-process reopen"]
fn inspector_publishes_one_district_and_reopens_loose_and_packed_in_new_processes() {
    if let Some(dir) = std::env::var_os(PROBE) {
        district_cold_reader(Path::new(&dir));
        return;
    }
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/phase-8")
        .join(format!(
            "district-{}",
            engine_core::AssetId::random().unwrap()
        ));
    let (assets, files) = fixture(&out);
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    let manifest = assets.join(CATALOG);
    let original = fs::read(&manifest).unwrap();
    let neighbor = fs::read(assets.join(&files[1].path)).unwrap();
    let mut live = host(&assets, 0);
    press(&mut live, &[Key::F3]);
    live.app.debug.viewport = Some([320, 240]);
    live.app
        .on_mouse_button_at(InputMouseButton::Left, true, Some([160., 120.]));
    let (pixel, toggle) = live.app.debug.pending_pick.take().unwrap();
    let target = live
        .pick_view([0., 2., 3.5], [0., 2., 0.], [320, 240], pixel)
        .unwrap()
        .unwrap();
    {
        let app = &mut live.app;
        app.debug.apply_pick(
            app.simulation.as_ref().unwrap().scene(),
            Some(target),
            toggle,
        );
    }
    press(&mut live, &[Key::P]);
    press(&mut live, &[Key::Enter]);
    let deadline = Instant::now() + Duration::from_secs(20);
    while live.app.debug.prefabs_active() {
        live.poll().unwrap();
        assert!(Instant::now() < deadline);
    }
    let placed = live.scene().to_document().unwrap().prefabs[0].root;
    for (key, exists) in [(Key::Z, false), (Key::Y, true)] {
        press(&mut live, &[Key::ControlLeft, key]);
        while live.app.debug.prefabs_active() {
            live.poll().unwrap();
            assert!(Instant::now() < deadline);
        }
        assert_eq!(live.scene().find_persistent(placed).is_some(), exists);
    }
    for _ in 0..15 {
        press(&mut live, &[Key::ArrowRight]);
    }
    let hit = pick(&mut live, 1.5);
    let member = live.scene().persistent_id(hit).unwrap();
    assert!(member.is_prefab());
    let dist = distance_at(&live, 0.);
    assert!((dist - 1.).abs() < 0.001);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&manifest)
            .unwrap();
        publish(&mut live);
        assert_eq!(fs::read(&manifest).unwrap(), original);
        assert_eq!(
            live.scene()
                .saved_world_cells()
                .unwrap()
                .map(|s| serde_json::to_value(s).unwrap())
                .unwrap()["origins"][0]["file"]["path"],
            files[0].path
        );
        drop(held);
    }
    publish(&mut live);
    let current = WorldCatalog::load(&root, CATALOG).unwrap();
    assert_ne!(current.files[0].sha256, files[0].sha256);
    assert_ne!(current.files[0].path, files[0].path);
    assert_eq!(current.files[1], files[1]);
    assert_eq!(
        fs::read(assets.join(&current.files[1].path)).unwrap(),
        neighbor
    );
    assert_eq!(
        current.files[0].ordinary_ids.len(),
        files[0].ordinary_ids.len() + 1
    );
    let committed = fs::read(&manifest).unwrap();
    publish(&mut live);
    assert_eq!(fs::read(&manifest).unwrap(), committed);
    // An unchanged resident evicts to the newly published file and can load it in the same process.
    let sim = live.app.simulation.as_mut().unwrap();
    sim.scene_mut()
        .advance_world_cells([80., 0.], &Default::default())
        .unwrap();
    assert_eq!(
        sim.scene()
            .world_cells()
            .unwrap()
            .pending_file([0, 0])
            .unwrap()
            .path,
        current.files[0].path
    );
    pump(&mut live);
    assert!(live.scene().find_persistent(member).is_some());
    live.shutdown().unwrap();
    let pack = out.join("assets.pak");
    let registry = AssetRegistry::scan(&root).unwrap();
    engine_assets::pack_builder::build_pack(
        &root,
        &registry,
        &out.join("cache"),
        &mut fs::File::create(&pack).unwrap(),
    )
    .unwrap();
    let packed = AssetRoot::discover(Some(&pack)).unwrap();
    engine_assets::pack_builder::check_pack_with_registry(&packed, Default::default()).unwrap();
    for source in [&assets, &pack] {
        if source == &pack {
            fs::rename(&assets, out.join("loose-offline")).unwrap();
        }
        fs::write(
            out.join("expected.json"),
            serde_json::to_vec(&(source, member, files[1].ordinary_ids[1], dist)).unwrap(),
        )
        .unwrap();
        let output=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact","headless_game::inspector_tests::district::inspector_publishes_one_district_and_reopens_loose_and_packed_in_new_processes","--ignored","--nocapture"]).env(PROBE,&out).output().unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    println!("DISTRICT_PUBLISH {}", out.display());
}

#[test]
fn dirty_district_keeps_authored_origin_through_save_and_reentry_and_rejects_conflicts() {
    use engine_assets::world_catalog::publish_selected_district;
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/phase-8")
        .join(format!(
            "district-conflict-{}",
            engine_core::AssetId::random().unwrap()
        ));
    let (assets, files) = fixture(&out);
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    let load = |grid: usize| {
        let catalog = WorldCatalog::load(&root, CATALOG).unwrap();
        let mut scene = Scene::new();
        catalog.install(&mut scene).unwrap();
        let file = &catalog.files[grid];
        let decoded =
            engine_scene::DecodedCellFile::decode(&fs::read(assets.join(&file.path)).unwrap())
                .unwrap();
        scene
            .publish_world_cell_file(
                [grid as f32 * 8., 0.],
                &decoded,
                &Default::default(),
                |_| Ok(()),
            )
            .unwrap();
        scene
    };
    let manifest = assets.join(CATALOG);
    let mut world = load(0);
    let mut stale = load(0);
    let mut neighbor = load(1);
    let id = files[0].ordinary_ids[1];
    let edited = world.find_persistent(id).unwrap();
    world
        .try_set_local_transform(edited, Transform::default().with_translation([1., 2., 0.]))
        .unwrap();
    world
        .advance_world_cells([800., 0.], &Default::default())
        .unwrap();
    let saved = world.saved_world_cells().unwrap().unwrap();
    assert!(world.find_persistent(id).is_none());
    let mut resumed = Scene::from_document(&world.to_document().unwrap()).unwrap();
    resumed.restore_world_cells(saved).unwrap();
    resumed
        .advance_world_cells([0., 0.], &Default::default())
        .unwrap();
    let edited = resumed.find_persistent(id).unwrap();
    assert_eq!(
        resumed.local_transform(edited).unwrap().translation,
        [1., 2., 0.]
    );
    let west = publish_selected_district(&mut resumed, edited, &root, CATALOG).unwrap();
    assert_ne!(west.sha256, files[0].sha256);
    let committed = fs::read(&manifest).unwrap();
    let old = stale.find_persistent(id).unwrap();
    stale
        .try_set_local_transform(old, Transform::default().with_translation([3., 2., 0.]))
        .unwrap();
    assert!(
        publish_selected_district(&mut stale, old, &root, CATALOG)
            .unwrap_err()
            .contains("changed since load")
    );
    assert_eq!(fs::read(&manifest).unwrap(), committed);
    let other = neighbor.find_persistent(files[1].ordinary_ids[1]).unwrap();
    neighbor
        .try_set_local_transform(other, Transform::default().with_translation([2., 2., 0.]))
        .unwrap();
    let east = publish_selected_district(&mut neighbor, other, &root, CATALOG).unwrap();
    let after = WorldCatalog::load(&root, CATALOG).unwrap();
    assert_eq!(after.files, vec![west, east]);
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(assets.join("districts/.ube-world-publish.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert!(
        publish_selected_district(&mut resumed, edited, &root, CATALOG)
            .unwrap_err()
            .contains("busy")
    );
    drop(lock);
    let before = fs::read(&manifest).unwrap();
    resumed.set_model(
        edited,
        Some(ModelReference::new("unregistered.glb").unwrap()),
    );
    assert!(publish_selected_district(&mut resumed, edited, &root, CATALOG).is_err());
    assert_eq!(fs::read(&manifest).unwrap(), before);
    // The checksum still matches, but this member cannot own the whole district.
    let mut malformed = WorldCatalog::load(&root, CATALOG).unwrap();
    malformed.files[1].root = files[1].ordinary_ids[1];
    fs::write(&manifest, serde_json::to_vec(&malformed).unwrap()).unwrap();
    let registry = AssetRegistry::scan(&root).unwrap();
    let mut output = std::io::Cursor::new(Vec::new());
    let error = engine_assets::pack_builder::build_pack(
        &root,
        &registry,
        &out.join("invalid-cache"),
        &mut output,
    )
    .unwrap_err();
    assert!(error.contains("subtree"), "{error}");
}

#[test]
fn new_district_reservations_survive_stale_editors_and_failed_publication() {
    use engine_assets::world_catalog::create_district;
    let out = std::env::temp_dir().join(format!(
        "ube-grid-{}",
        engine_core::AssetId::random().unwrap()
    ));
    let (assets, originals) = fixture(&out);
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    let manifest = assets.join(CATALOG);
    let mut first = Scene::new();
    WorldCatalog::load(&root, CATALOG)
        .unwrap()
        .install(&mut first)
        .unwrap();
    let mut stale = first.clone();
    let west = create_district(&mut first, [-1, 0], &root, CATALOG).unwrap();
    let before = fs::read(&manifest).unwrap();
    let state = serde_json::to_value(stale.to_document().unwrap()).unwrap();
    assert!(
        create_district(&mut stale, [-1, 0], &root, CATALOG)
            .unwrap_err()
            .contains("occupied")
    );
    assert_eq!(fs::read(&manifest).unwrap(), before);
    assert_eq!(
        serde_json::to_value(stale.to_document().unwrap()).unwrap(),
        state
    );
    assert!(!stale.world_cells().unwrap().contains_grid([-1, 0]));
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&manifest)
            .unwrap();
        assert!(create_district(&mut stale, [0, 1], &root, CATALOG).is_err());
        assert_eq!(fs::read(&manifest).unwrap(), before);
        assert_eq!(
            serde_json::to_value(stale.to_document().unwrap()).unwrap(),
            state
        );
        assert!(!stale.world_cells().unwrap().contains_grid([0, 1]));
        drop(held);
    }
    let north = create_district(&mut stale, [0, 1], &root, CATALOG).unwrap();
    assert_ne!(west.root, north.root);
    let catalog = WorldCatalog::load(&root, CATALOG).unwrap();
    assert_eq!(catalog.files, [originals, vec![west, north]].concat());
    fs::remove_dir_all(out).unwrap();
}

#[test]
#[ignore = "create a district through the inspector, then reopen with loose and packed assets"]
fn inspector_creates_new_district_and_reopens_content() {
    const CHILD: &str = "UBE_TEST_CREATED_DISTRICT";
    if let Some(dir) = std::env::var_os(CHILD) {
        let dir = PathBuf::from(dir);
        let (source, anchor, member, neighbor): (
            PathBuf,
            PersistentId,
            PersistentId,
            PersistentId,
        ) = serde_json::from_slice(&fs::read(dir.join("created.json")).unwrap()).unwrap();
        let mut live = host(&source, -1);
        let anchor = live.scene().find_persistent(anchor).unwrap();
        assert_eq!(
            live.scene().local_transform(anchor).unwrap().translation,
            [-4., 0., 4.]
        );
        let hit = live
            .pick_view([-3., 0., 7.5], [-3., 0., 4.], [320, 240], [160, 120])
            .unwrap()
            .unwrap();
        assert_eq!(live.scene().persistent_id(hit), Some(member));
        let hit = live
            .app
            .physics
            .as_ref()
            .unwrap()
            .queries()
            .raycast([-1., 0., 4.], [-1., 0., 0.], 4., Default::default())
            .unwrap()
            .unwrap();
        assert!((hit.distance - 1.5).abs() < 0.001);
        live.shutdown().unwrap();
        let mut other = host(&source, 0);
        let hit = pick(&mut other, 0.);
        assert_eq!(other.scene().persistent_id(hit), Some(neighbor));
        other.shutdown().unwrap();
        return;
    }
    let out = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/phase-8")
        .join(format!(
            "created-district-{}",
            engine_core::AssetId::random().unwrap()
        ));
    let (assets, originals) = fixture(&out);
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    let manifest = assets.join(CATALOG);
    let before = fs::read(&manifest).unwrap();
    let mut live = host(&assets, -1);
    press(&mut live, &[Key::F3]);
    let open = [Key::ControlLeft, Key::ShiftLeft, Key::N];
    press(&mut live, &open);
    assert!(live.app.debug.choosing_district());
    press(&mut live, &[Key::Escape]);
    assert!(!live.app.debug.choosing_district());
    assert_eq!(fs::read(&manifest).unwrap(), before);
    press(&mut live, &open);
    press(&mut live, &[Key::ArrowRight]);
    press(&mut live, &[Key::Enter]);
    assert!(live.app.debug.choosing_district());
    assert_eq!(fs::read(&manifest).unwrap(), before);
    press(&mut live, &[Key::ArrowLeft]);
    press(&mut live, &[Key::Enter]);
    assert!(!live.app.debug.choosing_district());
    let empty = WorldCatalog::load(&root, CATALOG)
        .unwrap()
        .files
        .pop()
        .unwrap();
    assert_eq!(empty.grid, [-1, 0]);
    assert_eq!(
        live.scene()
            .persistent_id(live.app.debug.district_selection(live.scene()).unwrap()),
        Some(empty.root)
    );
    press(&mut live, &[Key::P]);
    press(&mut live, &[Key::Enter]);
    let deadline = Instant::now() + Duration::from_secs(20);
    for after in [None, Some((Key::Z, false)), Some((Key::Y, true))] {
        if let Some((key, _)) = after {
            press(&mut live, &[Key::ControlLeft, key]);
        }
        while live.app.debug.prefabs_active() {
            live.poll().unwrap();
            assert!(Instant::now() < deadline);
        }
        assert_eq!(
            live.scene().to_document().unwrap().prefabs.len(),
            usize::from(after.is_none_or(|(_, exists)| exists))
        );
    }
    for _ in 0..10 {
        press(&mut live, &[Key::ArrowRight]);
    }
    let hit = live
        .pick_view([-3., 0., 7.5], [-3., 0., 4.], [320, 240], [160, 120])
        .unwrap()
        .unwrap();
    let member = live.scene().persistent_id(hit).unwrap();
    assert!(member.is_prefab());
    publish(&mut live);
    let catalog = WorldCatalog::load(&root, CATALOG).unwrap();
    assert_eq!(catalog.files[..2], originals);
    assert_eq!(catalog.files[2].root, empty.root);
    assert_ne!(catalog.files[2].sha256, empty.sha256);
    live.shutdown().unwrap();
    let pack = out.join("assets.pak");
    let registry = AssetRegistry::scan(&root).unwrap();
    engine_assets::pack_builder::build_pack(
        &root,
        &registry,
        &out.join("cache"),
        &mut fs::File::create(&pack).unwrap(),
    )
    .unwrap();
    let packed = AssetRoot::discover(Some(&pack)).unwrap();
    engine_assets::pack_builder::check_pack_with_registry(&packed, Default::default()).unwrap();
    for source in [&assets, &pack] {
        if source == &pack {
            fs::rename(&assets, out.join("loose-offline")).unwrap();
        }
        fs::write(
            out.join("created.json"),
            serde_json::to_vec(&(source, empty.root, member, originals[0].ordinary_ids[1]))
                .unwrap(),
        )
        .unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                concat!(
                    module_path!(),
                    "::inspector_creates_new_district_and_reopens_content"
                )
                .split_once("::")
                .unwrap()
                .1,
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD, &out)
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    println!("DISTRICT_CREATE {}", out.display());
}
