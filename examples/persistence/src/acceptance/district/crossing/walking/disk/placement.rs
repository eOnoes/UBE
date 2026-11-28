//! Real build and removal commands, with a dormant district restored by a fresh process.
use super::*;

mod authored_wall;

fn enable_building(authored: &mut Authored, root: &AssetRoot) {
    authored.game.blueprint = Some(Arc::new(
        load_prefab_blueprint(
            root,
            &ResourceReference {
                path: district::PROP_PATH.into(),
                id: None,
            },
            registry().unwrap(),
        )
        .unwrap(),
    ));
}

fn placed(host: &GameHost) -> Option<EntityRef> {
    let game: LootDoor =
        serde_json::from_slice(&host.snapshot().unwrap().game().unwrap().bytes).unwrap();
    game.placed
}

fn complete_command(host: &mut GameHost, building: bool) {
    press(host, &[InputKey::R]);
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        tick(host);
        if placed(host).is_some() == building {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "placement command did not complete"
        );
    }
    host.wait_ready(Duration::from_secs(15)).unwrap();
}

fn view(host: &mut GameHost) -> Vec<u8> {
    host.capture_view([-2.5, 2.2, 0.5], [-6., 1., 0.5], 320, 240)
        .unwrap()
        .rgba8
}

pub(super) fn write(root: &AssetRoot, out: &Path, mut authored: Authored, probe: &str) {
    // Only initial game content is passed to the reader. Gameplay edits come from the save slot.
    fs::write(
        out.join("placement-world.json"),
        serde_json::to_vec(&authored).unwrap(),
    )
    .unwrap();
    enable_building(&mut authored, root);
    let handle = SaveHandle::new();
    let mut host = authored.host(root, out, handle.clone());
    tick(&mut host);
    host.wait_ready(Duration::from_secs(15)).unwrap();
    press(&mut host, &[InputKey::E]);
    check_loot(&host, &authored.game);
    let empty = view(&mut host);
    complete_command(&mut host, true);
    let barricade = placed(&host).unwrap();
    let entity = barricade.resolved(host.scene()).unwrap();
    let west = authored.files.iter().find(|f| f.grid == [-1, 0]).unwrap();
    let parent = host.scene().parent(entity).unwrap();
    assert_eq!(host.scene().persistent_id(parent), Some(west.root));
    let built = view(&mut host);
    assert!(pixel_difference(&empty, &built) > 1000);
    image::save_buffer(
        out.join("placed-view.png"),
        &built,
        320,
        240,
        image::ColorType::Rgba8,
    )
    .unwrap();
    walk(&mut host, InputKey::D, 360);
    assert!(host.player().position[0] > 10.5 && barricade.resolved(host.scene()).is_none());
    handle.save("build-trip").unwrap();
    tick(&mut host);
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let expected = host.snapshot().unwrap().encode().unwrap();
    fs::write(out.join("placed-save.json"), expected).unwrap();
    finish(host);
    authored_wall::save_removed(&mut authored, root, out);
    let (_, probe) = probe.split_once("::").unwrap(); // libtest omits the crate name.
    restart(out, root, probe);
}

pub(super) fn read() {
    let (out, root) = restart_inputs();
    let mut authored: Authored =
        serde_json::from_slice(&fs::read(out.join("placement-world.json")).unwrap()).unwrap();
    enable_building(&mut authored, &root);
    let handle = SaveHandle::new();
    let mut host = authored.host(&root, &out, handle.clone());
    handle.load("build-trip").unwrap();
    tick(&mut host);
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let expected = fs::read(out.join("placed-save.json")).unwrap();
    assert!(
        host.snapshot().unwrap().encode().unwrap() == expected,
        "save slot changed on process restart"
    );
    let barricade = placed(&host).unwrap();
    assert!(host.player().position[0] > 10.5 && barricade.resolved(host.scene()).is_none());
    walk(&mut host, InputKey::A, 460);
    let stop = host.player().position;
    assert!(
        (-5.5..-4.7).contains(&stop[0]),
        "placed wall did not stop player: {stop:?}"
    );
    let entity = barricade.resolved(host.scene()).unwrap();
    let parent = host.scene().parent(entity).unwrap();
    let west = authored.files.iter().find(|f| f.grid == [-1, 0]).unwrap();
    assert_eq!(host.scene().persistent_id(parent), Some(west.root));
    check_loot(&host, &authored.game);
    let restored = view(&mut host);
    let original = image::open(out.join("placed-view.png"))
        .unwrap()
        .into_rgba8();
    let difference = pixel_difference(&restored, original.as_raw());
    assert_eq!(
        difference, 0,
        "placed structure image changed after restart"
    );
    complete_command(&mut host, false);
    assert!(barricade.resolved(host.scene()).is_none());
    let clear = view(&mut host);
    image::save_buffer(
        out.join("removed-view.png"),
        &clear,
        320,
        240,
        image::ColorType::Rgba8,
    )
    .unwrap();
    let removed_pixels = pixel_difference(&restored, &clear);
    assert!(removed_pixels > 1000);
    walk(&mut host, InputKey::A, 120);
    let through = host.player().position;
    assert!(
        through[0] < -8.,
        "removed wall still has collision: {through:?}"
    );
    walk(&mut host, InputKey::D, 460);
    assert!(host.player().position[0] > 10.5);
    walk(&mut host, InputKey::A, 468);
    assert!(host.player().position[0] < -8.);
    assert!(placed(&host).is_none() && barricade.resolved(host.scene()).is_none());
    check_loot(&host, &authored.game);
    finish(host);
    let restored_passage = authored_wall::restore_removed(&authored, &root, &out);
    fs::write(
        out.join("restart-report.json"),
        serde_json::to_vec_pretty(&json!({
            "passed":true, "pid":std::process::id(), "placed_id":barricade.id(),
            "district_id":west.root, "saved_generation":1, "restored_supplies":9,
            "barricade_stop":stop,"after_removal":through,"restored_pixel_difference":difference,
            "removed_pixels":removed_pixels,"removed_after_reentry":true,
            "authored_wall":restored_passage
        }))
        .unwrap(),
    )
    .unwrap();
}
