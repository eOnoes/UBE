//! A small authored district using the public scene/prefab API and sample game.
use crate::{Container, Demo, PREFAB_PATH, registry};
use engine::{save_control::SaveHandle, *};
use serde::{Deserialize, Serialize};

pub const DISTRICT_NAME: &str = "Depot Row";
pub const PROP_PATH: &str = "prefabs/persistence-district-prop.prefab.json";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistrictManifest {
    pub name: String,
    pub buildings: Vec<EntityRef>,
    pub props: Vec<EntityRef>,
    pub functional_containers: [EntityRef; 2],
    pub added_barricade: EntityRef,
    pub removed_member: EntityRef,
    pub pinned_door: EntityRef,
}

pub fn prop_definition() -> PrefabDocument {
    PrefabDocument {
        version: PREFAB_FORMAT_VERSION,
        id: "00000000000000000000000000000842"
            .parse()
            .expect("fixed ID"),
        nodes: vec![PrefabNode {
            key: "body".into(),
            name: "Supply prop".into(),
            parent: None,
            data: PrefabNodeData {
                transform: Transform::default()
                    .with_translation([0., 0.4, 0.])
                    .with_scale_xyz([0.8; 3]),
                model: Some("models/BoxTextured.glb".into()),
                collider: Some(BoxCollider::new([0.5; 3]).expect("valid box")),
                ..Default::default()
            },
        }],
        mounts: Vec::new(),
    }
}

/// The first two buildings/containers retain the sample game's rules. Other
/// buildings and empty linked props are authored scene data, all persisted by
/// the same engine snapshot. No district timing/minimum-PC claim follows.
pub fn create(
    root: &AssetRoot,
    handle: SaveHandle,
) -> Result<(Scene, Demo, DistrictManifest), String> {
    let components = registry()?;
    let building = load_prefab_blueprint(
        root,
        &ResourceReference {
            path: PREFAB_PATH.into(),
            id: Some(crate::definition().id),
        },
        components.clone(),
    )?;
    let prop = load_prefab_blueprint(
        root,
        &ResourceReference {
            path: PROP_PATH.into(),
            id: Some(prop_definition().id),
        },
        components.clone(),
    )?;
    let (mut scene, game) = Demo::create(&building, components, handle)?;
    // This fixture extends the floor created first by Demo::create. Fail
    // contextually if that sample's authoring contract changes.
    let floor = scene
        .find_persistent("1".parse::<PersistentId>().map_err(|e| e.to_string())?)
        .ok_or("missing demo floor")?;
    let floor_transform = scene
        .local_transform(floor)
        .ok_or("missing floor transform")?;
    if floor_transform.translation != [0., -0.1, 0.] || floor_transform.scale != [24., 0.2, 24.] {
        return Err("demo floor authoring contract changed".into());
    }
    scene
        .try_set_local_transform(floor, floor_transform.with_scale_xyz([48., 0.2, 48.]))
        .map_err(|e| e.to_string())?;
    let mut buildings = game.state.buildings.to_vec();
    for [x, z] in [
        [-12., -4.],
        [12., -4.],
        [-12., 4.],
        [-4., 4.],
        [4., 4.],
        [12., 4.],
        [-12., 12.],
        [-4., 12.],
        [4., 12.],
        [12., 12.],
    ] {
        let entity = scene
            .instantiate_prefab(
                &building,
                Transform::default().with_translation([x, 0., z]),
                None,
            )
            .map_err(|e| e.to_string())?;
        buildings.push(
            scene
                .entity_ref(entity)
                .ok_or("missing building identity")?,
        );
    }
    let mut props = Vec::new();
    for building in &buildings {
        let owner = building.resolved(&scene).ok_or("missing building")?;
        let position = scene
            .local_transform(owner)
            .ok_or("missing placement")?
            .translation;
        let entity = scene
            .instantiate_prefab(
                &prop,
                Transform::default().with_translation([position[0] + 2.4, 0., position[2] + 2.4]),
                None,
            )
            .map_err(|e| e.to_string())?;
        props.push(scene.entity_ref(entity).ok_or("missing prop identity")?);
    }
    for (index, prop) in props.iter().enumerate() {
        let owner = prop.resolved(&scene).ok_or("missing prop")?;
        let partner = if index == 0 {
            game.state.containers[0].clone()
        } else {
            props[index - 1].clone()
        };
        scene
            .insert_component(
                owner,
                Container {
                    supplies: 0,
                    partner,
                },
            )
            .map_err(|e| e.to_string())?;
    }
    let authored = buildings[2]
        .resolved(&scene)
        .ok_or("missing authored building")?;
    let added = scene
        .add_prefab_children(
            authored,
            &std::collections::BTreeMap::from([(
                "entry-barricade".into(),
                PrefabAddedNode {
                    name: "Authored entry barricade".into(),
                    parent: None,
                    data: PrefabNodeData {
                        transform: Transform::default()
                            .with_translation([0., 0.7, 2.1])
                            .with_scale_xyz([2., 0.2, 0.2]),
                        model: Some("models/BoxTextured.glb".into()),
                        collider: Some(BoxCollider::new([0.5; 3]).map_err(|e| e.to_string())?),
                        ..Default::default()
                    },
                },
            )]),
        )
        .map_err(|e| e.to_string())?;
    let root3 = buildings[3]
        .resolved(&scene)
        .ok_or("missing edited building")?;
    let removed_member = scene
        .prefab_member(root3, "nodes/front-right")
        .ok_or("missing removable member")?;
    let removed = removed_member.resolved(&scene).ok_or("missing member")?;
    if scene.despawn_recursive(removed) != 1 {
        return Err("unexpected removed branch".into());
    }
    let root4 = buildings[4]
        .resolved(&scene)
        .ok_or("missing pinned building")?;
    let pinned_door = scene
        .prefab_member(root4, "nodes/door")
        .ok_or("missing pinned door")?;
    let door = pinned_door.resolved(&scene).ok_or("missing door")?;
    let transform = scene
        .local_transform(door)
        .ok_or("missing door transform")?
        .with_rotation_y(std::f32::consts::FRAC_PI_4);
    scene
        .try_set_local_transform(door, transform)
        .map_err(|e| e.to_string())?;
    let manifest = DistrictManifest {
        name: DISTRICT_NAME.into(),
        buildings,
        props,
        functional_containers: game.state.containers.clone(),
        added_barricade: added["entry-barricade"].clone(),
        removed_member,
        pinned_door,
    };
    Ok((scene, game, manifest))
}
