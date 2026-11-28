use super::*;
mod replay;
use engine::{
    CommandOutcome, CommandTicket, GameEvent, PrefabDocument, PrefabLibrary, PrefabNode,
    PrefabNodeData,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[derive(Default)]
struct Progress {
    phase: u8,
    events: usize,
    remove: bool,
    root: Option<EntityRef>,
    failed: bool,
}
struct PlacingGame {
    target: EntityRef,
    keep: EntityRef,
    blueprint: Arc<engine::PrefabBlueprint>,
    pending: Option<CommandTicket>,
    auto_remove_at: Option<u64>,
    state: Rc<RefCell<Progress>>,
}
impl GamePlugin for PlacingGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = ctx.clock().tick().number();
        if tick == 2 {
            ctx.set_transform(
                &self.keep,
                Transform::default().with_translation([2., 0., 6.]),
            )
            .unwrap();
        }
        if self.auto_remove_at == Some(tick) {
            self.state.borrow_mut().remove = true;
        }
        let phase = self.state.borrow().phase;
        if phase == 0 {
            self.pending = Some(
                ctx.request_collider_shape(
                    self.target.clone(),
                    Some(ColliderShape::CookedMesh {
                        source: mesh(CookedMeshKind::ConvexHull),
                    }),
                )
                .unwrap(),
            );
            self.state.borrow_mut().phase = 1;
        } else if phase == 4 && self.state.borrow().remove {
            self.pending = Some(
                ctx.despawn(self.state.borrow().root.clone().unwrap())
                    .unwrap(),
            );
            self.state.borrow_mut().phase = 5;
        }
        let hit = ctx
            .physics()
            .raycast([-1., 1., 4.], [1., 0., 0.], 2., Default::default())
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, self.target);
        let expected = if phase <= 1 { 0.75 } else { 0.5 };
        // Completion is observed on the next tick; until then the working
        // collider may already have published after the preceding callback.
        assert!(
            (hit.distance - expected).abs() < 0.001
                || (phase == 1 && (hit.distance - 0.5).abs() < 0.001)
        );
        Some(GameFeedback::default())
    }
    fn playtest_state(&self) -> Option<String> {
        let state = self.state.borrow();
        Some(
            serde_json::json!({"phase":state.phase,"events":state.events,"failed":state.failed,
            "pending":self.pending.is_some(),"root":state.root.as_ref().map(EntityRef::id)})
            .to_string(),
        )
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        let GameEvent::CommandCompleted {
            ticket,
            completed_tick,
            result,
        } = event
        else {
            return;
        };
        assert_eq!(self.pending, Some(*ticket));
        assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
        self.state.borrow_mut().events += 1;
        let phase = self.state.borrow().phase;
        match phase {
            1 => {
                assert!(
                    matches!(result, Ok(CommandOutcome::ColliderChanged {target}) if *target==self.target)
                );
                self.pending = Some(
                    ctx.instantiate(
                        self.blueprint.clone(),
                        Transform::default().with_translation([4., 0., 4.]),
                        None,
                    )
                    .unwrap(),
                );
                self.state.borrow_mut().phase = 2;
            }
            2 => {
                let Ok(CommandOutcome::Spawned(root)) = result else {
                    panic!("{result:?}")
                };
                self.state.borrow_mut().root = Some(root.clone());
                let mut bad = mesh(CookedMeshKind::ConvexHull).selection().clone();
                bad.node = ModelNodeSelector::SourceIndex(9999);
                self.pending = Some(
                    ctx.request_collider_shape(
                        self.target.clone(),
                        Some(ColliderShape::CookedMesh {
                            source: MeshColliderReference::new(COLLISION, bad).unwrap(),
                        }),
                    )
                    .unwrap(),
                );
                self.state.borrow_mut().phase = 3;
            }
            3 => {
                assert!(result.is_err(), "invalid mesh selection published");
                let mut state = self.state.borrow_mut();
                state.failed = true;
                state.phase = 4;
                self.pending = None;
            }
            5 => {
                assert!(matches!(
                    result,
                    Ok(CommandOutcome::Despawned { removed: 2, .. })
                ));
                self.state.borrow_mut().phase = 6;
                self.pending = None;
            }
            _ => panic!("duplicate or unexpected event in phase {phase}"),
        }
    }
}
fn capture(host: &mut GameHost, out: &Path, name: &str) -> Vec<u8> {
    let f = host
        .capture_view([10., 7., 16.], [0., 1., 0.], 256, 192)
        .unwrap();
    assert!(f.draw_calls > 0);
    fs::write(out.join(format!("{name}.rgba")), &f.rgba8).unwrap();
    image::save_buffer(
        out.join(format!("{name}.png")),
        &f.rgba8,
        f.width,
        f.height,
        image::ColorType::Rgba8,
    )
    .unwrap();
    f.rgba8
}
fn wait(host: &mut GameHost, state: &RefCell<Progress>, phase: u8) {
    let end = Instant::now() + Duration::from_secs(30);
    while state.borrow().phase < phase {
        assert!(
            Instant::now() < end,
            "placement timed out in phase {}",
            state.borrow().phase
        );
        host.tick().unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
}
#[derive(Clone)]
struct Fixture {
    root: AssetRoot,
    scene: Scene,
    target: EntityRef,
    keep: EntityRef,
    blueprint: Arc<engine::PrefabBlueprint>,
}
fn fixture(out: &Path) -> Fixture {
    let root = source(out);
    fs::copy(
        root.path().join("models/BoxTextured.glb"),
        root.path().join(COLLISION),
    )
    .unwrap();
    fs::write(root.path().join(format!("{COLLISION}.meta")),serde_json::to_vec(&serde_json::json!({
        "id":"00000000000000000000000000009404","importer":"gltf","settings":{"cook":{"collision":"both"}}
    })).unwrap()).unwrap();
    let schema = registry().unwrap();
    let doc = PrefabDocument {
        version: engine::PREFAB_FORMAT_VERSION,
        id: "00000000000000000000000000009407".parse().unwrap(),
        nodes: vec![PrefabNode {
            key: "prop".into(),
            name: "Mesh prop".into(),
            parent: None,
            data: PrefabNodeData {
                transform: Transform::default().with_translation([0., 1., 0.]),
                model: Some(COLLISION.into()),
                components: vec![engine::ComponentRecord {
                    type_name: "engine.collider_shape.v1".into(),
                    value: serde_json::to_value(ColliderShape::CookedMesh {
                        source: mesh(CookedMeshKind::ConvexHull),
                    })
                    .unwrap(),
                }],
                ..Default::default()
            },
        }],
        mounts: vec![],
    };
    fs::write(
        root.path().join("prefabs/mesh-prop.prefab.json"),
        serde_json::to_vec_pretty(&doc).unwrap(),
    )
    .unwrap();
    fs::write(
        root.path().join("prefabs/mesh-prop.prefab.json.meta"),
        serde_json::to_vec(&serde_json::json!({"id":doc.id,"importer":"prefab","settings":{}}))
            .unwrap(),
    )
    .unwrap();
    let mut library = PrefabLibrary::new(schema.clone());
    library.insert(&doc).unwrap();
    let blueprint = Arc::new(library.prepare(doc.id).unwrap());
    let pack = out.join("mesh-command.pak");
    let mut file = fs::File::create_new(&pack).unwrap();
    asset_tools::build_pack_with_registry(
        &root,
        &AssetRegistry::scan(&root).unwrap(),
        &out.join("cook"),
        &Default::default(),
        schema.clone(),
        &mut file,
    )
    .unwrap();
    drop(file);
    drop(root);
    fs::rename(out.join("source"), out.join("source-offline")).unwrap();
    let packed = AssetRoot::discover(Some(&pack)).unwrap();
    let mut scene = Scene::with_component_registry(schema);
    let floor = scene.spawn(
        Transform::default()
            .with_translation([0., -0.1, 0.])
            .with_scale_xyz([24., 0.2, 24.]),
    );
    scene.set_model(
        floor,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    scene.set_collider(floor, Some(engine::BoxCollider::new([0.5; 3]).unwrap()));
    let target = scene.spawn(Transform::default().with_translation([0., 1., 4.]));
    scene.set_model(
        target,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    scene.set_collider(target, Some(engine::BoxCollider::new([0.25; 3]).unwrap()));
    let keep = scene.spawn(Transform::default());
    let keep_ref = scene.entity_ref(keep).unwrap();
    let target = scene.entity_ref(target).unwrap();
    Fixture {
        root: packed,
        scene,
        target,
        keep: keep_ref,
        blueprint,
    }
}
fn configuration(
    fixture: Fixture,
    out: &Path,
    state: Rc<RefCell<Progress>>,
    auto_remove_at: Option<u64>,
) -> AppConfig {
    let Fixture {
        root: packed,
        scene,
        target,
        keep: keep_ref,
        blueprint,
    } = fixture;
    fs::create_dir_all(out.join("data")).unwrap();
    AppConfig::new("Mesh placement proof")
        .with_asset_root(packed.path())
        .with_identity("tests", "mesh-placement")
        .unwrap()
        .with_user_data_base(out.join("data"))
        .with_scene(scene)
        .with_development_cook_cache(None)
        .without_audio()
        .with_game_plugin(PlacingGame {
            target: target.clone(),
            keep: keep_ref,
            blueprint,
            pending: None,
            auto_remove_at,
            state,
        })
}
#[test]
#[ignore = "explicit async mesh/prefab commands with production GPU, failure preservation and latest-game rebase"]
fn resource_commands_prepare_new_meshes_and_prefabs_before_atomic_publication() {
    let out = output();
    let fixture = fixture(&out);
    let cancellation = fixture.clone();
    let keep = fixture.keep.clone();
    let state = Rc::new(RefCell::new(Progress::default()));
    let config = configuration(fixture, &out, state.clone(), None);
    let mut host = GameHost::new(config, [0., 1., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let before = capture(&mut host, &out, "placement-before");
    let before_scene = host.scene().to_document().unwrap();
    fs::write(
        out.join("placement-before.scene.json"),
        serde_json::to_vec_pretty(&before_scene).unwrap(),
    )
    .unwrap();
    host.tick().unwrap();
    assert_eq!(state.borrow().phase, 1);
    assert_eq!(state.borrow().events, 0);
    assert_eq!(host.scene().to_document().unwrap(), before_scene);
    fs::write(
        out.join("placement-pending.scene.json"),
        serde_json::to_vec_pretty(&host.scene().to_document().unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(capture(&mut host, &out, "placement-pending"), before);
    wait(&mut host, &state, 4);
    assert!(state.borrow().failed);
    assert_eq!(state.borrow().events, 3);
    assert_eq!(
        host.scene()
            .local_transform(keep.resolved(host.scene()).unwrap())
            .unwrap()
            .translation,
        [2., 0., 6.]
    );
    assert_eq!(host.scene().prefab_assets().count(), 1);
    assert!(host.scene().mesh_colliders_resolved());
    let placed = capture(&mut host, &out, "placement-ready");
    assert_ne!(placed, before);
    engine::save_scene(out.join("placement.scene.json"), host.scene()).unwrap();
    state.borrow_mut().remove = true;
    wait(&mut host, &state, 6);
    assert_eq!(host.scene().prefab_assets().count(), 0);
    assert_eq!(state.borrow().events, 4);
    assert_eq!(capture(&mut host, &out, "placement-removed"), before);
    engine::save_scene(out.join("placement-removed.scene.json"), host.scene()).unwrap();
    zero(host.shutdown().unwrap());
    // A fresh owner exits while its new mesh request is still private. Drop
    // pending ownership before the real GPU/asset owners are drained.
    let pending_state = Rc::new(RefCell::new(Progress::default()));
    let mut pending = GameHost::new(
        configuration(cancellation, &out, pending_state.clone(), None),
        [0., 1., 8.],
    )
    .unwrap();
    pending.wait_ready(Duration::from_secs(30)).unwrap();
    pending.tick().unwrap();
    assert_eq!(pending_state.borrow().phase, 1);
    assert_eq!(pending_state.borrow().events, 0);
    zero(pending.shutdown().unwrap());
    fs::write(out.join("placement-report.json"),serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"source_assets_offline":true,"initial_pending_preserves_scene_and_pixels":true,
        "fresh_mesh_request":true,"prefab_mesh_publication":true,"bad_selection_preserves_working_scene":true,
        "latest_game_transform_preserved":true,"events":4,"once_only_results":true,"shutdown_zero":true,"pending_shutdown_zero":true,
        "window_created":false,"physical_device_opened":false,"complete_game_save_certified":false
    })).unwrap()).unwrap();
    println!("PUBLIC_MESH_COMMAND_ACCEPTANCE {}", out.display());
}
