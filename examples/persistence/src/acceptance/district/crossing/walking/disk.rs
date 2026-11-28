use super::*;

mod placement;
#[cfg(feature = "asset-tools")]
mod survival;

#[derive(Serialize, Deserialize)]
struct Authored {
    base: SceneDocument,
    files: Vec<WorldCellFile>,
    game: LootDoor,
    wall: EntityRef,
}

fn author(root: &AssetRoot, out: &Path) -> Authored {
    let (scene, cells, game, wall) = authored_cells(root);
    let mut manifest = Vec::new();
    for cell in cells {
        let name = if cell.grid[0] < 0 { "west" } else { "east" };
        let (file, bytes) = cell.encode_file(format!("{name}.scene.json")).unwrap();
        fs::write(root.path().join(&file.path), bytes).unwrap();
        let id = if name == "west" {
            "00000000000000000000000000000861"
        } else {
            "00000000000000000000000000000862"
        };
        let mut meta: serde_json::Value = serde_json::from_slice(
            &fs::read(
                workspace()
                    .join("assets")
                    .join("scenes/orbit.scene.json.meta"),
            )
            .unwrap(),
        )
        .unwrap();
        meta["id"] = json!(id);
        fs::write(
            root.path().join(format!("{}.meta", file.path)),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
        manifest.push(file);
    }
    let path = out.join("world.manifest.json");
    fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    Authored {
        base: scene.to_document().unwrap(),
        files: serde_json::from_slice(&fs::read(path).unwrap()).unwrap(),
        game,
        wall,
    }
}
impl Authored {
    fn config(&self, root: &AssetRoot, out: &Path, handle: SaveHandle) -> AppConfig {
        let mut scene =
            Scene::from_document_with_registry(&self.base, registry().unwrap()).unwrap();
        scene
            .configure_world_cell_files(self.files.clone(), 8., 0, 1)
            .unwrap();
        scene_config(root, out, handle, scene, &self.game)
    }
    fn host(&self, root: &AssetRoot, out: &Path, handle: SaveHandle) -> GameHost {
        let cfg = self.config(root, out, handle);
        let mut host = GameHost::new(cfg, [-4., 1., 0.5]).unwrap();
        host.set_look(0., 0.).unwrap();
        host
    }
}
fn json_snapshot(host: &GameHost) -> serde_json::Value {
    serde_json::from_slice(&host.snapshot().unwrap().encode().unwrap()).unwrap()
}

fn cross(root: &AssetRoot, out: &Path, authored: &Authored, late_east: Option<Vec<u8>>) {
    let handle = SaveHandle::new();
    let mut host = authored.host(root, out, handle.clone());
    assert_eq!(
        json_snapshot(&host)["world_cells"]["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    tick(&mut host);
    host.wait_ready(Duration::from_secs(15)).unwrap();
    assert!(
        authored.game.door.resolved(host.scene()).is_some()
            && authored.wall.resolved(host.scene()).is_none()
    );
    if let Some(bytes) = late_east {
        assert!(!root.path().join("east.scene.json").exists());
        fs::write(root.path().join("east.scene.json"), bytes).unwrap();
    }
    press(&mut host, &[InputKey::E]);
    check_loot(&host, &authored.game);
    let mut frames = walk(&mut host, InputKey::D, 360);
    assert!((10.5..11.8).contains(&host.player().position[0]));
    assert!(
        authored.wall.resolved(host.scene()).is_some()
            && authored.game.door.resolved(host.scene()).is_none()
    );
    handle.save("disk-trip").unwrap();
    tick(&mut host);
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let saved = host.snapshot().unwrap().encode().unwrap();
    let snap = json_snapshot(&host);
    assert_eq!(snap["version"], 5);
    assert_eq!(snap["world_cells"]["dormant"][0]["grid"], json!([-1, 0]));
    assert_eq!(
        snap["world_cells"]["origins"][0]["file"]["grid"],
        json!([0, 0])
    );
    fs::write(out.join("disk-save.json"), &saved).unwrap();
    finish(host);
    let reader = SaveHandle::new();
    let mut host = authored.host(root, out, reader.clone());
    reader.load("disk-trip").unwrap();
    tick(&mut host);
    assert!(matches!(
        event(&mut host, &reader).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    assert!(host.snapshot().unwrap().encode().unwrap() == saved);
    frames.extend(walk(&mut host, InputKey::A, 468));
    assert!(host.player().position[0] < -8.);
    check_loot(&host, &authored.game);
    let final_state = json_snapshot(&host);
    let files = final_state["world_cells"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["grid"], json!([0, 0]));
    assert!(
        final_state["world_cells"]["dormant"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(authored.wall.resolved(host.scene()).is_none());
    frames.extend(walk(&mut host, InputKey::D, 460));
    assert!((10.5..11.8).contains(&host.player().position[0]));
    assert!(authored.wall.resolved(host.scene()).is_some());
    fs::write(
        out.join("disk-frames.json"),
        serde_json::to_vec(&frames).unwrap(),
    )
    .unwrap();
    fs::write(
        out.join("clean-east-evicted.json"),
        serde_json::to_vec_pretty(&final_state["world_cells"]).unwrap(),
    )
    .unwrap();
    finish(host);
    println!("DISK_CROSSING {}", out.display());
}

#[test]
#[ignore = "on-demand scene files, background IO, walking, clean eviction and save-slot restoration"]
fn loose_district_file_crossing() {
    if std::env::var_os("UBE_DISTRICT_RESTART_OUT").is_some() {
        placement::read();
        return;
    }
    let out = output();
    let root = source_with_prop(&out);
    let authored = author(&root, &out);
    let east = root.path().join("east.scene.json");
    let bytes = fs::read(&east).unwrap();
    fs::remove_file(&east).unwrap();
    // The neighboring file is unavailable during startup and the first west tick.
    let meta = root.path().join("east.scene.json.meta");
    fs::rename(&meta, out.join("east-meta-held")).unwrap();
    cross(&root, &out, &authored, Some(bytes));
    placement::write(
        &root,
        &out,
        authored,
        concat!(module_path!(), "::loose_district_file_crossing"),
    );
}

#[cfg(feature = "asset-tools")]
#[test]
#[ignore = "stream a packaged pair of district scenes after removing the loose root"]
fn packed_district_file_crossing() {
    if std::env::var_os("UBE_DISTRICT_RESTART_OUT").is_some() {
        placement::read();
        return;
    }
    let out = output();
    let root = source_with_prop(&out);
    let authored = author(&root, &out);
    let pack = out.join("districts.pak");
    let mut file = fs::File::create_new(&pack).unwrap();
    asset_tools::build_pack_with_registry(
        &root,
        &AssetRegistry::scan(&root).unwrap(),
        &out.join("cook"),
        &Default::default(),
        registry().unwrap(),
        &mut file,
    )
    .unwrap();
    drop(file);
    drop(root);
    fs::rename(out.join("source"), out.join("source-offline")).unwrap();
    let root = AssetRoot::discover(Some(&pack)).unwrap();
    cross(&root, &out, &authored, None);
    placement::write(
        &root,
        &out,
        authored,
        concat!(module_path!(), "::packed_district_file_crossing"),
    );
}

#[test]
#[ignore = "wrong district bytes preserve the neighboring world and a later approach reloads the repaired file"]
fn repaired_district_file_crossing() {
    let out = output();
    let root = source_with_prop(&out);
    let authored = author(&root, &out);
    let east = root.path().join("east.scene.json");
    let original = fs::read(&east).unwrap();
    let mut changed = original.clone();
    changed.push(b' '); // Still valid JSON, but a different authored version.
    fs::write(&east, changed).unwrap();
    let mut host = authored.host(&root, &out, SaveHandle::new());
    tick(&mut host);
    host.wait_ready(Duration::from_secs(15)).unwrap();
    let west = authored.game.door.resolved(host.scene()).unwrap();
    press(&mut host, &[InputKey::E]);
    walk(&mut host, InputKey::D, 112);
    assert!(host.player().position[0] > 0.);
    assert!(authored.wall.resolved(host.scene()).is_none());
    assert_eq!(authored.game.door.resolved(host.scene()), Some(west));
    check_loot(&host, &authored.game);
    walk(&mut host, InputKey::A, 70);
    assert!(host.player().position[0] < 0.);
    fs::write(&east, original).unwrap();
    walk(&mut host, InputKey::D, 140);
    assert!(host.player().position[0] > 0.);
    assert!(authored.wall.resolved(host.scene()).is_some());
    check_loot(&host, &authored.game);
    finish(host);
    println!("REPAIRED_CROSSING {}", out.display());
}
