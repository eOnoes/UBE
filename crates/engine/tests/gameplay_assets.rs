#![cfg(all(feature = "playtest-headless", feature = "asset-tools"))]

use engine::{
    AppConfig, AssetId, AssetRegistry, AssetRequest, AssetRoot, AssetState, GameFeedback,
    GamePlugin, GameplayContext, Handle, Scene, StaticModel, asset_tools, headless_game::GameHost,
};
use std::{
    cell::Cell,
    fs,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

const MODEL: &str = "BoxTextured.glb";
const REPAIR: &str = "BoxTexturedTinted.glb";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Loading,
    AwaitingRepair,
    Repaired,
    Done,
}

struct Preloader {
    id: AssetId,
    stage: Rc<Cell<Stage>>,
    model: Option<Handle<StaticModel>>,
    broken: Option<Handle<StaticModel>>,
    retry: Option<Handle<StaticModel>>,
    test_repair: bool,
}

impl GamePlugin for Preloader {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        if self.model.is_none() {
            let handle = ctx.request_asset::<StaticModel>(MODEL).unwrap();
            let by_id = ctx
                .request_asset::<StaticModel>(AssetRequest::Id {
                    id: self.id,
                    path_hint: "former-location.glb".into(),
                })
                .unwrap();
            assert_eq!(handle, by_id);
            assert_eq!(ctx.assets().state(&handle), Some(AssetState::Pending));
            assert!(ctx.assets().with_ready(&handle, |_| ()).is_none());
            if self.test_repair {
                self.broken = Some(ctx.request_asset(REPAIR).unwrap());
            }
            self.model = Some(handle);
            return Some(GameFeedback::default());
        }
        let model = self.model.as_ref().unwrap();
        match ctx.assets().state(model).unwrap() {
            AssetState::Pending => return Some(GameFeedback::default()),
            AssetState::Failed(reason) => panic!("{MODEL}: {reason}"),
            AssetState::Ready => {}
        }
        let triangles = |asset: &StaticModel| {
            asset
                .meshes
                .iter()
                .map(|m| m.indices.len() / 3)
                .sum::<usize>()
        };
        assert_eq!(ctx.assets().with_ready(model, triangles), Some(12));
        assert_eq!(
            ctx.retry_failed_asset::<StaticModel>(MODEL).unwrap(),
            *model
        );
        if let Some(broken) = &self.broken {
            match ctx.assets().state(broken).unwrap() {
                AssetState::Pending => return Some(GameFeedback::default()),
                AssetState::Ready => panic!("damaged file unexpectedly loaded"),
                AssetState::Failed(reason) => assert!(!reason.is_empty()),
            }
            if self.stage.get() == Stage::Loading {
                assert_eq!(ctx.request_asset::<StaticModel>(REPAIR).unwrap(), *broken);
                self.stage.set(Stage::AwaitingRepair);
                return Some(GameFeedback::default());
            }
            if self.stage.get() != Stage::Repaired {
                return Some(GameFeedback::default());
            }
            let retry = self
                .retry
                .get_or_insert_with(|| ctx.retry_failed_asset::<StaticModel>(REPAIR).unwrap());
            assert_ne!(retry, broken);
            assert_eq!(ctx.request_asset::<StaticModel>(REPAIR).unwrap(), *retry);
            match ctx.assets().state(retry).unwrap() {
                AssetState::Pending => return Some(GameFeedback::default()),
                AssetState::Failed(reason) => panic!("retry failed: {reason}"),
                AssetState::Ready => {
                    assert_eq!(ctx.assets().with_ready(retry, triangles), Some(12))
                }
            }
        }
        let weak = model.downgrade();
        assert!(weak.upgrade().is_some());
        self.model.take();
        assert!(weak.upgrade().is_none());
        self.stage.set(Stage::Done);
        Some(GameFeedback::default())
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn gameplay_preloads_loose_and_source_free_assets_and_recovers_a_damaged_model() {
    let folder =
        std::env::temp_dir().join(format!("ube-game-preload-{}", AssetId::random().unwrap()));
    let source = folder.join("source");
    fs::create_dir_all(&source).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    for name in [MODEL, REPAIR] {
        for path in [name.to_owned(), format!("{name}.meta")] {
            fs::copy(fixtures.join(&path), source.join(&path)).unwrap();
        }
    }
    let root = AssetRoot::discover(Some(&source)).unwrap();
    let registry = AssetRegistry::scan(&root).unwrap();
    let id = registry.metadata(MODEL).unwrap().unwrap().id;
    let pack = folder.join("game.pak");
    asset_tools::build_pack_with_registry(
        &root,
        &registry,
        &folder.join("cook"),
        &Default::default(),
        Default::default(),
        &mut fs::File::create(&pack).unwrap(),
    )
    .unwrap();
    fs::write(source.join(REPAIR), b"damaged").unwrap();
    for (assets, test_repair) in [(&source, true), (&pack, false)] {
        if !test_repair {
            fs::remove_dir_all(&source).unwrap();
        }
        let stage = Rc::new(Cell::new(Stage::Loading));
        let game = Preloader {
            id,
            stage: stage.clone(),
            model: None,
            broken: None,
            retry: None,
            test_repair,
        };
        let config = AppConfig::new("Gameplay preload")
            .with_identity("UBEAcceptance", "GamePreload")
            .unwrap()
            .with_user_data_base(&folder)
            .with_asset_root(assets)
            .with_scene(Scene::new())
            .without_audio()
            .with_game_plugin(game);
        let mut host = GameHost::new(config, [0., 3., 4.]).unwrap();
        host.wait_ready(Duration::from_secs(30)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while stage.get() != Stage::Done {
            assert!(Instant::now() < deadline, "preload timed out ({assets:?})");
            host.tick().unwrap();
            if stage.get() == Stage::AwaitingRepair {
                fs::copy(fixtures.join(REPAIR), source.join(REPAIR)).unwrap();
                stage.set(Stage::Repaired);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        host.shutdown().unwrap();
    }
    fs::remove_dir_all(folder).unwrap();
}
