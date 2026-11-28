//! Actual public game/asset/physics/save path with collision-only packed resources.
use super::*;
use engine::save_runtime::{GameSaveFactory, GameSaveState, SessionState};
use engine::{
    ColliderShape, CookedMeshKind, EntityRef, GameplayContext, LayerMask, MeshColliderReference,
    MeshColliderSelection, ModelNodeSelector, PhysicsQueryFilter, RigidBody,
};
pub(super) mod loose;
mod placement;
mod presentation;
mod replay;
mod restart;
const COLLISION: &str = "models/collision-only.glb";
fn mesh(kind: CookedMeshKind) -> MeshColliderReference {
    mesh_at(COLLISION, kind)
}
pub(super) fn mesh_at(path: &str, kind: CookedMeshKind) -> MeshColliderReference {
    MeshColliderReference::new(
        path,
        MeshColliderSelection {
            node: ModelNodeSelector::SourceIndex(1),
            primitive: 0,
            kind,
        },
    )
    .unwrap()
}
struct QueryingGame {
    inner: Box<dyn GamePlugin>,
    body: EntityRef,
    checked: bool,
    last_query: Option<f32>,
    collision: String,
}
impl GamePlugin for QueryingGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        assert!(ctx.assets().scene_ready(ctx.scene()).unwrap());
        assert!(ctx.scene().mesh_colliders_resolved());
        let hit = ctx
            .physics()
            .raycast(
                [0., 8., 4.],
                [0., -1., 0.],
                10.,
                PhysicsQueryFilter {
                    mask: LayerMask::PROP,
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, self.body);
        self.last_query = Some(hit.distance);
        let e = self.body.resolved(ctx.scene()).unwrap();
        let y = ctx.scene().world_matrix(e).unwrap()[3][1];
        assert!((hit.distance - (8. - y - 0.5)).abs() < 0.003);
        let floor = ctx
            .physics()
            .raycast([8., 5., 4.], [0., -1., 0.], 10., Default::default())
            .unwrap()
            .unwrap();
        assert!(floor.point[1].abs() < 0.003);
        if !self.checked {
            let before = ctx.scene().to_document().unwrap();
            let missing = MeshColliderReference::new(
                "models/missing.glb",
                mesh(CookedMeshKind::ConvexHull).selection().clone(),
            )
            .unwrap();
            assert!(
                ctx.set_collider_shape(
                    &self.body,
                    Some(ColliderShape::CookedMesh { source: missing })
                )
                .is_err()
            );
            assert!(
                ctx.set_collider_shape(
                    &self.body,
                    Some(ColliderShape::CookedMesh {
                        source: mesh_at(&self.collision, CookedMeshKind::TriangleMesh)
                    })
                )
                .is_err()
            );
            assert_eq!(ctx.scene().to_document().unwrap(), before);
            self.checked = true;
        }
        None // The wrapped demo deliberately retains the legacy callback path.
    }
    fn fixed_update_with_context(
        &mut self,
        scene: &mut Scene,
        step: Duration,
        ctx: &engine::GameContext<'_>,
    ) -> GameFeedback {
        self.inner.fixed_update_with_context(scene, step, ctx)
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        self.inner.save_state()
    }
    fn playtest_state(&self) -> Option<String> {
        Some(
            serde_json::json!({"game":self.inner.playtest_state(),
            "surface_distance":self.last_query})
            .to_string(),
        )
    }
    fn hud(&self) -> HudModel {
        self.inner.hud()
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        self.inner.on_scene_replaced(scene)
    }
}
struct MeshFactory {
    inner: Factory,
    body: EntityRef,
    collision: String,
}
impl GameSaveFactory for MeshFactory {
    fn prepare(
        &self,
        saved: &GameSaveState,
        scene: &Scene,
        session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        self.body
            .resolved(scene)
            .ok_or("saved mesh body is absent")?;
        Ok(Box::new(QueryingGame {
            inner: self.inner.prepare(saved, scene, session)?,
            body: self.body.clone(),
            checked: false,
            last_query: None,
            collision: self.collision.clone(),
        }))
    }
}
fn config(root: &AssetRoot, out: &Path, handle: SaveHandle) -> (AppConfig, EntityRef) {
    config_at(root, out, handle, COLLISION)
}
fn config_at(
    root: &AssetRoot,
    out: &Path,
    handle: SaveHandle,
    collision: &str,
) -> (AppConfig, EntityRef) {
    let components = registry().unwrap();
    let tree = load_prefab_blueprint(
        root,
        &ResourceReference {
            path: PREFAB_PATH.into(),
            id: Some(definition().id),
        },
        components.clone(),
    )
    .unwrap();
    let (mut scene, game) = Demo::create(&tree, components, handle.clone()).unwrap();
    let floor = scene.entities()[0];
    scene.set_model(floor, None);
    scene
        .try_set_collider_shape(
            floor,
            Some(ColliderShape::CookedMesh {
                source: mesh_at(collision, CookedMeshKind::TriangleMesh),
            }),
        )
        .unwrap();
    let e = scene.spawn(Transform::default().with_translation([0., 4., 4.]));
    scene.set_model(
        e,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    scene
        .try_set_collider_shape(
            e,
            Some(ColliderShape::CookedMesh {
                source: mesh_at(collision, CookedMeshKind::ConvexHull),
            }),
        )
        .unwrap();
    scene
        .try_set_rigid_body(e, Some(RigidBody::default()))
        .unwrap();
    scene
        .set_collision_profile(
            e,
            engine::CollisionProfile {
                layers: engine::CollisionLayers {
                    member: LayerMask::PROP,
                    collides_with: LayerMask::ALL,
                },
                sensor: false,
            },
        )
        .unwrap();
    let body = scene.entity_ref(e).unwrap();
    let duplicate = scene.spawn(Transform::default().with_translation([8., 0.5, -10.]));
    scene
        .try_set_collider_shape(
            duplicate,
            Some(ColliderShape::CookedMesh {
                source: mesh_at(collision, CookedMeshKind::ConvexHull),
            }),
        )
        .unwrap();
    assert!(
        scene
            .entities()
            .into_iter()
            .all(|e| scene.model(e).is_none_or(|m| m.as_str() != collision))
    );
    let config = configuration(root, out, handle.clone())
        .with_scene(scene)
        .with_game_plugin(QueryingGame {
            inner: Box::new(game),
            body: body.clone(),
            checked: false,
            last_query: None,
            collision: collision.into(),
        })
        .with_save_factory(MeshFactory {
            inner: Factory(handle),
            body: body.clone(),
            collision: collision.into(),
        });
    (config, body)
}
fn zero(stats: engine::AssetStats) {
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
pub(super) fn packed_fixture(out: &Path) -> AssetRoot {
    let root = source(out);
    fs::copy(
        root.path().join("models/BoxTextured.glb"),
        root.path().join(COLLISION),
    )
    .unwrap();
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(root.path().join("models/BoxTextured.glb.meta")).unwrap())
            .unwrap();
    metadata["id"] = serde_json::json!("00000000000000000000000000009404");
    fs::write(
        root.path().join(format!("{COLLISION}.meta")),
        serde_json::to_vec_pretty(&metadata).unwrap(),
    )
    .unwrap();
    let pack = out.join("mesh-game.pak");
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
    let source = out.join("source");
    let offline = out.join("source-offline");
    assert_eq!(source.parent(), Some(out));
    assert_eq!(offline.parent(), Some(out));
    fs::rename(source, offline).unwrap();
    let packed = AssetRoot::discover(Some(&pack)).unwrap();
    asset_tools::check_pack_with_registry(&packed, registry().unwrap()).unwrap();
    packed
}
#[test]
#[ignore = "explicit cooked mesh public game, source-free pack, GPU, query and saved-session acceptance"]
fn packed_collision_only_meshes_simulate_query_and_restore_complete_saved_sessions() {
    let out = output();
    let packed = packed_fixture(&out);
    let handle = SaveHandle::new();
    let (configuration, body) = config(&packed, &out, handle.clone());
    let mut host = GameHost::new(configuration, [0., 1., 8.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let identities = host
        .scene()
        .entities()
        .into_iter()
        .filter_map(|e| match host.scene().collider_shape(e) {
            Some(ColliderShape::CookedMesh { source })
                if source.selection().kind == CookedMeshKind::ConvexHull =>
            {
                Some(source.resolved_identity())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(identities.len(), 2);
    assert_ne!(identities[0], 0);
    assert_eq!(identities[0], identities[1]);
    let before = frame(&mut host, &out, "mesh-before");
    for _ in 0..10 {
        host.tick().unwrap();
    }
    let falling = frame(&mut host, &out, "mesh-falling");
    assert_ne!(before, falling);
    press(&mut host, &[InputKey::E, InputKey::R]);
    press(&mut host, &[InputKey::F6]);
    let expected = serde_json::to_value(host.snapshot().unwrap()).unwrap();
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let saved = frame(&mut host, &out, "mesh-saved");
    fs::write(
        out.join("mesh-saved-snapshot.json"),
        serde_json::to_vec_pretty(&expected).unwrap(),
    )
    .unwrap();
    for _ in 0..180 {
        host.tick().unwrap();
    }
    let y = host
        .scene()
        .world_matrix(body.resolved(host.scene()).unwrap())
        .unwrap()[3][1];
    assert!((y - 0.5).abs() < 0.03);
    handle.load("demo").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    assert_eq!(
        serde_json::to_value(host.snapshot().unwrap()).unwrap(),
        expected
    );
    assert_eq!(frame(&mut host, &out, "mesh-restored"), saved);
    zero(host.shutdown().unwrap());
    let fresh = SaveHandle::new();
    let (configuration, fresh_body) = config(&packed, &out, fresh.clone());
    assert_eq!(fresh_body, body);
    let mut cold = GameHost::new(configuration, [0., 1., 8.]).unwrap();
    cold.wait_ready(Duration::from_secs(30)).unwrap();
    fresh.load("demo").unwrap();
    cold.tick().unwrap();
    assert!(matches!(
        event(&mut cold, &fresh).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    assert_eq!(
        serde_json::to_value(cold.snapshot().unwrap()).unwrap(),
        expected
    );
    assert_eq!(frame(&mut cold, &out, "mesh-cold-restored"), saved);
    cold.tick().unwrap();
    frame(&mut cold, &out, "mesh-cold-continued");
    fs::write(
        out.join("mesh-continued-snapshot.json"),
        serde_json::to_vec_pretty(&serde_json::to_value(cold.snapshot().unwrap()).unwrap())
            .unwrap(),
    )
    .unwrap();
    zero(cold.shutdown().unwrap());
    restart::run(&out, &packed);
    fs::write(out.join("mesh-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"collision_source_has_no_render_entity":true,"source_assets_offline":true,"actual_callback_queries":true,"failed_edits_preserve_scene":true,"saved_session_and_cold_host_exact":true,"resting_y":y,"window_created":false,"fresh_os_process":true})).unwrap()).unwrap();
    println!("PUBLIC_MESH_ACCEPTANCE {}", out.display());
}
