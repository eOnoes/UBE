use super::*;
use engine_assets::{AssetRegistry, AssetRoot, create_metadata, pack_builder::build_pack};
use std::{cell::RefCell, fs, rc::Rc};

#[derive(Debug)]
struct Cue {
    tick: u64,
    entity: engine_scene::EntityRef,
    name: String,
}

#[derive(Clone, Default)]
struct MarkerLog(Rc<RefCell<Vec<Cue>>>);

impl GamePlugin for MarkerLog {
    fn on_game_event(&mut self, _: &mut GameplayContext<'_>, event: &GameEvent) {
        if let GameEvent::AnimationMarker {
            tick,
            entity,
            marker,
        } = event
        {
            self.0.borrow_mut().push(Cue {
                tick: *tick,
                entity: entity.clone(),
                name: marker.name.clone(),
            });
        }
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn source_free_clip_delivers_a_game_event_to_each_actor_on_its_own_tick() {
    let folder = std::env::temp_dir().join(format!(
        "ube-clip-events-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    let sources = folder.join("sources");
    fs::create_dir_all(&sources).unwrap();
    let mut gltf: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../engine_assets/tests/fixtures/two-skins.gltf"
    ))
    .unwrap();
    gltf["animations"][0]["extras"] =
        serde_json::json!({"ube_markers":[{"phase":0.125,"name":"hand.contact"}]});
    fs::write(
        sources.join("actor.gltf"),
        serde_json::to_vec(&gltf).unwrap(),
    )
    .unwrap();
    let root = AssetRoot::discover(Some(&sources)).unwrap();
    create_metadata(&root, &[]).unwrap();
    let pack = folder.join("game.pak");
    build_pack(
        &root,
        &AssetRegistry::scan_legacy(&root).unwrap(),
        &folder.join("cook"),
        &mut fs::File::create(&pack).unwrap(),
    )
    .unwrap();
    fs::remove_dir_all(&sources).unwrap();

    let mut scene = Scene::new();
    let mut ids = Vec::new();
    for speed in [1., 2.] {
        let entity = scene.spawn(Transform::default());
        scene.set_model(
            entity,
            Some(engine_scene::ModelReference::new("actor.gltf").unwrap()),
        );
        let mut track = Playback::clip("Reach", PlaybackMode::Once);
        track.rate = speed;
        scene
            .try_set_animator(entity, Some(Animator::new(track)))
            .unwrap();
        ids.push(scene.entity_ref(entity).unwrap());
    }
    let log = MarkerLog::default();
    let config = AppConfig::new("Packed animation events")
        .with_identity("UBEAcceptance", "PackedClipMarkers")
        .unwrap()
        .with_user_data_base(&folder)
        .with_asset_root(pack)
        .with_scene(scene)
        .with_game_plugin(log.clone())
        .without_audio();
    let mut host = GameHost::new(config, [0., 3., 4.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    for _ in 0..32 {
        host.tick().unwrap();
    }
    host.shutdown().unwrap();
    let hits = log.0.borrow();
    assert_eq!(hits.len(), 2, "{hits:?}");
    assert_eq!((&hits[0].entity, &hits[1].entity), (&ids[1], &ids[0]));
    assert!(hits.iter().all(|hit| hit.name == "hand.contact"));
    assert!((7..=8).contains(&(hits[1].tick - hits[0].tick)), "{hits:?}");
    fs::remove_dir_all(folder).unwrap();
}
