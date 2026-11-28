use engine::{AssetId, AssetRoot, PrefabDocument, Scene, save_control::SaveHandle};
use engine_street::{GeometryMode, MODEL, SHELL_PATH, create, create_from_assets};
use std::path::{Path, PathBuf};
use std::{fs, iter};

struct TestAssets(PathBuf);

impl TestAssets {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!(
            "ube-authored-street-{}",
            AssetId::random().unwrap()
        ));
        let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for name in [MODEL, engine_street::WORKER, SHELL_PATH] {
            let dest = base.join(name);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            for relative in [name.to_owned(), format!("{name}.meta")] {
                fs::copy(original.join(&relative), base.join(&relative)).unwrap();
            }
        }
        Self(base)
    }

    fn build(&self) -> Result<Scene, String> {
        let root = AssetRoot::discover(Some(&self.0)).unwrap();
        create_from_assets(&root, SaveHandle::new(), MODEL, GeometryMode::Primitives)
            .map(|(scene, _)| scene)
    }
}

impl Drop for TestAssets {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn boxes(scene: &Scene) -> Vec<[i32; 16]> {
    let mut matrices: Vec<_> = scene
        .entities()
        .into_iter()
        .filter(|&entity| {
            scene.collider(entity).is_some()
                && scene.model(entity).is_some_and(|m| m.as_str() == MODEL)
        })
        .map(|entity| {
            let world = scene.world_matrix(entity).unwrap();
            std::array::from_fn(|i| (world[i / 4][i % 4] * 10000.).round() as i32)
        })
        .collect();
    matrices.sort();
    matrices
}

#[test]
fn authored_street_matches_the_existing_walkable_geometry_and_tracks_edits_by_member() {
    let assets = TestAssets::new();
    let path = assets.0.join(SHELL_PATH);
    let mut definition: PrefabDocument = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let scene = assets.build().unwrap();
    let (legacy, _) = create(SaveHandle::new()).unwrap();
    assert_eq!(boxes(&scene), boxes(&legacy));
    assert!(scene.prefab_assets().eq(iter::once(definition.id)));
    assert_eq!(definition.nodes.len(), 23);
    let root = scene
        .entities()
        .into_iter()
        .find(|&e| scene.prefab_member(e, "nodes/door-lintel").is_some())
        .unwrap();
    for node in &definition.nodes {
        let member = scene
            .prefab_member(root, &format!("nodes/{}", node.key))
            .unwrap()
            .resolved(&scene)
            .unwrap();
        assert_eq!(scene.local_transform(member), Some(node.data.transform));
        assert_eq!(scene.collider(member), node.data.collider);
    }
    let roof = definition
        .nodes
        .iter_mut()
        .find(|node| node.key == "roof")
        .unwrap();
    roof.data.transform.translation[1] += 1.;
    fs::write(&path, serde_json::to_vec(&definition).unwrap()).unwrap();
    let renamed = assets.0.join("prefabs/renamed.prefab.json");
    fs::rename(path, &renamed).unwrap();
    fs::rename(
        assets.0.join(format!("{SHELL_PATH}.meta")),
        renamed.with_file_name("renamed.prefab.json.meta"),
    )
    .unwrap();
    let changed = assets.build().unwrap();
    let root = changed
        .entities()
        .into_iter()
        .find(|&e| changed.prefab_member(e, "nodes/roof").is_some())
        .unwrap();
    let roof = changed
        .prefab_member(root, "nodes/roof")
        .unwrap()
        .resolved(&changed)
        .unwrap();
    assert!((changed.world_matrix(roof).unwrap()[3][1] - 6.3).abs() < 1e-5);
}

#[test]
fn an_absent_legacy_shell_and_a_broken_authored_shell_have_different_outcomes() {
    let assets = TestAssets::new();
    let path = assets.0.join(SHELL_PATH);
    fs::write(&path, b"broken prefab").unwrap();
    assert!(assets.build().is_err());
    fs::remove_file(assets.0.join(format!("{SHELL_PATH}.meta"))).unwrap();
    assert!(assets.build().is_err());
    fs::remove_file(path).unwrap();
    let scene = assets.build().unwrap();
    assert_eq!(scene.prefab_assets().count(), 0);
    assert_eq!(boxes(&scene), boxes(&create(SaveHandle::new()).unwrap().0));
}
