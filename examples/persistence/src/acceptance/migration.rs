use super::*;
use serde_json::{Value, json};

fn bytes(host: &GameHost) -> Vec<u8> {
    host.snapshot().unwrap().encode().unwrap()
}
fn finish(host: GameHost) {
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
fn normalized(raw: &[u8]) -> Value {
    let mut snapshot: Value = serde_json::from_slice(raw).unwrap();
    let saved: GameSaveState = serde_json::from_value(snapshot["game"].clone()).unwrap();
    let mut game: Value = serde_json::from_slice(&saved.bytes).unwrap();
    match saved.version {
        1 => {
            assert!(game.get("inventory").is_none());
        }
        2 => {
            assert!(game.get("carried").is_none());
            let inventory = game.as_object_mut().unwrap().remove("inventory").unwrap();
            assert_eq!(inventory.as_object().unwrap().len(), 1);
            game["carried"] = inventory["carried_supplies"].clone();
        }
        _ => panic!("unexpected successful schema"),
    }
    snapshot["game"] = game;
    snapshot
}

#[test]
#[ignore = "explicit legacy/current game-schema conversion through actual coordinator/physics/GPU"]
fn older_game_schema_migrates_resaves_and_cold_loads_with_atomic_failure_controls() {
    let out = output();
    let root = source(&out);
    let handle = SaveHandle::new();
    let mut legacy =
        GameHost::new(configuration(&root, &out, handle.clone()), [-4., 1., -4.9]).unwrap();
    legacy.wait_ready(Duration::from_secs(30)).unwrap();
    press(&mut legacy, &[InputKey::E, InputKey::R, InputKey::D]);
    press(&mut legacy, &[InputKey::V]);
    handle.save("old").unwrap();
    legacy.tick().unwrap();
    assert!(matches!(
        event(&mut legacy, &handle).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let old = bytes(&legacy);
    let old_value = normalized(&old);
    assert_eq!(old_value["game"]["carried"], 1);
    assert_eq!(old_value["game"]["open"], true);
    let old_player = legacy.player();
    let old_frame = frame(&mut legacy, &out, "legacy");
    let old_view = legacy.capture(192, 128).unwrap().rgba8;
    fs::write(out.join("legacy-snapshot.json"), &old).unwrap();
    finish(legacy);

    let handle = SaveHandle::new();
    let mut current = GameHost::new(
        configuration_schema(&root, &out, handle.clone(), true),
        [0., 1., 2.],
    )
    .unwrap();
    current.wait_ready(Duration::from_secs(30)).unwrap();
    let fresh = bytes(&current);
    assert_ne!(normalized(&fresh), old_value);
    handle.load("old").unwrap();
    current.tick().unwrap();
    let loaded = event(&mut current, &handle);
    assert!(
        matches!(loaded.result, Ok(SaveOutcome::Loaded { generation: 1, .. })),
        "{loaded:?}"
    );
    let migrated = bytes(&current);
    assert_eq!(normalized(&migrated), old_value);
    assert_eq!(current.snapshot().unwrap().game().unwrap().version, 2);
    assert_eq!(current.player(), old_player);
    assert_eq!(frame(&mut current, &out, "migrated"), old_frame);
    assert_eq!(current.capture(192, 128).unwrap().rgba8, old_view);
    fs::write(out.join("migrated-snapshot.json"), &migrated).unwrap();
    handle.save("old").unwrap();
    current.tick().unwrap();
    assert!(matches!(
        event(&mut current, &handle).result,
        Ok(SaveOutcome::Saved { generation: 2, .. })
    ));
    let codec =
        GameSaveCodec::new(save_format::GameIdentity::new("tests", "public-persistence").unwrap());
    let saves = out.join("data/tests/public-persistence/saves");
    let resaved = bytes(&current);
    let resaved_value = normalized(&resaved);
    assert_eq!(resaved_value["scene"], old_value["scene"]);
    let mut advanced_game = old_value["game"].clone();
    advanced_game["ticks"] = json!(old_value["game"]["ticks"].as_u64().unwrap() + 1);
    assert_eq!(resaved_value["game"], advanced_game);
    assert_eq!(
        current.session().unwrap().completed_tick,
        old_value["session"]["completed_tick"].as_u64().unwrap() + 1
    );
    let resaved_player = current.player();
    let resaved_frame = frame(&mut current, &out, "resaved");
    let resaved_view = current.capture(192, 128).unwrap().rgba8;
    assert_eq!(resaved_frame, old_frame);
    fs::write(out.join("resaved-snapshot.json"), &resaved).unwrap();
    let primary = fs::read(saves.join("old.save")).unwrap();
    let (header, payload) = codec.decode(&primary).unwrap();
    assert_eq!(header.generation, 2);
    assert_eq!(payload, resaved);
    let backup = fs::read(saves.join("old.bak1")).unwrap();
    let (_, payload) = codec.decode(&backup).unwrap();
    assert_eq!(payload, old);
    let second_backup = fs::read(saves.join("old.bak2")).unwrap();
    let (_, payload) = codec.decode(&second_backup).unwrap();
    assert_eq!(payload, old);
    let base_header = header.clone();
    finish(current);

    let handle = SaveHandle::new();
    let mut current = GameHost::new(
        configuration_schema(&root, &out, handle.clone(), true),
        [0., 1., 2.],
    )
    .unwrap();
    current.wait_ready(Duration::from_secs(30)).unwrap();
    handle.load("old").unwrap();
    current.tick().unwrap();
    assert!(matches!(
        event(&mut current, &handle).result,
        Ok(SaveOutcome::Loaded { generation: 2, .. })
    ));
    assert_eq!(bytes(&current), resaved);
    assert_eq!(current.player(), resaved_player);
    assert_eq!(frame(&mut current, &out, "cold-current"), resaved_frame);
    assert_eq!(current.capture(192, 128).unwrap().rgba8, resaved_view);
    fs::write(out.join("cold-current-snapshot.json"), bytes(&current)).unwrap();
    let mut rejected = Vec::new();
    for (name, version, game) in [
        (
            "legacy-malformed",
            1,
            json!({"buildings":old_value["game"]["buildings"],
            "containers":old_value["game"]["containers"],"open":true,
            "ticks":resaved_value["game"]["ticks"]}),
        ),
        (
            "legacy-invalid",
            1,
            json!({"buildings": old_value["game"]["buildings"],
            "containers":old_value["game"]["containers"],"open":true,"carried":99,
            "ticks":resaved_value["game"]["ticks"]}),
        ),
        (
            "current-invalid",
            2,
            json!({"buildings": old_value["game"]["buildings"],
            "containers":old_value["game"]["containers"],"open":true,
            "inventory":{"carried_supplies":99},"ticks":resaved_value["game"]["ticks"]}),
        ),
        ("future", 99, json!({"inventory":{"carried_supplies":1}})),
    ] {
        let mut candidate: Value = serde_json::from_slice(&resaved).unwrap();
        candidate["game"] = json!({"version":version,"bytes":serde_json::to_vec(&game).unwrap()});
        let encoded = codec
            .encode(
                1,
                &base_header.game_version,
                base_header.unix_millis,
                base_header.playtime_millis,
                &serde_json::to_vec(&candidate).unwrap(),
            )
            .unwrap();
        fs::write(saves.join(format!("{name}.save")), &encoded).unwrap();
        current.key(InputKey::D, true).unwrap();
        handle.load(name).unwrap();
        current.tick().unwrap();
        let before = bytes(&current);
        let pixels = frame(&mut current, &out, &format!("{name}-before"));
        let failed = event(&mut current, &handle);
        assert!(failed.result.is_err(), "{name}: {failed:?}");
        let error = failed.result.as_ref().unwrap_err();
        let expected = match name {
            "legacy-malformed" => "missing field",
            "legacy-invalid" | "current-invalid" => "incoherent demo game/clock",
            "future" => "unsupported versioned demo game schema 99",
            _ => unreachable!(),
        };
        assert!(error.contains(expected), "{name}: {error}");
        assert_eq!(bytes(&current), before);
        assert_eq!(frame(&mut current, &out, &format!("{name}-after")), pixels);
        fs::write(out.join(format!("{name}-active-before.json")), &before).unwrap();
        fs::write(
            out.join(format!("{name}-active-after.json")),
            bytes(&current),
        )
        .unwrap();
        assert_eq!(
            fs::read(saves.join(format!("{name}.save"))).unwrap(),
            encoded
        );
        let x = current.player().position[0];
        current.tick().unwrap();
        assert!(
            current.player().position[0] > x,
            "{name}: failure cleared held input"
        );
        current.key(InputKey::D, false).unwrap();
        rejected.push(json!({"name":name,"error":error}));
    }
    assert_eq!(fs::read(saves.join("old.save")).unwrap(), primary);
    finish(current);
    fs::write(out.join("migration-report.json"),serde_json::to_vec_pretty(&json!({
        "passed":true,"writer_schema":1,"migrated_schema":2,"resaved_generation":2,
        "fresh_runtime_count":3,"complete_normalized_payload_equal":true,
        "actual_player_camera_clock_references_and_pixels_restored":true,
        "rejected":rejected,"failed_candidates_preserve_active_state_pixels_input_and_files":true,
        "window_created":false,"physical_device_opened":false,"managed_shutdown_zero":true
    })).unwrap()).unwrap();
    println!("PUBLIC_GAME_MIGRATION_ACCEPTANCE {}", out.display());
}
