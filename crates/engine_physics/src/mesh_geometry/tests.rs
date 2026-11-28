use super::*;
use engine_assets::{
    CollisionCookMode, ModelGraph, ModelNode,
    model_codec::{ModelCookOptions, decode_model, encode_model},
};
use engine_scene::ModelNodeSelector;
#[path = "preparation_tests.rs"]
mod preparation;
#[test]
fn repeated_preparation_shares_native_geometry_while_world_pose_stays_independent() {
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let source =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    let first = source
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
        .unwrap();
    for x in 1..32 {
        let next = source
            .prepare(
                Mat4::from_translation(glam::Vec3::new(x as f32, 2., 0.)).to_cols_array_2d(),
                BodyKind::Dynamic,
            )
            .unwrap();
        assert!(
            Arc::ptr_eq(&first.shape.0, &next.shape.0),
            "unchanged linear geometry was rebuilt"
        );
        assert_eq!(
            next.world_bounds(),
            [[x as f32 - 0.5, 1.5, -0.5], [x as f32 + 0.5, 2.5, 0.5]]
        );
    }
    let stats = source.preparation_stats().unwrap();
    assert_eq!(stats.native_builds, 1);
    assert_eq!(stats.live_shapes, 1);
    assert_eq!(stats.cache_hits, 31);
    println!(
        "NATIVE_PREPARATION_REUSE builds={} hits={} live={} charged={}",
        stats.native_builds, stats.cache_hits, stats.live_shapes, stats.charged_native_bytes
    );
}
#[test]
fn prepared_convex_falls_and_rests_on_a_real_prepared_triangle_mesh() {
    // Native pipeline acceptance for the converter only. This deliberately does
    // not claim asset lease/public scene publication, which is the next layer.
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let convex =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    let triangle =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::TriangleMesh)).unwrap();
    let mut outcomes = vec![];
    for _ in 0..2 {
        let moving = convex
            .prepare(
                Mat4::from_translation(glam::Vec3::new(0., 3., 0.)).to_cols_array_2d(),
                BodyKind::Dynamic,
            )
            .unwrap();
        let floor = triangle
            .prepare(
                Mat4::from_scale_rotation_translation(
                    glam::Vec3::new(10., 1., 10.),
                    glam::Quat::IDENTITY,
                    glam::Vec3::new(0., -0.5, 0.),
                )
                .to_cols_array_2d(),
                BodyKind::Static,
            )
            .unwrap();
        let mut bodies = RigidBodySet::new();
        let mut colliders = ColliderSet::new();
        colliders.insert(ColliderBuilder::new(floor.shape).position(floor.pose));
        let body = bodies.insert(RigidBodyBuilder::dynamic().pose(moving.pose));
        let collider = colliders.insert_with_parent(
            ColliderBuilder::new(moving.shape).mass(1.),
            body,
            &mut bodies,
        );
        let mut pipeline = PhysicsPipeline::new();
        let mut islands = IslandManager::new();
        let mut broad = BroadPhaseBvh::new();
        let mut narrow = NarrowPhase::new();
        let mut impulses = ImpulseJointSet::new();
        let mut multibody = MultibodyJointSet::new();
        let mut soft = SoftBodySet::new();
        let mut ccd = CCDSolver::new();
        let parameters = IntegrationParameters {
            dt: 1. / 60.,
            ..Default::default()
        };
        for _ in 0..240 {
            pipeline.step(
                Vector::new(0., -20., 0.),
                &parameters,
                &mut islands,
                &mut broad,
                &mut narrow,
                &mut bodies,
                &mut colliders,
                &mut impulses,
                &mut multibody,
                &mut soft,
                &mut ccd,
                &(),
                &(),
            );
        }
        assert!(colliders[collider].shape().as_convex_polyhedron().is_some());
        let p = bodies[body].position().translation;
        assert!((p.y - 0.5).abs() < 0.02, "{p:?}");
        assert!(bodies[body].is_sleeping());
        outcomes.push((p, bodies[body].linvel(), bodies[body].angvel()));
    }
    assert_eq!(outcomes[0], outcomes[1]);
}
fn fixture(mode: CollisionCookMode, graph: Mat4) -> StaticModel {
    let mut model = engine_assets::load_static_gltf(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/models/BoxTextured.glb"),
    )
    .unwrap();
    model.graph = ModelGraph::new(
        vec![
            ModelNode {
                source_index: 17,
                name: Some("parent".into()),
                parent: None,
                local: graph.to_cols_array_2d(),
                primitives: vec![],
            },
            ModelNode {
                source_index: 91,
                name: Some("collision".into()),
                parent: Some(0),
                local: Mat4::from_translation(glam::Vec3::X).to_cols_array_2d(),
                primitives: vec![0],
            },
        ],
        model.meshes.len(),
    )
    .unwrap();
    let bytes = encode_model(
        model,
        ModelCookOptions {
            collision: mode,
            ..Default::default()
        },
        4 * 1024 * 1024,
    )
    .unwrap();
    decode_model(&bytes, 4 * 1024 * 1024).unwrap().model
}
fn selection(kind: CookedMeshKind) -> MeshColliderSelection {
    MeshColliderSelection {
        node: ModelNodeSelector::SourceIndex(91),
        primitive: 0,
        kind,
    }
}
#[test]
fn resource_candidates_validate_new_bounds_instead_of_old_mesh_bindings() {
    use engine_scene::{MeshColliderReference, RigidBody as Definition, Transform};
    let reference =
        MeshColliderReference::new("models/revised.glb", selection(CookedMeshKind::ConvexHull))
            .unwrap();
    let old = fixture(
        CollisionCookMode::Both,
        Mat4::from_scale(glam::Vec3::splat(100.)) * Mat4::from_translation(-glam::Vec3::X),
    );
    let old = Arc::new(
        PreparedMeshCollider::from_model(&old, &selection(CookedMeshKind::ConvexHull)).unwrap(),
    );
    let mut scene = Scene::new();
    let parent = scene.spawn(Transform::default());
    let e = scene.spawn(Transform::default().with_scale(100.));
    scene.set_parent(e, Some(parent)).unwrap();
    scene
        .try_set_resolved_mesh_collider(e, reference.clone(), old)
        .unwrap();
    scene
        .try_set_rigid_body(e, Some(Definition::default()))
        .unwrap();
    scene.require_resolved_mesh_colliders().unwrap();
    let before = scene.to_document().unwrap();
    scene.take_physics_changes();
    let mut candidate = scene.resource_candidate();
    // New source has a much smaller hull. Its new instance scale is valid, but
    // validating that scale against the old asset's hull incorrectly rejects it.
    candidate
        .try_set_local_transform(parent, Transform::default().with_scale(3.))
        .unwrap();
    assert!(!candidate.mesh_colliders_resolved());
    assert!(candidate.require_resolved_mesh_colliders().is_err());
    let revised = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let revised = Arc::new(
        PreparedMeshCollider::from_model(&revised, &selection(CookedMeshKind::ConvexHull)).unwrap(),
    );
    candidate
        .try_set_resolved_mesh_collider(e, reference, revised)
        .unwrap();
    candidate.require_resolved_mesh_colliders().unwrap();
    let physics = PhysicsWorld::from_scene(&candidate, [100_000., 2., 0.]);
    assert_eq!(physics.dynamic_body_count(), 1);
    let hit = physics
        .queries()
        .raycast([-1000., 0., 0.], [1., 0., 0.], 2000., Default::default())
        .unwrap()
        .unwrap();
    assert!((hit.distance - 850.).abs() < 0.01);
    assert_eq!(scene.to_document().unwrap(), before);
    assert!(scene.take_physics_changes().is_empty());
    assert!(scene.mesh_colliders_resolved());
}
#[test]
fn mesh_prefab_registry_enrichment_is_not_captured_as_a_user_override() {
    use engine_scene::{
        ColliderShape, Component, ComponentRecord, MeshColliderReference, PREFAB_FORMAT_VERSION,
        PrefabDocument, PrefabLibrary, PrefabNode, PrefabNodeData, Transform,
    };
    let reference =
        MeshColliderReference::new("models/cube.glb", selection(CookedMeshKind::ConvexHull))
            .unwrap();
    let source = PrefabDocument {
        version: PREFAB_FORMAT_VERSION,
        id: "00000000000000000000000000009405".parse().unwrap(),
        nodes: vec![PrefabNode {
            key: "prop".into(),
            name: "prop".into(),
            parent: None,
            data: PrefabNodeData {
                components: vec![ComponentRecord {
                    type_name: ColliderShape::TYPE_NAME.into(),
                    value: serde_json_value(ColliderShape::CookedMesh {
                        source: reference.clone(),
                    }),
                }],
                ..Default::default()
            },
        }],
        mounts: vec![],
    };
    let mut library = PrefabLibrary::new(Default::default());
    library.insert(&source).unwrap();
    let mut scene = Scene::new();
    let root = scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let prop = scene
        .prefab_member(root, "nodes/prop")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    let id = "00000000000000000000000000009406".parse().unwrap();
    scene.enrich_mesh_reference_id(prop, id).unwrap();
    scene
        .enrich_prefab_reference_ids(|_| Ok::<_, ()>(Some(id)))
        .unwrap();
    let doc = scene.to_document().unwrap();
    assert!(doc.prefabs[0].component_patches.is_empty());
    assert!(doc.prefabs[0].overrides.is_empty());
    fn serde_json_value(shape: ColliderShape) -> engine_scene::ComponentValue {
        // Capture via the actual protected component codec, without adding a
        // JSON dependency to the physics implementation crate.
        let mut scene = Scene::new();
        let e = scene.spawn(Transform::default());
        scene.try_set_collider_shape(e, Some(shape)).unwrap();
        scene
            .component_registry()
            .capture_entity(&scene, e)
            .unwrap()
            .remove(0)
            .value
    }
}
#[test]
fn mesh_scene_wire_resolves_into_real_bodies_and_live_edits_remain_guarded() {
    use engine_scene::{
        ColliderShape, ComponentRegistry, MeshColliderReference, RigidBody as Definition, Transform,
    };
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let prepared = Arc::new(
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap(),
    );
    let reference =
        MeshColliderReference::new("models/cube.glb", selection(CookedMeshKind::ConvexHull))
            .unwrap();
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default().with_translation([0., 3., 0.]));
    scene
        .try_set_collider_shape(
            e,
            Some(ColliderShape::CookedMesh {
                source: reference.clone(),
            }),
        )
        .unwrap();
    scene
        .try_set_rigid_body(e, Some(Definition::default()))
        .unwrap();
    assert!(!scene.mesh_colliders_resolved());
    let authored = scene.to_document().unwrap();
    assert!(scene.require_resolved_mesh_colliders().is_err());
    scene
        .try_set_resolved_mesh_collider(e, reference.clone(), prepared.clone())
        .unwrap();
    scene.require_resolved_mesh_colliders().unwrap();
    assert!(scene.mesh_colliders_resolved());
    assert_eq!(scene.to_document().unwrap(), authored);
    let floor = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    scene.set_collider(floor, Some(BoxCollider::new([10., 0.5, 10.]).unwrap()));
    let target = scene.entity_ref(e).unwrap();
    let mut physics = PhysicsWorld::from_scene(&scene, [8., 2., 8.]);
    let handle = physics.entity_colliders[&e];
    assert!(
        physics.colliders[handle]
            .shape()
            .as_convex_polyhedron()
            .is_some()
    );
    scene.take_physics_changes();
    let records = scene
        .component_registry()
        .capture_entity(&scene, e)
        .unwrap();
    ComponentRegistry::new()
        .prepare_records(records)
        .unwrap()
        .apply(&mut scene, e)
        .unwrap();
    assert!(scene.take_physics_changes().is_empty());
    let before = scene.to_document().unwrap();
    let unknown =
        MeshColliderReference::new("models/unknown.glb", selection(CookedMeshKind::ConvexHull))
            .unwrap();
    assert!(
        scene
            .try_set_collider_shape(e, Some(ColliderShape::CookedMesh { source: unknown }))
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert!(scene.take_physics_changes().is_empty());
    for _ in 0..240 {
        assert_eq!(
            physics
                .step_dynamics(&mut scene, Duration::from_nanos(16_666_667))
                .unwrap()
                .rejected,
            0
        );
    }
    assert!((scene.world_matrix(e).unwrap()[3][1] - 0.5).abs() < 0.02);
    assert_eq!(
        physics
            .queries()
            .raycast([0., 5., 0.], [0., -1., 0.], 10., Default::default())
            .unwrap()
            .unwrap()
            .entity,
        target
    );
    let saved = scene.to_document().unwrap();
    let mut cold = Scene::from_document(&saved).unwrap();
    assert!(!cold.mesh_colliders_resolved());
    let e = target.resolved(&cold).unwrap();
    cold.try_set_resolved_mesh_collider(e, reference, prepared)
        .unwrap();
    cold.require_resolved_mesh_colliders().unwrap();
    assert_eq!(cold.to_document().unwrap(), saved);
    assert_eq!(
        PhysicsWorld::from_scene(&cold, [8., 2., 8.]).dynamic_body_count(),
        1
    );
}
#[test]
fn same_reference_new_geometry_revision_updates_the_native_body_without_changing_its_handle() {
    use engine_scene::{ColliderShape, MeshColliderReference, RigidBody as Definition, Transform};
    let reference =
        MeshColliderReference::new("models/cube.glb", selection(CookedMeshKind::ConvexHull))
            .unwrap();
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let first = Arc::new(
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap(),
    );
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default().with_translation([2., 0., 0.]));
    scene
        .try_set_resolved_mesh_collider(e, reference.clone(), first)
        .unwrap();
    scene
        .try_set_rigid_body(e, Some(Definition::default()))
        .unwrap();
    scene.require_resolved_mesh_colliders().unwrap();
    let mut physics = PhysicsWorld::from_scene(&scene, [8., 2., 8.]);
    scene.take_physics_changes();
    let handle = physics.entity_colliders[&e];
    let ray = |world: &PhysicsWorld| {
        world
            .queries()
            .raycast([0.; 3], [1., 0., 0.], 5., Default::default())
            .unwrap()
            .unwrap()
            .distance
    };
    assert!((ray(&physics) - 1.5).abs() < 0.001);
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_scale(glam::Vec3::splat(2.)) * Mat4::from_translation(-glam::Vec3::X),
    );
    let revised = Arc::new(
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap(),
    );
    scene
        .try_set_resolved_mesh_collider(e, reference.clone(), revised)
        .unwrap();
    let changes = scene.take_physics_changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(physics.sync(&scene, changes).updated, 1);
    assert_eq!(physics.entity_colliders[&e], handle);
    assert!((ray(&physics) - 1.).abs() < 0.001);
    let parent = scene.spawn(Transform::default());
    scene.set_parent(e, Some(parent)).unwrap();
    scene
        .try_set_local_transform(e, Transform::default().with_scale(10_000.))
        .unwrap();
    let before = scene.to_document().unwrap();
    scene.take_physics_changes();
    assert!(
        scene
            .try_set_local_transform(parent, Transform::default().with_scale(2.))
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert!(scene.take_physics_changes().is_empty());
    assert!(matches!(
        scene.collider_shape(e),
        Some(ColliderShape::CookedMesh { .. })
    ));
}
#[test]
fn authored_graph_reflection_and_world_transform_preserve_actual_cooked_surfaces() {
    let graph = Mat4::from_scale_rotation_translation(
        glam::Vec3::new(-2., 1., 1.),
        glam::Quat::IDENTITY,
        glam::Vec3::new(3., 0., 0.),
    );
    let model = fixture(CollisionCookMode::Both, graph);
    for kind in [CookedMeshKind::ConvexHull, CookedMeshKind::TriangleMesh] {
        let source = PreparedMeshCollider::from_model(&model, &selection(kind)).unwrap();
        let world = Mat4::from_scale_rotation_translation(
            glam::Vec3::new(2., 1., 1.),
            glam::Quat::IDENTITY,
            glam::Vec3::new(4., 0., 0.),
        );
        let prepared = source
            .prepare(world.to_cols_array_2d(), BodyKind::Static)
            .unwrap();
        assert_eq!(prepared.kind(), kind);
        assert_eq!(prepared.world_bounds(), [[4., -0.5, -0.5], [8., 0.5, 0.5]]);
        let ray = Ray::new(Vector::new(-4., 0., 0.), Vector::X);
        let hit = prepared
            .shape
            .cast_local_ray_and_get_normal(&ray, 20., true)
            .unwrap();
        assert!((hit.time_of_impact - 4.).abs() < 0.0001);
        assert!(hit.normal.x < -0.99);
        assert!(
            prepared
                .shape
                .cast_local_ray(&Ray::new(Vector::new(-4., 0.6, 0.), Vector::X), 20., true)
                .is_none()
        );
        match kind {
            CookedMeshKind::ConvexHull => {
                assert!(prepared.shape.as_convex_polyhedron().is_some());
                let mass = prepared.shape.mass_properties(1.);
                assert!((mass.mass() - 4.).abs() < 0.0001);
                assert!(mass.principal_inertia().min_element() > 0.);
            }
            CookedMeshKind::TriangleMesh => assert!(prepared.shape.as_trimesh().is_some()),
        }
        let named = MeshColliderSelection {
            node: ModelNodeSelector::Name("collision".into()),
            ..selection(kind)
        };
        assert_eq!(
            PreparedMeshCollider::from_model(&model, &named)
                .unwrap()
                .prepare(world.to_cols_array_2d(), BodyKind::Static)
                .unwrap()
                .world_bounds(),
            prepared.world_bounds()
        );
    }
}
#[test]
fn absent_stale_and_invalid_selected_cooks_reject_without_fallback() {
    let mut model = fixture(CollisionCookMode::Both, Mat4::IDENTITY);
    let mut requested = selection(CookedMeshKind::ConvexHull);
    requested.node = ModelNodeSelector::Name("missing".into());
    assert!(PreparedMeshCollider::from_model(&model, &requested).is_err());
    requested.node = ModelNodeSelector::SourceIndex(17);
    assert!(PreparedMeshCollider::from_model(&model, &requested).is_err());
    requested.node = ModelNodeSelector::SourceIndex(91);
    requested.primitive = 1;
    assert!(PreparedMeshCollider::from_model(&model, &requested).is_err());
    model.meshes[0].vertices[0].position[0] += 0.1;
    assert!(
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull))
            .err()
            .unwrap()
            .0
            .contains("stale")
    );
    let uncooked = fixture(CollisionCookMode::None, Mat4::IDENTITY);
    assert!(
        PreparedMeshCollider::from_model(&uncooked, &selection(CookedMeshKind::ConvexHull))
            .is_err()
    );
    let triangles = fixture(CollisionCookMode::Trimesh, Mat4::IDENTITY);
    assert!(
        PreparedMeshCollider::from_model(&triangles, &selection(CookedMeshKind::ConvexHull))
            .err()
            .unwrap()
            .0
            .contains("unavailable")
    );
    assert!(
        PreparedMeshCollider::from_model(&triangles, &selection(CookedMeshKind::TriangleMesh))
            .is_ok()
    );
}
#[test]
fn moving_mesh_policy_rejects_dynamic_triangles_and_shear_but_accepts_convex_trs() {
    let model = fixture(CollisionCookMode::Both, Mat4::IDENTITY);
    let triangle =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::TriangleMesh)).unwrap();
    assert!(
        triangle
            .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
            .err()
            .unwrap()
            .0
            .contains("dynamic triangle")
    );
    assert!(
        triangle
            .prepare(
                Mat4::IDENTITY.to_cols_array_2d(),
                BodyKind::KinematicPosition
            )
            .is_ok()
    );
    let convex =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    let world = Mat4::from_scale_rotation_translation(
        glam::Vec3::new(2., 1., 3.),
        glam::Quat::from_rotation_y(0.7),
        glam::Vec3::new(0., 3., 0.),
    );
    let shape = convex
        .prepare(world.to_cols_array_2d(), BodyKind::Dynamic)
        .unwrap();
    assert!(shape.shape.as_convex_polyhedron().is_some());
    let mut shear = Mat4::IDENTITY;
    shear.y_axis.x = 1.;
    assert!(
        convex
            .prepare(shear.to_cols_array_2d(), BodyKind::Dynamic)
            .is_err()
    );
    assert!(
        convex
            .prepare(shear.to_cols_array_2d(), BodyKind::Static)
            .is_ok()
    );
    for bad in [
        Mat4::ZERO,
        Mat4::from_scale(glam::Vec3::splat(1e-20)),
        Mat4::from_scale(glam::Vec3::splat(100_000.)),
        Mat4::from_translation(glam::Vec3::new(1_000_000., 0., 0.)),
    ] {
        assert!(
            convex
                .prepare(bad.to_cols_array_2d(), BodyKind::Dynamic)
                .is_err()
        );
    }
    let mut projective = Mat4::IDENTITY;
    projective.x_axis.w = 0.1;
    assert!(
        convex
            .prepare(projective.to_cols_array_2d(), BodyKind::Static)
            .is_err()
    );
}
#[test]
fn sheared_cooked_geometry_is_not_a_box_and_shared_sources_release_with_the_last_owner() {
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let source =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    let weak = Arc::downgrade(&source.data);
    let other = source.clone();
    assert!(Arc::ptr_eq(&source.data, &other.data));
    assert!(source.source_bytes() > 0);
    drop(model);
    drop(source);
    let mut shear = Mat4::IDENTITY;
    shear.y_axis.x = 1.;
    let prepared = other
        .prepare(shear.to_cols_array_2d(), BodyKind::Static)
        .unwrap();
    assert!(
        prepared
            .shape
            .cast_local_ray(
                &Ray::new(Vector::new(-0.5, 0.49, 4.), -Vector::Z),
                10.,
                true
            )
            .is_none()
    );
    assert!(
        (prepared
            .shape
            .cast_local_ray(&Ray::new(Vector::new(0.5, 0.49, 4.), -Vector::Z), 10., true)
            .unwrap()
            - 3.5)
            .abs()
            < 0.0001
    );
    drop(other);
    assert!(weak.upgrade().is_none());
    // Native geometry has its own ownership and remains valid after source release.
    assert!(
        prepared
            .shape
            .cast_local_ray(&Ray::new(Vector::new(0., 0., 4.), -Vector::Z), 10., true)
            .is_some()
    );
}

#[test]
fn unresolved_mesh_waits_for_binding_and_removes_stale_query_geometry() {
    use engine_scene::{ColliderShape, MeshColliderReference, RigidBody as Definition, Transform};
    let reference =
        MeshColliderReference::new("models/crate.glb", selection(CookedMeshKind::ConvexHull))
            .unwrap();
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let geometry = Arc::new(
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap(),
    );
    let hit = |world: &PhysicsWorld| {
        world
            .queries()
            .raycast([-2., 0., 0.], [1., 0., 0.], 4., Default::default())
            .unwrap()
            .is_some()
    };
    for dynamic in [false, true] {
        let mut scene = Scene::new();
        let mut physics = PhysicsWorld::from_scene(&scene, [50.; 3]);
        let entity = scene.spawn(Transform::default());
        scene
            .try_set_collider_shape(
                entity,
                Some(ColliderShape::CookedMesh {
                    source: reference.clone(),
                }),
            )
            .unwrap();
        if dynamic {
            scene
                .try_set_rigid_body(entity, Some(Definition::default()))
                .unwrap();
        }
        let changes = scene.take_physics_changes();
        let report = physics.sync(&scene, changes);
        assert_eq!((report.invalid, report.inserted), (0, 0));
        assert!(!hit(&physics));
        let resolve = |scene: &mut Scene, physics: &mut PhysicsWorld| {
            scene
                .try_set_resolved_mesh_collider(entity, reference.clone(), geometry.clone())
                .unwrap();
            let changes = scene.take_physics_changes();
            let resolved = physics.sync(scene, changes);
            assert_eq!((resolved.invalid, resolved.inserted), (0, 1));
            assert_eq!(physics.dynamic_body_count(), usize::from(dynamic));
            assert!(hit(physics));
        };
        resolve(&mut scene, &mut physics);
        scene = scene.resource_candidate();
        let changes = scene.take_physics_changes();
        let waiting = physics.sync(&scene, changes);
        assert_eq!((waiting.invalid, waiting.removed), (0, 1));
        assert_eq!(physics.dynamic_body_count(), 0);
        assert!(!hit(&physics));
        resolve(&mut scene, &mut physics);
    }
}
