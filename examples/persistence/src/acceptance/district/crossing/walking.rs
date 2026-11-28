use super::*;

#[derive(Clone, Serialize, Deserialize)]
struct LootDoor {
    door: EntityRef,
    supplies: EntityRef,
    #[serde(default)]
    carried_supplies: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    placed: Option<EntityRef>,
    #[serde(skip)]
    blueprint: Option<Arc<PrefabBlueprint>>,
    #[serde(skip)]
    pending: Option<CommandTicket>,
}
impl GamePlugin for LootDoor {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        if let Some(blueprint) = &self.blueprint
            && self.pending.is_none()
            && ctx.actions().just_pressed(LOOT)
        {
            let ticket = match &self.placed {
                Some(placed) => ctx.despawn(placed.clone()),
                None => {
                    let world = Transform::default()
                        .with_translation([-6., 0., 0.5])
                        .with_scale_xyz([1., 3., 3.]);
                    let (anchor, local) = ctx
                        .scene()
                        .world_cell_placement(world)
                        .unwrap()
                        .expect("west district is resident");
                    ctx.instantiate(blueprint.clone(), local, Some(anchor))
                }
            }
            .unwrap();
            self.pending = Some(ticket);
        }
        None
    }

    fn on_game_event(&mut self, _: &mut GameplayContext<'_>, event: &GameEvent) {
        if let GameEvent::CommandCompleted { ticket, result, .. } = event
            && self.pending == Some(*ticket)
        {
            self.placed = match result.as_ref().expect("placement command must commit") {
                CommandOutcome::Spawned(target) => Some(target.clone()),
                CommandOutcome::Despawned { target, .. }
                    if self.placed.as_ref() == Some(target) =>
                {
                    None
                }
                other => panic!("unexpected placement outcome {other:?}"),
            };
            self.pending = None;
        }
    }

    fn fixed_update_with_actions(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        _: PlayerSnapshot,
        actions: &ActionState,
    ) -> GameFeedback {
        if actions.just_pressed(INTERACT) {
            let door = self.door.resolved(scene).unwrap();
            let open = scene.local_transform(door).unwrap().with_rotation_y(1.15);
            scene.try_set_local_transform(door, open).unwrap();
            let supplies = self.supplies.resolved(scene).unwrap();
            let container = scene.component_mut::<Container>(supplies).unwrap();
            if container.supplies > 0 {
                container.supplies -= 1;
                self.carried_supplies += 1;
            }
        }
        Default::default()
    }
    fn playtest_state(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(self).map_err(|e| e.to_string())?,
        })
    }
}
struct LootFactory(Option<Arc<PrefabBlueprint>>);
impl GameSaveFactory for LootFactory {
    fn prepare(
        &self,
        state: &GameSaveState,
        _: &Scene,
        _: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if state.version != 1 {
            return Err("invalid loot schema".into());
        }
        let mut game: LootDoor = serde_json::from_slice(&state.bytes).map_err(|e| e.to_string())?;
        game.blueprint = self.0.clone();
        Ok(Box::new(game))
    }
}

mod disk;
fn authored_cells(root: &AssetRoot) -> (Scene, Vec<WorldCell>, LootDoor, EntityRef) {
    let (mut scene, _, manifest) = district::create(root, SaveHandle::new()).unwrap();
    let building = manifest.buildings[0].resolved(&scene).unwrap();
    let game = LootDoor {
        door: scene.prefab_member(building, "nodes/door").unwrap(),
        supplies: manifest.functional_containers[0].clone(),
        carried_supplies: 0,
        placed: None,
        pending: None,
        blueprint: None,
    };
    // A stop wall belongs to the eastern building. The lane at Z=0.5 is
    // otherwise clear. A controller that missed streaming collision walks through.
    let east = manifest.buildings[1].resolved(&scene).unwrap();
    let wall = scene.spawn(Transform::default().with_translation([8., 1., 4.5]));
    scene.set_parent(wall, Some(east)).unwrap();
    scene.set_collider(wall, Some(BoxCollider::new([0.25, 1., 1.]).unwrap()));
    let wall_ref = scene.entity_ref(wall).unwrap();
    let cells = partition(&mut scene, &manifest);
    (scene, cells, game, wall_ref)
}
fn config(root: &AssetRoot, out: &Path, handle: SaveHandle) -> (AppConfig, LootDoor, EntityRef) {
    let (mut scene, cells, game, wall) = authored_cells(root);
    scene.configure_world_cells(cells, 8., 0, 1).unwrap();
    (scene_config(root, out, handle, scene, &game), game, wall)
}

fn scene_config(
    root: &AssetRoot,
    out: &Path,
    handle: SaveHandle,
    scene: Scene,
    game: &LootDoor,
) -> AppConfig {
    let data = out.join("data");
    fs::create_dir_all(&data).unwrap();
    AppConfig::new("Player-driven Depot Row crossing")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_game_plugin(game.clone())
        .with_input_map(input_map().unwrap())
        .with_identity("tests", "walking-cells")
        .unwrap()
        .with_user_data_base(data)
        .with_save_control(handle, "1")
        .with_save_factory(LootFactory(game.blueprint.clone()))
        .with_development_cook_cache(None)
        .without_audio()
}

fn tick(host: &mut GameHost) {
    host.wait_ready(Duration::from_secs(15)).unwrap();
    host.tick().unwrap();
}
#[derive(Serialize)]
struct WalkingFrame {
    tick: u64,
    player_x: f32,
    prefab_count: usize,
    frame_ms: f64,
    transition: bool,
}

fn walk(host: &mut GameHost, key: InputKey, steps: usize) -> Vec<WalkingFrame> {
    host.key(key, true).unwrap();
    let mut frames = Vec::with_capacity(steps);
    let mut previous = host.scene().prefab_assets().count();
    for _ in 0..steps {
        let start = Instant::now();
        tick(host);
        host.wait_ready(Duration::from_secs(15)).unwrap();
        let [x, y, z] = host.player().position;
        host.render_view([x, y + 6., z + 9.], [x, y, z], 1280, 720)
            .unwrap();
        let elapsed = start.elapsed();
        let count = host.scene().prefab_assets().count();
        frames.push(WalkingFrame {
            tick: host.completed_tick(),
            player_x: x,
            prefab_count: count,
            frame_ms: elapsed.as_secs_f64() * 1000.,
            transition: count != previous,
        });
        previous = count;
    }
    host.key(key, false).unwrap();
    frames
}
fn check_loot(host: &GameHost, game: &LootDoor) {
    assert_eq!(
        host.scene()
            .component::<Container>(game.supplies.resolved(host.scene()).unwrap())
            .unwrap()
            .supplies,
        9
    );
    let live = game.door.resolved(host.scene()).unwrap();
    assert_eq!(
        host.scene().local_transform(live).unwrap().rotation,
        Transform::default().with_rotation_y(1.15).rotation
    );
}

#[test]
#[ignore = "walking controller, streamed prefab IO, collision and native save-slot restore in one live host"]
fn held_movement_streams_depot_cells_and_a_cold_slot_restores_dormant_loot() {
    let out = output();
    let root = source_with_prop(&out);
    let handle = SaveHandle::new();
    let (cfg, game, wall) = config(&root, &out, handle.clone());
    let start = [-4., 1., 0.5];
    let mut host = GameHost::new(cfg, start).unwrap();
    host.set_look(0., 0.).unwrap();
    tick(&mut host);
    assert!(wall.resolved(host.scene()).is_none());
    host.wait_ready(Duration::from_secs(15)).unwrap();
    press(&mut host, &[InputKey::E]);
    check_loot(&host, &game);
    let mut frames = walk(&mut host, InputKey::D, 360);
    let stop = host.player().position;
    assert!(
        (10.5..11.8).contains(&stop[0]),
        "streamed wall did not stop eastbound player: {stop:?}"
    );
    assert!(game.door.resolved(host.scene()).is_none());
    assert!(wall.resolved(host.scene()).is_some());
    let west_absent = wide(&mut host, &out, "walking-east");
    handle.save("crossing").unwrap();
    tick(&mut host);
    assert!(matches!(
        event(&mut host, &handle).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let saved = host.snapshot().unwrap().encode().unwrap();
    fs::write(out.join("saved-streamed-session.json"), &saved).unwrap();
    let tick_at_save = host.completed_tick();
    let saved_position = host.player().position;
    finish(host);
    let reader = SaveHandle::new();
    let (cfg, _, _) = config(&root, &out, reader.clone());
    let mut host = GameHost::new(cfg, start).unwrap();
    tick(&mut host);
    assert!(game.door.resolved(host.scene()).is_some());
    reader.load("crossing").unwrap();
    tick(&mut host);
    assert!(matches!(
        event(&mut host, &reader).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    assert_eq!(host.completed_tick(), tick_at_save);
    let restored_bytes = host.snapshot().unwrap().encode().unwrap();
    fs::write(out.join("restored-streamed-session.json"), &restored_bytes).unwrap();
    assert!(
        restored_bytes == saved,
        "restored slot payload differs; both documents retained"
    );
    assert_eq!(host.player().position, saved_position);
    assert!(game.door.resolved(host.scene()).is_none());
    assert_eq!(
        pixel_difference(
            &wide(&mut host, &out, "walking-east-restored"),
            &west_absent
        ),
        0
    );
    frames.extend(walk(&mut host, InputKey::A, 260));
    let back = host.player().position;
    assert!(
        back[0] < 0. && back[1] > -0.1,
        "player failed to return across the street: {back:?}"
    );
    check_loot(&host, &game);
    wide(&mut host, &out, "walking-west-restored");
    assert!(frames.iter().filter(|f| f.transition).count() >= 3);
    fs::write(
        out.join("walking-frames.json"),
        serde_json::to_vec(&frames).unwrap(),
    )
    .unwrap();
    let report = json!({"start":start,"east_wall_stop":stop,"return_position":back,"east_image_changed_pixels_after_load":0,
        "saved_generation":1,"tick_at_save":tick_at_save,"final_tick":host.completed_tick(),"restored_supplies":9});
    fs::write(
        out.join("walking-report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    finish(host);
    println!("WALKING_CROSSING {}", out.display());
}
