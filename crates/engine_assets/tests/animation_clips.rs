use engine_assets::{
    AssetRoot,
    animation::{TransformSample, load_gltf_clips},
    rig::load_animated_gltf,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const FIXTURE: &str = include_str!("fixtures/transform-clips.gltf");

#[cfg(feature = "pack-build")]
#[test]
fn shipped_pack_reconstructs_two_skins_and_three_interpolation_modes_without_sources() {
    use engine_assets::{AssetRegistry, pack_builder::build_pack};
    let source_dir = Fixture::new();
    let product = Fixture::new();
    let mut rig: Value = serde_json::from_str(include_str!("fixtures/two-skins.gltf")).unwrap();
    let curves: Value = serde_json::from_str(FIXTURE).unwrap();
    let views = rig["bufferViews"].as_array().unwrap().len();
    let accessors = rig["accessors"].as_array().unwrap().len();
    rig["buffers"]
        .as_array_mut()
        .unwrap()
        .push(curves["buffers"][0].clone());
    for mut view in curves["bufferViews"].as_array().unwrap().clone() {
        view["buffer"] = json!(1);
        rig["bufferViews"].as_array_mut().unwrap().push(view);
    }
    for mut accessor in curves["accessors"].as_array().unwrap().clone() {
        accessor["bufferView"] = json!(views + accessor["bufferView"].as_u64().unwrap() as usize);
        rig["accessors"].as_array_mut().unwrap().push(accessor);
    }
    let mut clip = curves["animations"][0].clone();
    for sampler in clip["samplers"].as_array_mut().unwrap() {
        for key in ["input", "output"] {
            sampler[key] = json!(accessors + sampler[key].as_u64().unwrap() as usize);
        }
    }
    for ch in clip["channels"].as_array_mut().unwrap() {
        ch["target"]["node"] = json!(4);
    }
    rig["animations"][0]["extras"] = json!({"ube_markers":[
        {"phase":0.375,"name":"grab.handle"},{"phase":1.0,"name":"latch"}
    ],"source_editor":"test"});
    rig["animations"].as_array_mut().unwrap().push(clip);
    fs::write(
        source_dir.0.join("actor.gltf"),
        serde_json::to_vec(&rig).unwrap(),
    )
    .unwrap();
    let root = source_dir.root();
    let source = load_animated_gltf(&root, "actor.gltf").unwrap();
    engine_assets::create_metadata(&root, &[]).unwrap();
    let meta = source_dir.0.join("actor.gltf.meta");
    let mut metadata: Value = serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
    metadata["settings"]["cook"] = json!({"animation_sample_rate":48});
    fs::write(meta, serde_json::to_vec(&metadata).unwrap()).unwrap();
    let registry = AssetRegistry::scan_legacy(&root).unwrap();
    let pack = product.0.join("assets.pak");
    build_pack(
        &root,
        &registry,
        &product.0.join("cache"),
        &mut fs::File::create(&pack).unwrap(),
    )
    .unwrap();
    drop(source_dir);
    let shipped = AssetRoot::discover(Some(&pack)).unwrap();
    let model = load_animated_gltf(&shipped, "actor.gltf").unwrap();
    assert_eq!(model.clips().len(), 2);
    use engine_assets::rig::playback::{Animator, Playback, PlaybackMode};
    for rig in [&source, &model] {
        let mut actor = Animator::new(Playback::clip("Reach", PlaybackMode::Loop));
        let frame = rig.step_animator(&mut actor, 3.).unwrap();
        assert_eq!(
            frame
                .markers
                .iter()
                .map(|hit| (hit.name.as_str(), hit.offset_seconds))
                .collect::<Vec<_>>(),
            [("grab.handle", 0.75), ("latch", 2.), ("grab.handle", 2.75)]
        );
        let mut restored: Animator =
            serde_json::from_slice(&serde_json::to_vec(&actor).unwrap()).unwrap();
        let next = rig.step_animator(&mut restored, 1.).unwrap();
        assert_eq!(next.markers.len(), 1);
        assert_eq!(next.markers[0].name, "latch");
        assert_eq!(next.markers[0].offset_seconds, 1.);
    }
    for (clip_id, clip) in source.clips().iter().enumerate() {
        assert_eq!(model.clips()[clip_id].name, clip.name);
        for t in [0., 1., 1.133, 2., 2.9999, 3., 4.] {
            let expected = source.sample_pose(Some(clip_id), t).unwrap();
            let actual = model.sample_pose(Some(clip_id), t).unwrap();
            for node in 0..source.geometry().graph.nodes().len() {
                assert!(
                    actual
                        .node_world(node)
                        .unwrap()
                        .abs_diff_eq(expected.node_world(node).unwrap(), 0.002)
                );
                if let Some(skin) = source.skin(node) {
                    assert_eq!(model.skin(node).unwrap().joints, skin.joints);
                    for (a, b) in model
                        .joint_palette(&actual, node)
                        .unwrap()
                        .iter()
                        .zip(source.joint_palette(&expected, node).unwrap())
                    {
                        assert!(a.abs_diff_eq(b, 0.002));
                    }
                }
            }
        }
    }
    let bytes = shipped.read_limited("actor.gltf", 1024 * 1024).unwrap();
    let decode = |b: &[u8]| engine_assets::model_codec::decode_model(b, 1024 * 1024);
    assert_eq!(&bytes[8..12], &5u32.to_le_bytes());
    let cooked = decode(&bytes).unwrap();
    assert_eq!(cooked.animation.as_ref().unwrap().sample_rate, 48);
    assert!(cooked.into_static().is_err());
    let mut corrupt = bytes.to_vec();
    corrupt.pop();
    assert!(decode(&corrupt).is_err());
    // Rehash malformed fields so validation reaches the payload itself.
    use sha2::{Digest, Sha256};
    let marker_name = bytes
        .windows(b"grab.handle".len())
        .position(|b| b == b"grab.handle")
        .unwrap();
    let mut bad = bytes.to_vec();
    bad[marker_name - 12..marker_name - 4].copy_from_slice(&f64::NAN.to_le_bytes());
    let hash = Sha256::digest(&bad[48..]);
    bad[16..48].copy_from_slice(&hash);
    assert!(decode(&bad).err().unwrap().contains("animation markers"));
    let geom = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    for (pos, value) in [
        (48 + geom, 0),
        (52 + geom, u32::MAX),
        (bytes.len() - 4, f32::NAN.to_bits()),
    ] {
        let mut bad = bytes.to_vec();
        bad[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
        let hash = Sha256::digest(&bad[48..]);
        bad[16..48].copy_from_slice(&hash);
        assert!(decode(&bad).is_err());
    }
}

#[test]
fn pre_marker_v4_model_still_plays_its_original_unmarked_clip() {
    use engine_assets::rig::playback::{Animator, Playback, PlaybackMode};
    let bytes = include_bytes!("fixtures/model-v4-animated.ubem");
    let model = engine_assets::model_codec::decode_model(bytes, 1024 * 1024)
        .unwrap()
        .into_animated()
        .unwrap();
    assert_eq!(model.clips().len(), 1);
    assert!(model.clips()[0].markers.is_empty());
    let mut actor = Animator::new(Playback::clip("Reach", PlaybackMode::Once));
    let frame = model.step_animator(&mut actor, 2.).unwrap();
    assert!(frame.markers.is_empty());
    assert_eq!(frame.completions.len(), 1);
    assert_eq!(actor.current.phase, 1.);
}

#[test]
fn clip_marker_import_validates_only_the_engine_owned_field() {
    let source = Fixture::new();
    let mut doc: Value = serde_json::from_str(FIXTURE).unwrap();
    for extras in [
        json!({"ube_markers":[{"phase":0.0,"name":"early"}]}),
        json!({"ube_markers":[{"phase":0.5,"name":"x"},{"phase":0.5,"name":"x"}]}),
        json!({"ube_markers":[{"phase":0.8,"name":"b"},{"phase":0.2,"name":"a"}]}),
        json!({"ube_markers":vec![json!({"phase":1,"name":"end"});65]}),
        json!({"ube_markers":"step"}),
    ] {
        doc["animations"][0]["extras"] = extras;
        fs::write(
            source.0.join("actor.gltf"),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
        assert!(
            load_gltf_clips(&source.root(), "actor.gltf")
                .unwrap_err()
                .to_string()
                .contains("marker")
        );
    }
    for extras in [
        json!("editor tag"),
        json!(["foreign"]),
        json!({"foreign":{"ube_markers":false}}),
    ] {
        doc["animations"][0]["extras"] = extras;
        fs::write(
            source.0.join("actor.gltf"),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
        assert!(
            load_gltf_clips(&source.root(), "actor.gltf").unwrap()[0]
                .markers
                .is_empty()
        );
    }
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ube-animation-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn root(&self) -> AssetRoot {
        AssetRoot::discover(Some(&self.0)).unwrap()
    }
}

#[test]
fn two_skins_share_geometry_but_apply_distinct_palettes_and_independent_poses() {
    use glam::Vec3;
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let root = AssetRoot::discover(Some(&folder)).unwrap();
    let model = load_animated_gltf(&root, "two-skins.gltf").unwrap();
    let geometry = model.geometry();
    assert_eq!(geometry.meshes.len(), 1);
    assert_eq!(geometry.graph.instances().len(), 3);
    let a = geometry.graph.node_named("Mesh A").unwrap();
    let b = geometry.graph.node_named("Mesh B").unwrap();
    let rigid = geometry.graph.node_named("Rigid instance").unwrap();
    let arm = geometry.graph.node_named("Arm").unwrap();
    let hand = geometry.graph.node_named("Hand").unwrap();
    assert_eq!(model.skin(a).unwrap().joints, [hand, arm]);
    assert_eq!(model.skin(b).unwrap().joints, [arm, hand]);
    assert!(model.skin(rigid).is_none());
    let bind = model.sample_pose(None, 0.).unwrap();
    let reach = model.sample_pose(Some(0), 1.).unwrap();
    let bind_palette = model.joint_palette(&bind, a).unwrap();
    let moved = model.joint_palette(&reach, a).unwrap();
    assert!(
        bind_palette
            .iter()
            .all(|matrix| matrix.abs_diff_eq(glam::Mat4::IDENTITY, 1e-6))
    );
    assert_eq!(
        bind.node_world(a).unwrap().transform_point3(Vec3::ZERO),
        Vec3::X * 30.
    );
    assert_eq!(
        reach.node_world(hand).unwrap().transform_point3(Vec3::ZERO),
        Vec3::new(11., 5., 0.)
    );
    let weights = model.influences(0).unwrap();
    let positions: Vec<_> = weights
        .iter()
        .zip(&geometry.meshes[0].vertices)
        .map(|(w, v)| {
            w.joints
                .iter()
                .zip(w.weights)
                .map(|(j, weight)| {
                    moved[usize::from(*j)].transform_point3(Vec3::from_array(v.position)) * weight
                })
                .sum::<Vec3>()
        })
        .collect();
    assert!(positions[0].abs_diff_eq(Vec3::Y * (128. / 255.), 1e-6));
    assert_eq!(positions[1], Vec3::new(1., 1., 0.));
    assert_eq!(positions[2], Vec3::Y);
    let other_palette = model.joint_palette(&reach, b).unwrap();
    assert_eq!(
        other_palette[0].transform_point3(Vec3::ZERO),
        Vec3::new(11., 2., 0.)
    );
    assert_eq!(
        other_palette[1].transform_point3(Vec3::ZERO),
        Vec3::new(11., 5., 0.)
    );
    assert_eq!(model.joint_palette(&bind, a).unwrap(), bind_palette);
    assert!(model.joint_palette(&reach, rigid).is_err());
    let other = load_animated_gltf(&root, "two-skins.gltf").unwrap();
    assert!(other.joint_palette(&reach, a).is_err());
}

#[test]
fn flat_faces_preserve_corner_weights_and_support_nonindexed_triangles() {
    let temp = Fixture::new();
    let mut doc: Value = serde_json::from_str(include_str!("fixtures/two-skins.gltf")).unwrap();
    let attributes = &mut doc["meshes"][0]["primitives"][0]["attributes"];
    attributes.as_object_mut().unwrap().remove("NORMAL");
    let uri = doc["buffers"][0]["uri"].as_str().unwrap();
    let mut bytes = base64::decode(uri.split_once(',').unwrap().1).unwrap();
    let offset = bytes.len();
    for i in [1_u16, 2, 0, 2, 1, 0] {
        bytes.extend(i.to_le_bytes());
    }
    doc["accessors"][2]["count"] = json!(6);
    doc["bufferViews"][2] = json!({"buffer":0,"byteOffset":offset,"byteLength":12});
    doc["buffers"][0] = json!({"byteLength":bytes.len(),"uri":"skin.bin"});
    fs::write(temp.0.join("skin.bin"), bytes).unwrap();
    for indexed in [true, false] {
        if !indexed {
            doc["meshes"][0]["primitives"][0]
                .as_object_mut()
                .unwrap()
                .remove("indices");
        }
        fs::write(temp.0.join("skin.gltf"), serde_json::to_vec(&doc).unwrap()).unwrap();
        let model = load_animated_gltf(&temp.root(), "skin.gltf").unwrap();
        let mesh = &model.geometry().meshes[0];
        let weights = model.influences(0).unwrap();
        let count = if indexed { 6 } else { 3 };
        assert_eq!(mesh.indices, (0..count as u32).collect::<Vec<_>>());
        assert_eq!(weights.len(), count);
        for (i, (v, w)) in mesh.vertices.iter().zip(weights).enumerate() {
            assert_eq!(v.normal, [0., 0., if i < 3 { 1. } else { -1. }]);
            let expected = match v.position {
                [1., 0., 0.] => 1.,
                [0., 1., 0.] => 0.,
                [0., 0., 0.] => 128. / 255.,
                _ => panic!("unexpected position"),
            };
            assert!((w.weights[0] - expected).abs() < 1e-6);
        }
    }
}

#[test]
fn rejects_invalid_rig_bindings_and_attributes() {
    let temp = Fixture::new();
    let base: Value = serde_json::from_str(include_str!("fixtures/two-skins.gltf")).unwrap();
    for (case, expected) in [
        ("duplicate joint", "hierarchy"),
        ("wrong skeleton", "hierarchy"),
        ("missing weights", "WEIGHTS_0"),
        ("small second skin", "joint index"),
        ("short bind accessor", "inverse bind"),
        ("extra influences", "four skin influences"),
        ("bad integer weights", "skin attribute"),
        ("bad weight sum", "skin weights"),
        ("joint outside scene", "outside the selected scene"),
    ] {
        let mut doc = base.clone();
        match case {
            "duplicate joint" => doc["skins"][0]["joints"] = json!([4, 4]),
            "wrong skeleton" => doc["skins"][0]["skeleton"] = json!(1),
            "missing weights" => {
                doc["meshes"][0]["primitives"][0]["attributes"]
                    .as_object_mut()
                    .unwrap()
                    .remove("WEIGHTS_0");
            }
            "small second skin" => doc["skins"][1]["joints"] = json!([4]),
            "short bind accessor" => doc["accessors"][5]["count"] = json!(1),
            "extra influences" => {
                doc["meshes"][0]["primitives"][0]["attributes"]["WEIGHTS_1"] = json!(4)
            }
            "bad integer weights" => doc["accessors"][4]["normalized"] = json!(false),
            "bad weight sum" => {
                let buf = &doc["buffers"][0]["uri"]
                    .as_str()
                    .unwrap()
                    .split_once(',')
                    .unwrap()
                    .1;
                let mut bytes = base64::decode(buf).unwrap();
                let offset = doc["bufferViews"][4]["byteOffset"].as_u64().unwrap() as usize;
                bytes[offset..offset + 4].fill(0);
                doc["buffers"][0]["uri"] = json!(format!(
                    "data:application/octet-stream;base64,{}",
                    base64::encode(bytes)
                ));
            }
            "joint outside scene" => {
                doc["nodes"].as_array_mut().unwrap().push(json!({}));
                doc["skins"][0]["joints"][0] = json!(8);
            }
            _ => unreachable!(),
        }
        fs::write(
            temp.0.join("invalid.gltf"),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
        let err = load_animated_gltf(&temp.root(), "invalid.gltf")
            .unwrap_err()
            .to_string();
        assert!(err.contains(expected), "{case}: {err}");
    }
}

#[test]
fn cooking_snapshot_tracks_selected_skin_and_animation_buffers() {
    use engine_assets::{
        AssetRegistry, cook_cache::CookSnapshot, rig::load_animated_gltf_snapshot,
    };
    let temp = Fixture::new();
    let mut doc: Value = serde_json::from_str(include_str!("fixtures/two-skins.gltf")).unwrap();
    let bytes = base64::decode(
        doc["buffers"][0]["uri"]
            .as_str()
            .unwrap()
            .split_once(',')
            .unwrap()
            .1,
    )
    .unwrap();
    // Matrix and motion data live in files independent of mesh data.
    let mut buffers = vec![];
    for (label, views) in [
        ("geometry.bin", 0..5),
        ("bind.bin", 5..6),
        ("keys.bin", 6..8),
    ] {
        let mut data = Vec::new();
        for i in views {
            let view = &mut doc["bufferViews"][i];
            let start = view["byteOffset"].as_u64().unwrap() as usize;
            let len = view["byteLength"].as_u64().unwrap() as usize;
            data.resize(data.len().next_multiple_of(4), 0);
            view["buffer"] = json!(buffers.len());
            view["byteOffset"] = json!(data.len());
            data.extend_from_slice(&bytes[start..start + len]);
        }
        fs::write(temp.0.join(label), &data).unwrap();
        buffers.push(json!({"uri":label,"byteLength":data.len()}));
    }
    buffers.push(json!({"uri":"unused.bin","byteLength":24}));
    doc["buffers"] = json!(buffers);
    doc["nodes"].as_array_mut().unwrap().push(json!({}));
    doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":3,"byteLength":24}));
    doc["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":8,"count":2,"componentType":5126,"type":"VEC3"}));
    doc["animations"].as_array_mut().unwrap().push(json!({"channels":[{"sampler":0,"target":{"node":8,"path":"translation"}}],"samplers":[{"input":6,"output":8}]}));
    fs::write(temp.0.join("rig.gltf"), serde_json::to_vec(&doc).unwrap()).unwrap();
    let root = temp.root();
    engine_assets::create_metadata(&root, &[]).unwrap();
    let registry = AssetRegistry::scan_legacy(&root).unwrap();
    let capture = || {
        CookSnapshot::capture_selected_model(
            &root,
            &registry,
            "rig.gltf",
            json!({}),
            "rig-test",
            Default::default(),
        )
        .unwrap()
    };
    let original = capture();
    assert!(original.input("bind.bin").is_some());
    assert!(original.input("keys.bin").is_some());
    assert!(original.input("unused.bin").is_none());
    let key_path = temp.0.join("keys.bin");
    let mut keys = fs::read(&key_path).unwrap();
    let end_y = doc["bufferViews"][7]["byteOffset"].as_u64().unwrap() as usize + 16;
    keys[end_y..end_y + 4].copy_from_slice(&5_f32.to_le_bytes());
    fs::write(&key_path, keys).unwrap();
    let revised = capture();
    assert_ne!(original.key(), revised.key());
    fs::remove_file(key_path).unwrap();
    fs::remove_file(temp.0.join("bind.bin")).unwrap();
    for (snapshot, height) in [(&original, 6.), (&revised, 8.)] {
        let model = load_animated_gltf_snapshot(snapshot, 1024 * 1024).unwrap();
        assert_eq!(model.clips().len(), 1);
        let hand = model.geometry().graph.node_named("Hand").unwrap();
        let pose = model.sample_pose(Some(0), 2.).unwrap();
        assert_eq!(pose.node_world(hand).unwrap().w_axis.y, height);
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn source() -> (Value, Vec<u8>) {
    let mut doc: Value = serde_json::from_str(FIXTURE).unwrap();
    let uri = doc["buffers"][0]["uri"].take();
    let bytes = base64::decode(uri.as_str().unwrap().split_once(',').unwrap().1).unwrap();
    doc["buffers"][0].as_object_mut().unwrap().remove("uri");
    (doc, bytes)
}
fn glb(doc: &Value, bytes: &[u8]) -> Vec<u8> {
    let mut metadata = serde_json::to_vec(doc).unwrap();
    metadata.resize(metadata.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    for n in [
        2,
        (28 + metadata.len() + bytes.len()) as u32,
        metadata.len() as u32,
        0x4e4f534a,
    ] {
        out.extend(n.to_le_bytes());
    }
    out.extend(metadata);
    out.extend((bytes.len() as u32).to_le_bytes());
    out.extend(0x004e4942_u32.to_le_bytes());
    out.extend(bytes);
    out
}

fn check(root: &AssetRoot, name: &str) {
    let clips = load_gltf_clips(root, name).unwrap();
    assert_eq!(clips.len(), 1);
    let clip = &clips[0];
    assert_eq!(clip.name.as_deref(), Some("Transform check"));
    assert_eq!(clip.duration_seconds, 3.);
    assert_eq!(clip.channels.len(), 3);
    let [translation, rotation, scale] = &clip.channels[..] else {
        unreachable!()
    };
    assert_eq!(translation.node_index(), 0);
    assert_eq!(
        translation.sample(-5.).unwrap(),
        TransformSample::Translation([0.; 3])
    );
    // The two-second interval scales the outgoing tangent before interpolation.
    assert_eq!(
        translation.sample(2.).unwrap(),
        TransformSample::Translation([2., 0., 0.])
    );
    assert_eq!(
        translation.sample(9.).unwrap(),
        TransformSample::Translation([2., 0., 0.])
    );
    let TransformSample::Rotation(q) = rotation.sample(2.).unwrap() else {
        panic!()
    };
    let turned = glam::Quat::from_array(q) * glam::Vec3::X;
    assert!((turned - glam::Vec3::new(0.5_f32.sqrt(), 0.5_f32.sqrt(), 0.)).length() < 1e-5);
    assert_eq!(
        scale.sample(2.999).unwrap(),
        TransformSample::Scale([1.; 3])
    );
    assert_eq!(
        scale.sample(3.).unwrap(),
        TransformSample::Scale([2., 3., 4.])
    );
    assert!(scale.sample(f32::NAN).is_err());
}

#[test]
fn data_uri_external_buffer_and_glb_sample_identical_transform_channels() {
    let fixture_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    check(
        &AssetRoot::discover(Some(&fixture_dir)).unwrap(),
        "transform-clips.gltf",
    );
    let temp = Fixture::new();
    let (mut doc, bytes) = source();
    doc["animations"][0]["extras"] = json!({"ube_markers":[{"phase":0.625,"name":"contact"}]});
    fs::write(temp.0.join("binary.glb"), glb(&doc, &bytes)).unwrap();
    let clips = load_gltf_clips(&temp.root(), "binary.glb").unwrap();
    assert_eq!(clips[0].markers.len(), 1);
    assert_eq!(clips[0].markers[0].phase, 0.625);
    assert_eq!(clips[0].markers[0].name, "contact");
    check(&temp.root(), "binary.glb");
    doc["buffers"][0]["uri"] = json!("keys.bin");
    fs::write(temp.0.join("keys.bin"), bytes).unwrap();
    fs::write(
        temp.0.join("external.gltf"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    check(&temp.root(), "external.gltf");
}

#[test]
fn malformed_channel_data_fails_before_playback() {
    let temp = Fixture::new();
    let (original, keys) = source();
    for case in [
        "time order",
        "key count",
        "zero quaternion",
        "duplicate target",
        "short buffer",
    ] {
        let mut doc = original.clone();
        let mut bytes = keys.clone();
        match case {
            "time order" => bytes[4..8].copy_from_slice(&0.5_f32.to_le_bytes()),
            "key count" => doc["accessors"][1]["count"] = json!(5),
            "zero quaternion" => bytes[80..96].fill(0),
            "duplicate target" => {
                doc["animations"][0]["channels"][2]["target"]["path"] = json!("translation")
            }
            "short buffer" => {
                bytes.pop();
            }
            _ => unreachable!(),
        }
        doc["buffers"][0]["uri"] = json!("keys.bin");
        fs::write(temp.0.join("keys.bin"), bytes).unwrap();
        fs::write(temp.0.join("bad.gltf"), serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(load_gltf_clips(&temp.root(), "bad.gltf").is_err(), "{case}");
    }
}

#[test]
fn cubic_quaternion_normalizes_values_and_rejects_zero_midpoint() {
    let temp = Fixture::new();
    for sign in [1., -1.] {
        let (mut doc, mut bytes) = source();
        let offset = bytes.len();
        for v in [
            [0.; 4],
            [0., 0., 0., 1.],
            [0.; 4],
            [0.; 4],
            if sign > 0. {
                [0., 0., 1., 0.]
            } else {
                [0., 0., 0., -1.]
            },
            [0.; 4],
        ] {
            for component in v {
                bytes.extend(f32::to_le_bytes(component));
            }
        }
        doc["buffers"][0]["byteLength"] = json!(bytes.len());
        doc["bufferViews"][2] = json!({"buffer":0, "byteOffset":offset, "byteLength":96});
        doc["accessors"][2]["count"] = json!(6);
        doc["animations"][0]["samplers"][1]["interpolation"] = json!("CUBICSPLINE");
        fs::write(temp.0.join("spline.glb"), glb(&doc, &bytes)).unwrap();
        let clips = load_gltf_clips(&temp.root(), "spline.glb").unwrap();
        let sample = clips[0].channels[1].sample(2.);
        if sign < 0. {
            assert!(sample.is_err());
        } else {
            let TransformSample::Rotation(q) = sample.unwrap() else {
                panic!()
            };
            assert!((q[2] - 0.5_f32.sqrt()).abs() < 1e-6);
            assert!((q[3] - 0.5_f32.sqrt()).abs() < 1e-6);
        }
    }
}
