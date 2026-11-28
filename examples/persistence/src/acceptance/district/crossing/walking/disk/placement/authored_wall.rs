//! A wall present in the shipped cell stays removed after eviction and a cold save load.
use super::*;

const SLOT: &str = "removed-authored-wall";

fn east_is_resident(authored: &Authored, host: &GameHost) -> bool {
    let east = authored
        .files
        .iter()
        .find(|file| file.grid == [0, 0])
        .unwrap();
    host.scene().find_persistent(east.root).is_some()
}

fn travel(host: &mut GameHost, key: InputKey, steps: usize) -> f32 {
    host.key(key, true).unwrap();
    for _ in 0..steps {
        tick(host);
    }
    host.key(key, false).unwrap();
    host.player().position[0]
}

pub(super) fn save_removed(authored: &mut Authored, root: &AssetRoot, out: &Path) {
    // Supply an original cell entity to the same game-owned removal command used for built props.
    authored.game.placed = Some(authored.wall.clone());
    let save = SaveHandle::new();
    let mut host = authored.host(root, out, save.clone());
    tick(&mut host);
    host.wait_ready(Duration::from_secs(15)).unwrap();
    press(&mut host, &[InputKey::E]);
    check_loot(&host, &authored.game);

    let blocked_x = travel(&mut host, InputKey::D, 360);
    assert!(
        (10.5..11.8).contains(&blocked_x),
        "intact wall stop: {blocked_x}"
    );
    assert!(east_is_resident(authored, &host) && authored.wall.resolved(host.scene()).is_some());
    complete_command(&mut host, false);
    assert!(authored.wall.resolved(host.scene()).is_none());
    let cleared_x = travel(&mut host, InputKey::D, 60);
    assert!(cleared_x > blocked_x + 1.5 && east_is_resident(authored, &host));

    let west_x = travel(&mut host, InputKey::A, 560);
    assert!(west_x < -8. && !east_is_resident(authored, &host));
    check_loot(&host, &authored.game);
    save.save(SLOT).unwrap();
    tick(&mut host);
    assert!(matches!(
        event(&mut host, &save).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    fs::write(
        out.join("removed-wall-save.json"),
        host.snapshot().unwrap().encode().unwrap(),
    )
    .unwrap();
    fs::write(
        out.join("intact-wall-stop.json"),
        serde_json::to_vec(&blocked_x).unwrap(),
    )
    .unwrap();
    finish(host);
}

pub(super) fn restore_removed(
    authored: &Authored,
    root: &AssetRoot,
    out: &Path,
) -> serde_json::Value {
    let save = SaveHandle::new();
    let mut host = authored.host(root, out, save.clone());
    save.load(SLOT).unwrap();
    tick(&mut host);
    assert!(matches!(
        event(&mut host, &save).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let expected = fs::read(out.join("removed-wall-save.json")).unwrap();
    assert!(host.snapshot().unwrap().encode().unwrap() == expected);
    assert!(host.player().position[0] < -8. && !east_is_resident(authored, &host));
    check_loot(&host, &authored.game);
    let blocked_x: f32 =
        serde_json::from_slice(&fs::read(out.join("intact-wall-stop.json")).unwrap()).unwrap();

    // Check while the source cell is resident. A missing reference in an unloaded cell proves nothing.
    host.key(InputKey::D, true).unwrap();
    for _ in 0..900 {
        tick(&mut host);
        if host.player().position[0] > blocked_x + 1.5 {
            break;
        }
    }
    host.key(InputKey::D, false).unwrap();
    let restored_x = host.player().position[0];
    assert!(restored_x > blocked_x + 1.5 && east_is_resident(authored, &host));
    assert!(authored.wall.resolved(host.scene()).is_none());
    finish(host);
    json!({"id": authored.wall.id(), "intact_stop_x": blocked_x, "restored_passage_x": restored_x,
           "saved_while_unloaded": true, "absent_in_reloaded_cell": true})
}
