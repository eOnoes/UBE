use super::*;
use engine_scene::{
    PREFAB_FORMAT_VERSION, PrefabDocument, PrefabLibrary, PrefabMount, PrefabNode, PrefabNodeData,
};
use std::sync::Arc;

fn source() -> PrefabDocument {
    PrefabDocument {
        version: PREFAB_FORMAT_VERSION,
        id: "00000000000000000000000000000017".parse().unwrap(),
        nodes: vec![PrefabNode {
            key: "door".into(),
            name: "Door".into(),
            parent: None,
            data: PrefabNodeData {
                model: Some("b.glb".into()),
                ..Default::default()
            },
        }],
        mounts: Vec::new(),
    }
}
fn library(doc: &PrefabDocument) -> PrefabLibrary {
    let mut lib = PrefabLibrary::new(Arc::default());
    lib.insert(doc).unwrap();
    lib
}

#[test]
fn staged_prefab_reload_resolves_external_scene_files_waits_for_gpu_and_keeps_good_state_on_failure()
 {
    let mut f = Fixture::new();
    let assets = f.dir.join("assets");
    std::fs::create_dir(&assets).unwrap();
    for name in ["a.glb", "b.glb"] {
        std::fs::copy(f.dir.join(name), assets.join(name)).unwrap();
    }
    f.root = AssetRoot::discover(Some(&assets)).unwrap();
    create_metadata(&f.root, &[]).unwrap();
    let doc = source();
    let definition = assets.join("door.prefab.json");
    std::fs::write(&definition, serde_json::to_vec(&doc).unwrap()).unwrap();
    std::fs::write(
        assets.join("door.prefab.json.meta"),
        format!(
            r#"{{"id":"{}","importer":"prefab","settings":{{}}}}"#,
            doc.id
        ),
    )
    .unwrap();
    let mut r = f.runtime();
    let live = Fixture::scene("a.glb");
    r.live.sync(&live, &mut r.server);
    let mut sink = Sink::default();
    complete(&mut r, &mut sink);
    let old = r.live.entries.values().next().unwrap().handle.key();
    let mut candidate = Scene::new();
    let root = candidate
        .instantiate_prefab(
            &library(&doc).prepare(doc.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let member = candidate.prefab_member(root, "nodes/door").unwrap();
    candidate.set_local_transform(
        member.resolved(&candidate).unwrap(),
        Transform::default().with_translation([3., 0., 0.]),
    );
    let path = f.dir.join("editor.scene.json");
    assert!(!path.starts_with(f.root.path()));
    save_scene(&path, &candidate).unwrap();
    let registry = AssetRegistry::scan_legacy(&f.root).unwrap();
    let mut config = crate::AppConfig::new("External prefab scene").with_scene_path(&path);
    let startup = crate::live_runtime::initial_scene(&mut config, &f.root, &registry).unwrap();
    let state = startup.to_document().unwrap();
    assert!(state.prefabs[0].overrides["nodes/door"].contains_key("translation"));
    assert!(!state.prefabs[0].overrides["nodes/door"].contains_key("model_id"));
    r.begin_reload(f.root.clone(), path.clone()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while r.server.stats().pending == 0 {
        assert!(Instant::now() < deadline);
        assert!(r.poll_reload().is_none());
        thread::sleep(Duration::from_millis(1));
    }
    r.server.commit(
        CommitBudget {
            bytes: 0,
            time: Duration::from_millis(20),
        },
        &mut sink,
    );
    assert!(r.poll_reload().is_none());
    assert_eq!(r.live.entries.values().next().unwrap().handle.key(), old);
    complete(&mut r, &mut sink);
    let Some(ReloadOutcome::Ready { scene, .. }) = r.poll_reload() else {
        panic!("prefab candidate was not published")
    };
    assert_eq!(
        scene
            .local_transform(member.resolved(&scene).unwrap())
            .unwrap()
            .translation,
        [3., 0., 0.]
    );
    assert_eq!(scene.to_document().unwrap().prefabs.len(), 1);
    let good = r.live.entries.values().next().unwrap().handle.key();
    assert_ne!(good, old);
    let saved = candidate.to_document().unwrap();
    let a_metadata = assets.join("a.glb.meta");
    let a_original = std::fs::read(&a_metadata).unwrap();
    let old_a = r.registry.metadata("a.glb").unwrap().unwrap().id;
    for case in 0..4 {
        std::fs::write(&a_metadata, &a_original).unwrap();
        std::fs::write(&definition, serde_json::to_vec(&doc).unwrap()).unwrap();
        let mut bad = saved.clone();
        match case {
            0 => {
                let mut changed: serde_json::Value = serde_json::from_slice(&a_original).unwrap();
                changed["id"] = serde_json::json!("000000000000000000000000000000aa");
                std::fs::write(&a_metadata, serde_json::to_vec(&changed).unwrap()).unwrap();
                std::fs::write(&definition, b"invalid prefab").unwrap();
            }
            1 => {
                let mut cyclic = doc.clone();
                cyclic.mounts.push(PrefabMount {
                    key: "cycle".into(),
                    asset: doc.id,
                    parent: None,
                    transform: Transform::default(),
                });
                std::fs::write(&definition, serde_json::to_vec(&cyclic).unwrap()).unwrap();
            }
            2 => bad.prefabs[0].asset = "00000000000000000000000000000099".parse().unwrap(),
            3 => {
                bad.prefabs[0]
                    .overrides
                    .entry("nodes/door".into())
                    .or_default()
                    .insert("model_id".into(), serde_json::json!(doc.id));
            }
            _ => unreachable!(),
        }
        std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        r.begin_reload(f.root.clone(), path.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(Instant::now() < deadline);
            match r.poll_reload() {
                Some(ReloadOutcome::Rejected(_)) => break,
                Some(ReloadOutcome::Ready { .. }) => panic!("bad prefab was published: {case}"),
                None => thread::sleep(Duration::from_millis(1)),
            }
        }
        assert_eq!(r.live.entries.values().next().unwrap().handle.key(), good);
        assert!(r.registry.path(doc.id).is_some());
        assert_eq!(r.registry.metadata("a.glb").unwrap().unwrap().id, old_a);
    }
}

#[test]
fn derived_id_binding_updates_source_baselines_without_hiding_explicit_instance_ids() {
    let f = Fixture::new();
    let registry = AssetRegistry::scan(&f.root).unwrap();
    let a = registry.metadata("a.glb").unwrap().unwrap().id;
    let b = registry.metadata("b.glb").unwrap().unwrap().id;
    let mut doc = source();
    doc.nodes[0].data.model = Some("a.glb".into());
    let tree = library(&doc).prepare(doc.id).unwrap();
    for explicit in [false, true] {
        let mut scene = Scene::new();
        let root = scene
            .instantiate_prefab(&tree, Transform::default(), None)
            .unwrap();
        let member = scene
            .prefab_member(root, "nodes/door")
            .unwrap()
            .resolved(&scene)
            .unwrap();
        if explicit {
            scene.set_model(
                member,
                Some(ModelReference::new("a.glb").unwrap().with_id(b)),
            );
        }
        enrich_scene(&mut scene, &registry).unwrap();
        assert_eq!(
            scene.model(member).unwrap().id(),
            Some(if explicit { b } else { a })
        );
        let saved = scene.to_document().unwrap();
        if explicit {
            assert_eq!(
                saved.prefabs[0].overrides["nodes/door"]["model_id"],
                serde_json::json!(b)
            );
        } else {
            assert!(saved.prefabs[0].overrides.is_empty());
        }
    }
    let mut other = doc.nodes[0].clone();
    other.key = "other".into();
    other.data.model = Some("b.glb".into());
    doc.nodes.push(other);
    let mut scene = Scene::new();
    scene
        .instantiate_prefab(
            &library(&doc).prepare(doc.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let before = scene.to_document().unwrap();
    let mut calls = 0;
    let result = scene.enrich_prefab_reference_ids(|_| {
        calls += 1;
        if calls == 2 { Err(()) } else { Ok(Some(a)) }
    });
    assert!(result.is_err());
    assert_eq!(calls, 2);
    assert_eq!(scene.to_document().unwrap(), before);
}
