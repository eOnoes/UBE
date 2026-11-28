use super::*;

pub(super) fn block(scene: &mut Scene, at: [f32; 3], size: [f32; 3]) -> Result<Entity, String> {
    let entity = scene.spawn(
        Transform::default()
            .with_translation(at)
            .with_scale_xyz(size),
    );
    scene.set_model(entity, Some(ModelReference::new(MODEL).map_err(string)?));
    scene
        .try_set_collider(entity, Some(BoxCollider::new([0.5; 3]).map_err(string)?))
        .map_err(string)?;
    Ok(entity)
}
pub(super) fn actor(
    scene: &mut Scene,
    at: [f32; 3],
    member: LayerMask,
    pushing: bool,
) -> Result<EntityRef, String> {
    let definition = ActorDefinition {
        push_impulse_limit: if pushing { 8. } else { 0. },
        ..Default::default()
    };
    let entity = scene.spawn(
        Transform::default().with_translation([
            at[0],
            at[1]
                + definition
                    .character
                    .capsule_center_height(PlayerStance::Standing)
                + 0.02,
            at[2],
        ]),
    );
    scene
        .try_set_collider_shape(entity, Some(definition.collider(PlayerStance::Standing)))
        .map_err(string)?;
    scene
        .try_set_rigid_body(
            entity,
            Some(RigidBody {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .map_err(string)?;
    scene
        .set_collision_profile(
            entity,
            CollisionProfile {
                layers: CollisionLayers {
                    member,
                    collides_with: LayerMask::ALL,
                },
                sensor: false,
            },
        )
        .map_err(string)?;
    scene
        .try_set_actor(entity, Some(definition))
        .map_err(string)?;
    avatar::attach(scene, entity, at, definition.character)?;
    scene
        .entity_ref(entity)
        .ok_or_else(|| "actor identity missing".into())
}
// Kept for older game packs and callers that construct a scene before selecting assets.
// Their save documents contain standalone entities with the original allocation order.
fn legacy_blockout(scene: &mut Scene) -> Result<(), String> {
    // Sidewalk and a20cm curb; the independent old movement course stays intact.
    block(scene, [5., 0.1, -2.], [2., 0.2, 8.])?;
    // Two rooms, with front openings and an internal hinged doorway.
    for (at, size) in [
        ([-6., 2.7, -2.], [0.2, 5.4, 8.]),
        ([2., 2.7, -2.], [0.2, 5.4, 8.]),
        ([-2., 2.7, -6.], [8.2, 5.4, 0.2]),
        ([-2., 1.2, -3.95], [0.2, 2.4, 3.9]),
        ([-2., 1.2, 0.95], [0.2, 2.4, 2.1]),
        ([-2., 2.35, -1.], [0.2, 0.3, 1.8]),
        ([-2., 2.3, -4.75], [8., 0.2, 2.5]),
        ([-2., 5.3, -4.75], [8., 0.2, 2.5]),
        ([-5.4, 1.1, 2.], [1.2, 2.2, 0.2]),
        ([1.4, 1.1, 2.], [1.2, 2.2, 0.2]),
    ] {
        block(scene, at, size)?;
    }
    // Twelve real20cm steps reach the rear upper floor at2.4m.
    for n in 0..12 {
        let h = (n + 1) as f32 * 0.2;
        block(scene, [-4., h * 0.5, 1. - n as f32 * 0.4], [1.6, h, 0.4])?;
    }
    // Leave4cm at the jamb and floor/header. A finite-thickness rectangular leaf
    // that exactly fills the opening catches its leading corner when it turns.
    Ok(())
}

pub const SHELL_PATH: &str = "prefabs/integrated-street.prefab.json";

/// Build the street from its registered prefab in a loose or packaged game.
pub fn create_from_assets(
    root: &AssetRoot,
    handle: SaveHandle,
    model: &str,
    geometry: GeometryMode,
) -> Result<(Scene, Street), String> {
    let asset: AssetId = "9cb53b902bea42c2aa89053f9c5abc67".parse().map_err(string)?;
    let reference = ResourceReference {
        path: SHELL_PATH.into(),
        id: Some(asset),
    };
    let blueprint = match load_prefab_blueprint(root, &reference, registry()?) {
        Ok(blueprint) => blueprint,
        Err(error) => {
            // Earlier street packs shipped only the models. Only a truly absent
            // prefab gets their original scene; report broken or mismatched assets.
            let index = AssetRegistry::scan_legacy(root).map_err(string)?;
            if index.path(asset).is_none()
                && index.metadata(SHELL_PATH).map_err(string)?.is_none()
                && !index
                    .missing_metadata()
                    .iter()
                    .any(|path| path == SHELL_PATH)
            {
                return create_with_geometry(handle, model, geometry);
            }
            return Err(error);
        }
    };
    if blueprint.asset() != asset {
        return Err(format!("street prefab identity mismatch at {SHELL_PATH}"));
    }
    build_street(handle, model, geometry, Some(&blueprint))
}

pub fn create(handle: SaveHandle) -> Result<(Scene, Street), String> {
    create_with_geometry(handle, MODEL, GeometryMode::Primitives)
}
pub fn create_with_geometry(
    handle: SaveHandle,
    model: &str,
    geometry: GeometryMode,
) -> Result<(Scene, Street), String> {
    build_street(handle, model, geometry, None)
}

fn build_street(
    handle: SaveHandle,
    model: &str,
    geometry: GeometryMode,
    shell: Option<&PrefabBlueprint>,
) -> Result<(Scene, Street), String> {
    let model = ModelReference::new(model).map_err(string)?;
    let mut scene = Scene::with_component_registry(registry()?);
    let floor = block(&mut scene, [0., -0.15, 0.], [18., 0.3, 22.])?;
    if let Some(blueprint) = shell {
        scene
            .instantiate_prefab(blueprint, Transform::default(), None)
            .map_err(string)?;
    } else {
        legacy_blockout(&mut scene)?;
    }
    let anchor = block(&mut scene, [-2., 1.1, -1.86], [0.15, 2.2, 0.15])?;
    scene
        .try_set_rigid_body(
            anchor,
            Some(RigidBody {
                kind: BodyKind::Static,
                ..Default::default()
            }),
        )
        .map_err(string)?;
    let door = block(&mut scene, [-2., 1.1, -1.], [0.12, 2.12, 1.72])?;
    scene
        .try_set_rigid_body(
            door,
            Some(RigidBody {
                kind: BodyKind::Dynamic,
                mass: BodyMass::Mass(8.),
                gravity_scale: 0.,
                linear_damping: 1.,
                angular_damping: 1.,
                ccd: true,
                ..Default::default()
            }),
        )
        .map_err(string)?;
    scene
        .set_collision_profile(
            door,
            CollisionProfile {
                layers: CollisionLayers {
                    member: LayerMask::PROP,
                    collides_with: LayerMask::ALL,
                },
                sensor: false,
            },
        )
        .map_err(string)?;
    let joint = scene.spawn(Transform::default());
    let mut hinge = JointDefinition::fixed(
        scene.entity_ref(anchor).ok_or("anchor identity")?,
        scene.entity_ref(door).ok_or("door identity")?,
    );
    let q = [
        0.,
        0.,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    ];
    hinge.frame_a.rotation = q;
    hinge.frame_b.rotation = q;
    hinge.frame_b.anchor = [0., 0., -0.86];
    hinge.kind = super::gameplay::hinge(false);
    scene.try_set_joint(joint, Some(hinge)).map_err(string)?;
    let blocker = scene.spawn(Transform::default().with_translation([-2., 0., -1.]));
    scene
        .try_set_nav_obstacle(
            blocker,
            Some(NavObstacle {
                center: [0., 1.1, 0.],
                half_extents: [0.22, 1.1, 1.],
                ..Default::default()
            }),
        )
        .map_err(string)?;
    let crate_body = block(&mut scene, [4., 0.45, 2.], [0.8, 0.9, 0.8])?;
    scene
        .try_set_rigid_body(
            crate_body,
            Some(RigidBody {
                mass: BodyMass::Mass(2.),
                linear_damping: 0.8,
                friction: 0.4,
                ccd: true,
                ..Default::default()
            }),
        )
        .map_err(string)?;
    scene
        .set_collision_profile(
            crate_body,
            CollisionProfile {
                layers: CollisionLayers {
                    member: LayerMask::PROP,
                    collides_with: LayerMask::ALL,
                },
                sensor: false,
            },
        )
        .map_err(string)?;
    let trigger = scene.spawn(Transform::default().with_translation([4., 1., 0.]));
    scene
        .try_set_collider(
            trigger,
            Some(BoxCollider::new([0.9, 1., 0.7]).map_err(string)?),
        )
        .map_err(string)?;
    scene
        .set_collision_profile(
            trigger,
            CollisionProfile {
                layers: CollisionLayers {
                    member: LayerMask::TRIGGER,
                    collides_with: LayerMask::PLAYER,
                },
                sensor: true,
            },
        )
        .map_err(string)?;
    let storage = block(&mut scene, [2., 0.4, 4.], [0.7, 0.8, 0.7])?;
    scene
        .insert_component(storage, Storage { supplies: 20 })
        .map_err(string)?;
    let player = actor(&mut scene, [4., 0., 4.], LayerMask::PLAYER, true)?;
    let npc = actor(&mut scene, [-5.25, 0., -1.], LayerMask::NPC, false)?;
    let nav = scene.spawn(Transform::default());
    let mut world = NavWorldDefinition::default();
    world.settings.bounds = [[-6.5, -1., -6.5], [6.5, 6., 6.5]];
    world.settings.cell_size = 0.25;
    world.mask = LayerMask::WORLD;
    scene.try_set_nav_world(nav, Some(world)).map_err(string)?;
    scene
        .try_set_nav_agent(
            npc.resolved(&scene).ok_or("NPC identity")?,
            Some(NavAgent {
                goal: Some(GOALS[0]),
                speed: 2.,
                ..Default::default()
            }),
        )
        .map_err(string)?;
    let id = |e| {
        scene
            .entity_ref(e)
            .ok_or_else(|| "street identity missing".to_string())
    };
    let state = State {
        player,
        npc,
        door: id(door)?,
        joint: id(joint)?,
        blocker: id(blocker)?,
        crate_body: id(crate_body)?,
        trigger: id(trigger)?,
        storage: id(storage)?,
        ticks: 0,
        door_open: false,
        following: false,
        waypoint: 0,
        carried: 0,
        enters: 0,
        exits: 0,
    };
    if geometry == GeometryMode::CookedMeshes {
        for (entity, kind) in [
            (floor, CookedMeshKind::TriangleMesh),
            (crate_body, CookedMeshKind::ConvexHull),
        ] {
            scene
                .try_set_collider_shape(
                    entity,
                    Some(ColliderShape::CookedMesh {
                        source: MeshColliderReference::new(
                            model.as_str(),
                            MeshColliderSelection {
                                node: ModelNodeSelector::SourceIndex(1),
                                primitive: 0,
                                kind,
                            },
                        )
                        .map_err(string)?,
                    }),
                )
                .map_err(string)?;
        }
    }
    for entity in scene.entities() {
        match scene.model(entity).map(ModelReference::as_str) {
            Some(MODEL) if model.as_str() != MODEL => {
                scene.set_model(entity, Some(model.clone()));
            }
            Some(avatar::WORKER) if model.as_str().ends_with(".ubem") => {
                scene.set_model(
                    entity,
                    Some(ModelReference::new(avatar::COOKED_WORKER).map_err(string)?),
                );
            }
            _ => {}
        }
    }
    scene.update_world_transforms();
    state.validate(&scene)?;
    Ok((
        scene,
        Street {
            pending_sounds: Vec::new(),
            state,
            handle,
            status: "Street ready".into(),
            prompt: StreetPrompt::None,
            selected: false,
            legacy_navigation: false,
            last_error: None,
        },
    ))
}
