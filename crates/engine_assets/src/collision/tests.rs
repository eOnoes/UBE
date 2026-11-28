use super::*;
use crate::model_codec::{ModelCookOptions, decode_model, encode_model};
fn sample() -> StaticModel {
    let mut model = StaticModel::placeholder();
    let mut face = model.meshes.remove(0);
    face.indices.truncate(6);
    StaticModel::from_meshes(vec![face]).unwrap()
}
#[test]
fn closed_cube_welds_uv_seams_and_builds_real_outward_convex_geometry() {
    let model = sample();
    let bytes = encode_model(model.clone(), Default::default(), 4 * 1024 * 1024).unwrap();
    let cooked = decode_model(&bytes, 4 * 1024 * 1024).unwrap();
    assert_eq!(cooked.model.collision.len(), 1);
    // A selected planar face gets a trimesh, never a fake-volume hull.
    for i in 0..cooked.model.meshes.len() {
        let d = cooked.model.collision_mesh(i).unwrap();
        assert_eq!(d.triangle_status(), CollisionStatus::Ready);
        assert!(d.convex_hull().is_none());
    }
    let glb = crate::load_static_gltf(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/models/BoxTextured.glb"),
    )
    .unwrap();
    let cooked = decode_model(
        &encode_model(glb, Default::default(), 4 * 1024 * 1024).unwrap(),
        4 * 1024 * 1024,
    )
    .unwrap();
    let data = cooked.model.collision_mesh(0).unwrap();
    assert_eq!(data.triangle_mesh().unwrap().vertices().len(), 8);
    assert_eq!(data.triangle_mesh().unwrap().triangles().len(), 12);
    assert_eq!(data.hull_status(), CollisionStatus::Ready);
}
#[test]
fn legacy_v1_remains_renderable_and_has_explicitly_absent_derived_collision() {
    let bytes = include_bytes!("../../tests/fixtures/model-v1.ubem");
    let cooked = decode_model(bytes, 4 * 1024 * 1024).unwrap();
    assert_eq!(cooked.options.collision, CollisionCookMode::None);
    assert!(cooked.model.collision.is_empty());
    assert!(
        cooked
            .model
            .collision_mesh(0)
            .unwrap_err()
            .contains("no cooked collision")
    );
}

fn cube() -> StaticModel {
    crate::load_static_gltf(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/models/BoxTextured.glb"),
    )
    .unwrap()
}
fn shape(g: &TriangleGeometry, convex: bool) -> parry3d::shape::SharedShape {
    let points = g
        .vertices()
        .iter()
        .map(|p| parry3d::math::Vector::new(p[0], p[1], p[2]))
        .collect();
    if convex {
        parry3d::shape::SharedShape::convex_mesh(points, g.triangles()).unwrap()
    } else {
        parry3d::shape::SharedShape::trimesh(points, g.triangles().to_vec()).unwrap()
    }
}
#[test]
fn real_parry_shapes_use_cooked_faces_and_hit_the_expected_surfaces() {
    use parry3d::{math::Vector, query::Ray};
    let bytes = encode_model(cube(), Default::default(), 4 * 1024 * 1024).unwrap();
    let model = decode_model(&bytes, 4 * 1024 * 1024).unwrap().model;
    let data = model.collision_mesh(0).unwrap();
    for (geometry, convex) in [
        (data.triangle_mesh().unwrap(), false),
        (data.convex_hull().unwrap(), true),
    ] {
        let shape = shape(geometry, convex);
        let ray = Ray::new(Vector::new(-2., 0., 0.), Vector::new(1., 0., 0.));
        let hit = shape
            .cast_local_ray_and_get_normal(&ray, 10., true)
            .unwrap();
        assert!((hit.time_of_impact - 1.5).abs() < 1e-5);
        assert!(hit.normal.x < -0.99);
        assert!(
            shape
                .cast_local_ray(
                    &Ray::new(Vector::new(-2., 2., 0.), Vector::new(1., 0., 0.)),
                    10.,
                    true
                )
                .is_none()
        );
    }
}
#[test]
fn irregular_hull_roundoff_survives_validation_without_becoming_a_box() {
    let mut model = cube();
    let transform = glam::Mat4::from_scale_rotation_translation(
        glam::Vec3::new(0.13, 1.7, 0.91),
        glam::Quat::from_rotation_y(0.73) * glam::Quat::from_rotation_x(0.38),
        glam::Vec3::new(100., -2., 17.),
    );
    for v in &mut model.meshes[0].vertices {
        v.position = transform
            .transform_point3(glam::Vec3::from(v.position))
            .to_array();
    }
    let bytes = encode_model(
        model,
        ModelCookOptions {
            collision: CollisionCookMode::Both,
            ..Default::default()
        },
        4 * 1024 * 1024,
    )
    .unwrap();
    let model = decode_model(&bytes, 4 * 1024 * 1024).unwrap().model;
    let data = model.collision_mesh(0).unwrap();
    assert!(data.convex_hull().unwrap().vertices().len() >= 8);
    let _native = shape(data.convex_hull().unwrap(), true);
}
#[test]
fn mirrored_bake_derives_from_final_geometry_and_cooked_cpu_accounting_retains_shapes() {
    use parry3d::{math::Vector, query::Ray};
    let mut model = cube();
    model
        .graph
        .set_local(
            0,
            glam::Mat4::from_scale_rotation_translation(
                glam::Vec3::new(-2., 1., 1.),
                glam::Quat::IDENTITY,
                glam::Vec3::new(3., 1., -4.),
            )
            .to_cols_array_2d(),
        )
        .unwrap();
    let bytes = encode_model(
        model,
        ModelCookOptions {
            mode: crate::model_codec::ModelCookMode::Bake,
            ..Default::default()
        },
        4 * 1024 * 1024,
    )
    .unwrap();
    let mut model = decode_model(&bytes, 4 * 1024 * 1024).unwrap().model;
    let geometry = model.collision_mesh(0).unwrap().triangle_mesh().unwrap();
    let native = shape(geometry, false);
    let hit = native
        .cast_local_ray(
            &Ray::new(Vector::new(-2., 1., -4.), Vector::new(1., 0., 0.)),
            10.,
            true,
        )
        .unwrap();
    assert!((hit - 4.).abs() < 1e-5);
    let retained = model.retained_bytes();
    model.collision = Vec::new();
    assert!(retained > model.retained_bytes() + 400);
}
#[test]
fn automatic_budget_status_is_explicit_and_requested_shapes_fail_instead_of_using_a_box() {
    let model = cube();
    let mesh = &model.meshes[0];
    let data = derive_bounded(mesh, CollisionCookMode::Auto, &mut { VALIDATION_WORK }, 1).unwrap();
    assert!(data.triangle_mesh().is_none() && data.convex_hull().is_none());
    assert_eq!(data.hull_status(), CollisionStatus::BudgetExceeded);
    assert!(derive_bounded(mesh, CollisionCookMode::Both, &mut { VALIDATION_WORK }, 1).is_err());
    let mut large = mesh.clone();
    large.vertices[0].position[0] = 2_000_000.;
    let data = derive_bounded(
        &large,
        CollisionCookMode::Auto,
        &mut { VALIDATION_WORK },
        MAX_BYTES,
    )
    .unwrap();
    assert_eq!(data.triangle_status(), CollisionStatus::OutOfRange);
    let data = derive_bounded(mesh, CollisionCookMode::Auto, &mut 0, MAX_BYTES).unwrap();
    assert_eq!(data.hull_status(), CollisionStatus::BudgetExceeded);
    assert!(data.triangle_mesh().is_some());
}
#[test]
fn rehashed_corrupt_collision_counts_status_geometry_and_hulls_are_rejected() {
    let original = encode_model(cube(), Default::default(), 4 * 1024 * 1024).unwrap();
    let edit = |key: &str, value: serde_json::Value| {
        let n = u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
        let mut meta: serde_json::Value = serde_json::from_slice(&original[96..96 + n]).unwrap();
        meta["meshes"][0]["collision"][key] = value;
        let json = serde_json::to_vec(&meta).unwrap();
        let mut result = original[..96].to_vec();
        result[12..16].copy_from_slice(&(json.len() as u32).to_le_bytes());
        result.extend(&json);
        result.extend(&original[96 + n..]);
        let hash = crate::cook_cache::content_hash(&result[96..]);
        result[32..96].copy_from_slice(hash.as_bytes());
        result
    };
    for bytes in [
        edit(
            "triangle",
            serde_json::json!({"vertices":usize::MAX,"triangles":12}),
        ),
        edit("source_hash", serde_json::json!("0".repeat(64))),
        edit("hull_status", serde_json::json!("disabled")),
    ] {
        assert!(decode_model(&bytes, 4 * 1024 * 1024).is_err());
    }
    let n = u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
    let meta: serde_json::Value = serde_json::from_slice(&original[96..96 + n]).unwrap();
    let p = &meta["meshes"][0];
    let collision_start = 96
        + n
        + p["vertices"].as_u64().unwrap() as usize * 72
        + p["indices"].as_u64().unwrap() as usize * 4;
    let mut changed = original.clone();
    changed[collision_start..collision_start + 4].copy_from_slice(&123f32.to_le_bytes());
    let h = crate::cook_cache::content_hash(&changed[96..]);
    changed[32..96].copy_from_slice(h.as_bytes());
    assert!(
        decode_model(&changed, 4 * 1024 * 1024)
            .err()
            .unwrap()
            .contains("collision")
    );
    let data = derive(&cube().meshes[0], CollisionCookMode::Both, &mut {
        VALIDATION_WORK
    })
    .unwrap();
    let mut inflated = data.hull.clone().unwrap();
    for v in &mut inflated.vertices {
        *v = v.map(|f| f * 2.);
    }
    assert!(
        validate_hull(&inflated, data.triangle.as_ref().unwrap(), &mut {
            VALIDATION_WORK
        })
        .unwrap_err()
        .contains("source position")
    );
    let mut duplicate = data.hull.clone().unwrap();
    duplicate.vertices.push(duplicate.vertices[0]);
    assert!(
        validate_hull(&duplicate, data.triangle.as_ref().unwrap(), &mut {
            VALIDATION_WORK
        })
        .unwrap_err()
        .contains("duplicate")
    );
}
#[test]
fn collision_is_stale_after_public_mesh_edit_and_explicit_hull_rejects_planar_input() {
    let cooked = decode_model(
        &encode_model(sample(), Default::default(), 4 * 1024 * 1024).unwrap(),
        4 * 1024 * 1024,
    )
    .unwrap();
    let mut model = cooked.model;
    model.meshes[0].vertices[0].position[0] += 1.;
    assert!(model.collision_mesh(0).unwrap_err().contains("stale"));
    assert!(
        encode_model(
            sample(),
            ModelCookOptions {
                collision: CollisionCookMode::ConvexHull,
                ..Default::default()
            },
            4 * 1024 * 1024
        )
        .unwrap_err()
        .contains("requested collision unavailable")
    );
}

#[test]
fn collision_modes_are_explicit_and_geometry_is_stable_across_vertex_optimization() {
    let mut geometries = Vec::new();
    for optimize in [false, true] {
        let model = decode_model(
            &encode_model(
                cube(),
                ModelCookOptions {
                    optimize,
                    ..Default::default()
                },
                4 * 1024 * 1024,
            )
            .unwrap(),
            4 * 1024 * 1024,
        )
        .unwrap()
        .model;
        geometries.push(model.collision_mesh(0).unwrap().clone());
    }
    assert_eq!(geometries[0].triangle_mesh(), geometries[1].triangle_mesh());
    assert_eq!(geometries[0].convex_hull(), geometries[1].convex_hull());
    for mode in [
        CollisionCookMode::None,
        CollisionCookMode::Trimesh,
        CollisionCookMode::ConvexHull,
        CollisionCookMode::Both,
    ] {
        let model = decode_model(
            &encode_model(
                cube(),
                ModelCookOptions {
                    collision: mode,
                    ..Default::default()
                },
                4 * 1024 * 1024,
            )
            .unwrap(),
            4 * 1024 * 1024,
        )
        .unwrap()
        .model;
        if mode == CollisionCookMode::None {
            assert!(model.collision.is_empty());
            continue;
        }
        let data = model.collision_mesh(0).unwrap();
        assert_eq!(
            data.triangle_mesh().is_some(),
            mode != CollisionCookMode::ConvexHull
        );
        assert_eq!(
            data.convex_hull().is_some(),
            mode != CollisionCookMode::Trimesh
        );
    }
}
#[test]
fn packed_model_handle_retains_collision_for_actual_shape_queries_and_cleans_up() {
    use crate::{
        AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig,
        AssetState, AssetUploader, ResidentAsset, UploadAllowance, UploadStep,
    };
    use parry3d::{math::Vector, query::Ray};
    use std::{
        fs,
        path::PathBuf,
        time::{Duration, Instant},
    };
    let base = crate::test_artifacts("");
    let dir = base.join(format!(
        "collision-worker-{}",
        crate::AssetId::random().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    struct Cleanup(PathBuf, PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let path = self.0.canonicalize().unwrap();
            assert_eq!(path.parent(), Some(self.1.as_path()));
            assert!(
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("collision-worker-")
            );
            fs::remove_dir_all(path).unwrap();
        }
    }
    let _fixture = Cleanup(dir.clone(), base);
    let data = encode_model(cube(), Default::default(), 4 * 1024 * 1024).unwrap();
    let pack = dir.join("assets.pak");
    let mut file = fs::File::create(&pack).unwrap();
    crate::pack::write_pack(
        &mut file,
        [Ok(crate::pack::PackInput {
            path: "cube.glb".into(),
            kind: crate::pack::PackKind::Model,
            metadata: crate::AssetMetadata {
                id: crate::AssetId::random().unwrap(),
                importer: "gltf".into(),
                settings: Default::default(),
            },
            bytes: data,
        })],
    )
    .unwrap();
    drop(file);
    let root = AssetRoot::discover(Some(&pack)).unwrap();
    let registry = AssetRegistry::scan(&root).unwrap();
    let mut server = AssetServer::new(
        root,
        registry,
        AssetServerConfig {
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let h = server.load::<StaticModel>("cube.glb");
    struct Sink;
    impl AssetUploader for Sink {
        fn step(
            &mut self,
            _: AssetKey,
            p: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            assert!(a.bytes >= p.upload_bytes);
            Ok(UploadStep {
                bytes: p.upload_bytes,
                reused_bytes: 0,
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 0,
                    gpu_bytes: 0,
                }),
            })
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
    }
    let end = Instant::now() + Duration::from_secs(5);
    while server.state(&h) == Some(AssetState::Pending) {
        assert!(Instant::now() < end);
        server.commit(
            crate::CommitBudget {
                bytes: 4 * 1024 * 1024,
                time: Duration::from_millis(20),
            },
            &mut Sink,
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(server.state(&h), Some(AssetState::Ready));
    server
        .with_ready(&h, |model| {
            let data = model.collision_mesh(0).unwrap();
            let native = shape(data.convex_hull().unwrap(), true);
            let hit = native
                .cast_local_ray(
                    &Ray::new(Vector::new(-2., 0., 0.), Vector::new(1., 0., 0.)),
                    10.,
                    true,
                )
                .unwrap();
            assert!((hit - 1.5).abs() < 1e-5);
        })
        .unwrap();
    assert!(server.stats().cpu_bytes > 1000);
    assert!(server.stats().pack_mapped_bytes > 0);
    drop(h);
    server.commit(Default::default(), &mut Sink);
    assert_eq!(server.stats().cpu_bytes, 0);
}
