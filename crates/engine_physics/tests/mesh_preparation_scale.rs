//! Explicit measurements of the real cooked-data/native-preparation path.
//! Times are observations, not a portable frame-time or process-memory promise.
use engine_assets::{
    CollisionCookMode, ModelVertex, StaticModel,
    model_codec::{ModelCookOptions, decode_model, encode_model},
};
use engine_physics::{MeshPreparationBudget, PreparedMeshCollider};
use engine_scene::{BodyKind, CookedMeshKind, MeshColliderSelection, ModelNodeSelector};
use glam::{Mat4, Vec3};
use std::{hint::black_box, time::Instant};

fn district_surface(cells: usize) -> StaticModel {
    let mut mesh = StaticModel::placeholder().meshes.remove(0);
    mesh.name = format!("Measured district surface {cells}");
    mesh.uv_sets = 1;
    mesh.vertices.clear();
    mesh.indices.clear();
    for z in 0..=cells {
        for x in 0..=cells {
            let x = x as f32 * 0.25;
            let z = z as f32 * 0.25;
            mesh.vertices.push(ModelVertex {
                position: [x, (x * 0.17).sin() * (z * 0.13).cos(), z],
                normal: [0., 1., 0.],
                tex_coord: [x / (cells as f32 * 0.25), z / (cells as f32 * 0.25)],
                ..Default::default()
            });
        }
    }
    for z in 0..cells {
        for x in 0..cells {
            let a = (z * (cells + 1) + x) as u32;
            let b = a + (cells + 1) as u32;
            mesh.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    StaticModel::from_meshes(vec![mesh]).unwrap()
}

#[test]
#[ignore = "explicit large cooked mesh timing; no desktop, GPU or audio"]
fn measure_large_static_mesh_preparation_and_translation_reuse() {
    let limit = 256 * 1024 * 1024;
    // The production tangent producer caps each primitive at3M corners. Keep
    // that guard: measure a valid near-limit surface, and prove the larger
    // originally proposed sample fails explicitly instead of weakening it.
    let oversized = encode_model(
        district_surface(768),
        ModelCookOptions {
            optimize: false,
            collision: CollisionCookMode::Trimesh,
            ..Default::default()
        },
        limit,
    )
    .expect_err("oversized primitive unexpectedly cooked");
    assert!(oversized.contains("tangent generation corner limit exceeded"));
    for cells in [128, 384, 704] {
        let input = district_surface(cells);
        let started = Instant::now();
        let bytes = encode_model(
            input,
            ModelCookOptions {
                optimize: false,
                collision: CollisionCookMode::Trimesh,
                ..Default::default()
            },
            limit,
        )
        .unwrap();
        let cook_ms = started.elapsed().as_secs_f64() * 1000.;
        let started = Instant::now();
        let model = decode_model(&bytes, limit).unwrap().model;
        let decode_ms = started.elapsed().as_secs_f64() * 1000.;
        let geometry = model.collision_mesh(0).unwrap().triangle_mesh().unwrap();
        let vertices = geometry.vertices().len();
        let triangles = geometry.triangles().len();
        assert_eq!(vertices, (cells + 1).pow(2));
        assert_eq!(triangles, cells * cells * 2);
        let budget = MeshPreparationBudget::default();
        let started = Instant::now();
        let source = PreparedMeshCollider::from_model_with_budget(
            &model,
            &MeshColliderSelection {
                node: ModelNodeSelector::SourceIndex(0),
                primitive: 0,
                kind: CookedMeshKind::TriangleMesh,
            },
            budget.clone(),
        )
        .unwrap();
        let source_ms = started.elapsed().as_secs_f64() * 1000.;
        let started = Instant::now();
        let first = source
            .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Static)
            .unwrap();
        let cold_ms = started.elapsed().as_secs_f64() * 1000.;
        let mut times = Vec::new();
        for x in 1..=64 {
            let started = Instant::now();
            let next = source
                .prepare(
                    Mat4::from_translation(Vec3::new(x as f32, 2., 0.)).to_cols_array_2d(),
                    BodyKind::Static,
                )
                .unwrap();
            black_box(&next);
            times.push(started.elapsed().as_secs_f64() * 1000.);
            let bounds = next.world_bounds();
            assert!((bounds[0][0] - x as f32).abs() < 0.001);
            assert!((bounds[1][0] - (x as f32 + cells as f32 * 0.25)).abs() < 0.001);
        }
        times.sort_by(f64::total_cmp);
        let stats = budget.stats().unwrap();
        assert_eq!(stats.native_builds, 1);
        assert_eq!(stats.cache_hits, 64);
        assert_eq!(stats.live_shapes, 1);
        assert!(stats.charged_native_bytes > 0 && stats.charged_native_bytes <= limit);
        assert!(
            source
                .prepare(
                    Mat4::from_translation(Vec3::splat(engine_scene::MAX_COORDINATE))
                        .to_cols_array_2d(),
                    BodyKind::Static,
                )
                .is_err()
        );
        drop(first);
        drop(source);
        let released = budget.stats().unwrap();
        assert_eq!(released.live_shapes, 0);
        assert_eq!(released.charged_native_bytes, 0);
        println!(
            "MESH_SCALE {{\"cells\":{cells},\"vertices\":{vertices},\"triangles\":{triangles},\"cook_ms\":{cook_ms},\"decode_ms\":{decode_ms},\"source_ms\":{source_ms},\"cold_ms\":{cold_ms},\"reuse_p50_ms\":{},\"reuse_p95_ms\":{},\"reuse_max_ms\":{},\"native_builds\":{},\"cache_hits\":{},\"charged_bytes\":{},\"released\":true}}",
            times[31],
            times[60],
            times[63],
            stats.native_builds,
            stats.cache_hits,
            stats.charged_native_bytes
        );
    }
}
