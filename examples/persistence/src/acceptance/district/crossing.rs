use super::*;
use std::collections::BTreeMap;

fn view(scene: &Scene, root: &AssetRoot, out: &Path, name: &str) -> Vec<u8> {
    let config = AppConfig::new("Depot Row cell crossing")
        .with_asset_root(root.path())
        .with_scene(scene.clone())
        .with_development_cook_cache(None)
        .without_audio();
    let mut host = GameHost::new(config, [-4., 1., -4.9]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let pixels = wide(&mut host, out, name);
    finish(host);
    pixels
}

// Runtime slots and local file indices depend on arrival order. Compare every
// authored field and parent using persistent identity, then render both worlds
// with the same submission order to isolate any actual content change.
fn canonical_document(scene: &Scene) -> SceneDocument {
    let mut doc = scene.to_document().unwrap();
    doc.entities.sort_by_key(|row| row.persistent_id.unwrap());
    let ids: BTreeMap<_, _> = doc
        .entities
        .iter()
        .enumerate()
        .map(|(index, row)| (row.id, u32::try_from(index).unwrap()))
        .collect();
    for row in &mut doc.entities {
        row.id = ids[&row.id];
        row.parent = row.parent.map(|id| ids[&id]);
    }
    doc.prefabs.sort_by_key(|record| record.root);
    doc
}

fn pixel_difference(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len());
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count()
}
fn partition(scene: &mut Scene, manifest: &DistrictManifest) -> Vec<WorldCell> {
    let anchors = [
        scene.spawn(Transform::default()),
        scene.spawn(Transform::default()),
    ];
    for reference in manifest
        .buildings
        .iter()
        .chain(&manifest.props)
        .chain(&manifest.functional_containers)
    {
        let entity = reference.resolved(scene).unwrap();
        if scene.parent(entity).is_none() {
            let east = scene.local_transform(entity).unwrap().translation[0] >= 0.;
            scene
                .set_parent(entity, Some(anchors[usize::from(east)]))
                .unwrap();
        }
    }
    let ids = anchors.map(|e| scene.persistent_id(e).unwrap());
    ids.into_iter()
        .zip([[-1, 0], [0, 0]])
        .map(|(root, grid)| WorldCell {
            root,
            grid,
            scene: scene.unload_cell(root).unwrap(),
        })
        .collect()
}
mod walking;
#[test]
#[ignore = "two-cell authored neighborhood with real prefab assets, save archive and offscreen GPU captures"]
fn depot_row_crossing_preserves_dormant_edits_and_neighbor_handles() {
    let out = output();
    let root = source_with_prop(&out);
    let (mut scene, _, manifest) = district::create(&root, SaveHandle::new()).unwrap();
    let blueprints: BTreeMap<_, _> = [PREFAB_PATH, district::PROP_PATH]
        .into_iter()
        .map(|path| {
            let bp = load_prefab_blueprint(
                &root,
                &ResourceReference {
                    path: path.into(),
                    id: None,
                },
                scene.component_registry().clone(),
            )
            .unwrap();
            (bp.asset(), Arc::new(bp))
        })
        .collect();
    let cells = partition(&mut scene, &manifest);
    let grids = [[-1, 0], [0, 0]];
    let mut stream = WorldStreamer::new(&mut scene, cells, 16., 0, 1).unwrap();
    let west = [-4., 0.];
    let east = [4., 0.];
    assert_eq!(
        stream.advance(&mut scene, west, &blueprints).unwrap(),
        Some(CellTransition::Loaded(grids[0]))
    );
    let building = manifest.buildings[0].resolved(&scene).unwrap();
    let door = scene.prefab_member(building, "nodes/door").unwrap();
    let live = door.resolved(&scene).unwrap();
    let open = scene.local_transform(live).unwrap().with_rotation_y(1.4);
    scene.try_set_local_transform(live, open).unwrap();
    let placed = scene.spawn(Transform::default().with_translation([0., 1., 1.]));
    scene.set_model(
        placed,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    scene.set_parent(placed, Some(live)).unwrap();
    let placed_ref = scene.entity_ref(placed).unwrap();
    let loot = manifest.functional_containers[0].resolved(&scene).unwrap();
    scene.component_mut::<Container>(loot).unwrap().supplies = 3;
    assert_eq!(
        stream.advance(&mut scene, east, &blueprints).unwrap(),
        Some(CellTransition::Loaded(grids[1]))
    );
    let neighbor = manifest.functional_containers[1].resolved(&scene).unwrap();
    assert_eq!(stream.advance(&mut scene, east, &blueprints).unwrap(), None);
    let expected = canonical_document(&scene);
    let canonical_scene =
        Scene::from_document_with_prefab_blueprints(&expected, registry().unwrap(), &blueprints)
            .unwrap();
    let canonical_before = view(&canonical_scene, &root, &out, "both-edited-canonical");
    let both = view(&scene, &root, &out, "both-edited");
    assert!(
        stream.advance(&mut scene, [16., 0.], &blueprints).unwrap()
            == Some(CellTransition::Unloaded(grids[0]))
    );
    assert_eq!(
        manifest.functional_containers[1].resolved(&scene),
        Some(neighbor)
    );
    assert!(
        scene
            .component::<Container>(neighbor)
            .unwrap()
            .partner
            .resolved(&scene)
            .is_none()
    );
    assert!(door.resolved(&scene).is_none() && placed_ref.resolved(&scene).is_none());
    let unloaded_difference = pixel_difference(&view(&scene, &root, &out, "west-unloaded"), &both);
    assert!(unloaded_difference > 0);
    let archive = out.join("world-cells.json");
    fs::write(
        &archive,
        serde_json::to_vec(&stream.snapshot(&scene).unwrap()).unwrap(),
    )
    .unwrap();
    let before_retry = scene.to_document().unwrap();
    assert!(stream.advance(&mut scene, west, &BTreeMap::new()).is_err());
    assert_eq!(scene.to_document().unwrap(), before_retry);
    assert_eq!(
        stream.advance(&mut scene, west, &blueprints).unwrap(),
        Some(CellTransition::Loaded(grids[0]))
    );
    assert_eq!(
        manifest.functional_containers[1].resolved(&scene),
        Some(neighbor)
    );
    assert_eq!(
        scene
            .component::<Container>(neighbor)
            .unwrap()
            .partner
            .resolved(&scene),
        manifest.functional_containers[0].resolved(&scene)
    );
    drop((stream, scene));
    let (base, cells): (SceneDocument, Vec<WorldCell>) =
        serde_json::from_slice(&fs::read(&archive).unwrap()).unwrap();
    let mut restored = Scene::from_document_with_registry(&base, registry().unwrap()).unwrap();
    let mut stream = WorldStreamer::new(&mut restored, cells, 16., 0, 1).unwrap();
    for point in [east, west] {
        stream.advance(&mut restored, point, &blueprints).unwrap();
    }
    let restored_door = door.resolved(&restored).unwrap();
    assert_eq!(restored.local_transform(restored_door).unwrap(), open);
    assert_eq!(
        restored.parent(placed_ref.resolved(&restored).unwrap()),
        Some(restored_door)
    );
    assert_eq!(
        restored
            .component::<Container>(
                manifest.functional_containers[0]
                    .resolved(&restored)
                    .unwrap()
            )
            .unwrap()
            .supplies,
        3
    );
    assert!(manifest.added_barricade.resolved(&restored).is_some());
    assert!(manifest.removed_member.resolved(&restored).is_none());
    assert_eq!(restored.prefab_assets().count(), 24);
    let restored_view = view(&restored, &root, &out, "both-restored");
    let actual = canonical_document(&restored);
    assert_eq!(actual, expected);
    let canonical_scene =
        Scene::from_document_with_prefab_blueprints(&actual, registry().unwrap(), &blueprints)
            .unwrap();
    let canonical_after = view(&canonical_scene, &root, &out, "both-restored-canonical");
    assert_eq!(pixel_difference(&canonical_before, &canonical_after), 0);
    let raw_diff = pixel_difference(&restored_view, &both);
    // Different draw order can break ties at overlapping building surfaces.
    // Check this against the actual effect of reordering this same scene.
    let before_reorder = pixel_difference(&both, &canonical_before);
    let after_reorder = pixel_difference(&restored_view, &canonical_after);
    for ((actual, original), reordered) in restored_view
        .as_chunks::<4>()
        .0
        .iter()
        .zip(both.as_chunks::<4>().0.iter())
        .zip(canonical_before.as_chunks::<4>().0.iter())
    {
        assert!(
            actual == original || actual == reordered,
            "new color after cell restoration"
        );
    }
    fs::write(out.join("crossing-report.json"),serde_json::to_vec_pretty(&json!({
        "prefab_instances":24,"canonical_scene_equal":true,"canonical_pixel_difference":0,
        "direct_pixel_difference":raw_diff,"pixels":both.len()/4,
        "pixels_changed_by_unload":unloaded_difference,"before_draw_order_difference":before_reorder,"after_draw_order_difference":after_reorder,
        "cross_cell_reference_restored":true,"failed_arrival_preserved_neighbor":true
    })).unwrap()).unwrap();
    println!("DISTRICT_CROSSING {}", out.display());
}
