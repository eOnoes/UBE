use engine::{
    AssetId, BoxCollider, ComponentRegistry, PREFAB_FORMAT_VERSION, PersistentId, PrefabDocument,
    PrefabLibrary, PrefabNode, PrefabNodeData,
};
use std::sync::Arc;

#[test]
fn game_can_prepare_portable_prefab_data_using_only_the_public_facade() {
    let asset: AssetId = "00000000000000000000000000000017".parse().unwrap();
    let mut library = PrefabLibrary::new(Arc::new(ComponentRegistry::new()));
    library
        .insert(&PrefabDocument {
            version: PREFAB_FORMAT_VERSION,
            id: asset,
            nodes: vec![PrefabNode {
                key: "door-frame".into(),
                name: "Front entrance".into(),
                parent: None,
                data: PrefabNodeData {
                    collider: Some(BoxCollider::new([1., 2., 0.1]).unwrap()),
                    ..Default::default()
                },
            }],
            mounts: Vec::new(),
        })
        .unwrap();
    let tree = library.prepare(asset).unwrap();
    assert_eq!(tree.nodes().len(), 1);
    assert_eq!(
        tree.node("nodes/door-frame")
            .unwrap()
            .data()
            .collider
            .unwrap()
            .half_extents(),
        [1., 2., 0.1]
    );
    let instance = PersistentId::new(9007199254740993).unwrap();
    assert_eq!(
        tree.persistent_ids(instance).unwrap()["nodes/door-frame"],
        PersistentId::prefab_child(instance, "nodes/door-frame").unwrap()
    );
}
