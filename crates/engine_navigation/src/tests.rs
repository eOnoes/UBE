use super::*;
use engine_physics::PhysicsWorld;
use engine_scene::{BoxCollider, Scene, Transform};
fn block(scene: &mut Scene, position: [f32; 3], half: [f32; 3]) {
    let e = scene.spawn(Transform::default().with_translation(position));
    scene
        .try_set_collider(e, Some(BoxCollider::new(half).unwrap()))
        .unwrap();
}
fn base() -> Scene {
    let mut s = Scene::new();
    block(&mut s, [0., -0.1, 0.], [4., 0.1, 4.]);
    s
}
fn source(scene: &Scene) -> NavGeometrySnapshot {
    PhysicsWorld::from_scene(scene, [20.; 3])
        .navigation_geometry(Default::default(), Default::default())
        .unwrap()
}
fn settings() -> NavSettings {
    NavSettings {
        bounds: [[-3., -1., -3.], [3., 5., 3.]],
        ..Default::default()
    }
}
fn mesh(scene: &Scene) -> LayeredNavMesh {
    LayeredNavMesh::build(
        source(scene),
        settings(),
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap()
}
fn path(mesh: &LayeredNavMesh, a: [f32; 3], b: [f32; 3]) -> NavPath {
    mesh.find_path(
        a,
        b,
        &mut NavSearchBudget::new(100000).unwrap(),
        &mut NavWorkBudget::new(1000000).unwrap(),
    )
    .unwrap()
}
#[test]
fn removed_long_walks_have_equal_length_native_routes_on_mixed_geometry() {
    let mut scene = Scene::new();
    block(&mut scene, [0., -0.1, 0.], [7., 0.1, 7.]);
    block(&mut scene, [-3., 1., 1.], [0.12, 1., 1.4]);
    block(&mut scene, [3.5, 0.1, 3.], [1., 0.1, 0.75]);
    block(&mut scene, [-3., 2.9, -3.5], [1.5, 0.1, 1.5]);
    let settings = NavSettings {
        bounds: [[-6.1, -1., -6.1], [6.25, 5., 6.35]],
        cell_size: 0.5,
        ..settings()
    };
    let reach = (2.
        * NavQueryWorld::clearance_radius(settings.character, settings.clearance_margin).unwrap()
        / settings.cell_size)
        .ceil() as i32
        + 1;
    let mut budget = NavWorkBudget::new(100_000_000).unwrap();
    let mesh = LayeredNavMesh::build(source(&scene), settings, &mut budget).unwrap();
    let data = &mesh.data;
    assert!(data.columns.iter().any(|c| c.len() > 1));
    assert!(mesh.stats().redundant_candidates > 0);
    let mut full = links::WalkingLinks {
        world: &data.world,
        settings: &data.settings,
        nodes: &data.nodes,
        columns: &data.columns,
        dimensions: data.dimensions,
        count: 0,
        redundant: 0,
        pending: Vec::new(),
    };
    let mut reference = vec![Vec::new(); data.nodes.len()];
    let mut reference_budget = NavWorkBudget::new(100_000_000).unwrap();
    for diagonal in [false, true] {
        full.connect(
            &mut reference,
            1..=reach,
            diagonal,
            None,
            &mut reference_budget,
        )
        .unwrap();
    }
    let width = data.dimensions[0];
    let grid = |id: usize| {
        let c = data.nodes[id].column;
        ((c % width) as i32, (c / width) as i32)
    };
    let mut omitted = 0;
    let mut retained_long = 0;
    for (origin, dense) in reference.iter().enumerate() {
        for edge in &data.edges[origin] {
            assert!(
                dense
                    .iter()
                    .any(|e| e.target == edge.target && e.cost.to_bits() == edge.cost.to_bits())
            );
        }
        let (x, z) = grid(origin);
        for edge in dense {
            let (nx, nz) = grid(edge.target);
            let (dx, dz) = (nx - x, nz - z);
            let steps = dx.abs().max(dz.abs());
            if data.edges[origin].iter().any(|e| e.target == edge.target) {
                retained_long += usize::from(steps > 1);
                continue;
            }
            omitted += 1;
            assert!(steps > 1 && (dx == 0 || dz == 0 || dx.abs() == dz.abs()));
            let mut current = origin;
            let mut cost = 0.;
            for k in 1..=steps {
                let next = data.edges[current]
                    .iter()
                    .find(|e| {
                        grid(e.target) == (x + k * dx.signum(), z + k * dz.signum())
                            && data.nodes[e.target].surface.point[1]
                                == data.nodes[origin].surface.point[1]
                    })
                    .expect("missing directed walking segment");
                current = next.target;
                cost += next.cost;
            }
            assert_eq!(current, edge.target);
            assert!((edge.cost - cost).abs() < 1e-4);
        }
    }
    assert!(retained_long > 0 && omitted > 0);
    println!(
        "Native walking links: exhaustive {}, retained {}, replaced {} by equal-length routes; retained long links {}",
        full.count,
        mesh.stats().directed_edges,
        omitted,
        retained_long
    );
}

#[test]
fn batched_graph_preserves_ordered_edges_and_routes_with_a_tight_work_budget() {
    let mut scene = base();
    block(&mut scene, [0., 1., 0.], [0.12, 1., 1.5]);
    block(&mut scene, [1.5, 0.1, 1.], [0.5, 0.1, 0.5]);
    block(&mut scene, [0., 2.9, 0.], [2., 0.1, 2.]);
    let source = source(&scene);
    let mut budget = NavWorkBudget::new(100_000_000).unwrap();
    let parallel = LayeredNavMesh::build(source.clone(), settings(), &mut budget).unwrap();
    let mut exact = NavWorkBudget::new(budget.stats().used).unwrap();
    let serial = LayeredNavMesh::build(source, settings(), &mut exact).unwrap();
    assert_eq!(parallel.stats(), serial.stats());
    assert!(parallel.stats().directed_edges > NavQueryWorld::MAX_WALK_BATCH);
    for (a, b) in parallel.data.edges.iter().zip(&serial.data.edges) {
        let entries = |list: &[Edge]| {
            list.iter()
                .map(|e| (e.target, e.cost.to_bits()))
                .collect::<Vec<_>>()
        };
        assert_eq!(entries(a), entries(b));
    }
    assert_eq!(
        path(&parallel, [-2., 0., 0.], [2., 0., 0.]).points(),
        path(&serial, [-2., 0., 0.], [2., 0., 0.]).points()
    );
}

#[test]
fn real_wall_requires_detour_and_smoothing_never_cuts_through_it() {
    let mut scene = base();
    block(&mut scene, [0., 1., 0.], [0.12, 1., 1.5]);
    let nav = mesh(&scene);
    let route = path(&nav, [-2., 0., 0.], [2., 0., 0.]);
    assert!(route.points().iter().any(|p| p[2].abs() > 1.6));
    let smooth = nav
        .smooth_path(&route, &mut NavWorkBudget::new(1000000).unwrap())
        .unwrap();
    assert!(smooth.points().len() > 2);
    assert!(smooth.points().len() <= route.points().len());
    assert_eq!(smooth.points().first(), route.points().first());
    assert_eq!(smooth.points().last(), route.points().last());
    assert!(
        nav.is_walkable([-2., 0., 0.], &mut NavWorkBudget::new(10000).unwrap())
            .unwrap()
    );
    assert!(
        !nav.is_walkable([0., 0., 0.], &mut NavWorkBudget::new(10000).unwrap())
            .unwrap()
    );
}
#[test]
fn separate_floors_and_sealed_rooms_report_no_route_instead_of_false_success() {
    let mut scene = base();
    block(&mut scene, [0., 2.9, 0.], [4., 0.1, 4.]);
    let nav = mesh(&scene);
    assert!(nav.nodes().any(|n| n.surface.point[1] > 2.9));
    assert!(nav.nodes().any(|n| n.surface.point[1].abs() < 0.001));
    assert!(matches!(
        nav.find_path(
            [-2., 0., 0.],
            [2., 3., 0.],
            &mut NavSearchBudget::new(100000).unwrap(),
            &mut NavWorkBudget::new(1000000).unwrap()
        ),
        Err(NavError::NoPath)
    ));
    let mut scene = base();
    for x in [0., 2.] {
        block(&mut scene, [x, 1., 0.], [0.1, 1., 1.1]);
    }
    for z in [-1., 1.] {
        block(&mut scene, [1., 1., z], [1.1, 1., 0.1]);
    }
    let nav = mesh(&scene);
    assert!(matches!(
        nav.find_path(
            [-2., 0., 0.],
            [1., 0., 0.],
            &mut NavSearchBudget::new(100000).unwrap(),
            &mut NavWorkBudget::new(1000000).unwrap()
        ),
        Err(NavError::NoPath)
    ));
}
#[test]
fn quarter_metre_grid_preserves_native_walkability_on_short_stair_treads() {
    let mut scene = base();
    for i in 0..4 {
        let height = (i + 1) as f32 * 0.2;
        block(
            &mut scene,
            [-1.2 + i as f32 * 0.4, height / 2., 0.],
            [0.2, height / 2., 1.],
        );
    }
    block(&mut scene, [1., 0.4, 0.], [0.8, 0.4, 1.]);
    let settings = NavSettings {
        bounds: [[-2., -1., -0.8], [2., 3., 0.8]],
        cell_size: 0.25,
        ..Default::default()
    };
    let start = [-1.8, 0., 0.];
    let goal = [1.5, 0.8, 0.];
    let world = source(&scene).prepare();
    assert!(
        world
            .walk_connection(
                start,
                goal,
                settings.character,
                settings.clearance_margin,
                &mut NavWorkBudget::new(100000).unwrap()
            )
            .unwrap(),
        "the real native motor must first prove this staircase walkable"
    );
    assert!(
        world
            .walk_connection(
                goal,
                start,
                settings.character,
                settings.clearance_margin,
                &mut NavWorkBudget::new(100000).unwrap()
            )
            .unwrap(),
        "the real native motor must also prove the descent walkable"
    );
    let nav = LayeredNavMesh::build(
        source(&scene),
        settings,
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap();
    let route = path(&nav, start, goal);
    assert!(route.points().iter().any(|p| p[1] > 0.79));
    let descending = path(&nav, goal, start);
    assert_eq!(descending.points().last().copied(), Some(start));
}
#[test]
fn quarter_metre_grid_uses_real_character_steps_to_reach_higher_platform() {
    let mut scene = base();
    for i in 0..4 {
        let h = (i + 1) as f32 * 0.2;
        block(
            &mut scene,
            [-1.5 + i as f32 * 0.6, h / 2., 0.],
            [0.3, h / 2., 1.],
        );
    }
    block(&mut scene, [1.8, 0.4, 0.], [1.2, 0.4, 1.]);
    let nav = LayeredNavMesh::build(
        source(&scene),
        NavSettings {
            cell_size: 0.25,
            ..settings()
        },
        &mut NavWorkBudget::new(20000000).unwrap(),
    )
    .unwrap();
    let route = path(&nav, [-2.5, 0., 0.], [2.5, 0.8, 0.]);
    assert!(route.points().iter().any(|p| p[1] > 0.79));
}
#[test]
fn fifty_path_requests_share_a_real_counted_search_budget_and_exhaustion_is_explicit() {
    let mut scene = base();
    block(&mut scene, [0., 1., 0.], [0.12, 1., 1.5]);
    let nav = mesh(&scene);
    let mut search = NavSearchBudget::new(1000000).unwrap();
    let mut geometry = NavWorkBudget::new(1000000).unwrap();
    for i in 0..50 {
        let z = -2. + i as f32 * 0.05;
        let before = search.stats().used;
        let route = nav
            .find_path([-2., 0., z], [2., 0., -z], &mut search, &mut geometry)
            .unwrap();
        assert!(search.stats().used > before);
        assert!(route.points().len() > 1);
    }
    assert!(search.stats().expanded >= 50 && search.stats().used <= 1000000);
    let mut tiny = NavSearchBudget::new(1).unwrap();
    assert!(matches!(
        nav.find_path([-2., 0., 0.], [2., 0., 0.], &mut tiny, &mut geometry),
        Err(NavError::SearchBudget)
    ));
    assert_eq!(tiny.stats().used, 1);
}
#[test]
fn invalid_settings_capacity_and_work_guards_never_return_partial_meshes() {
    let scene = base();
    for settings in [
        NavSettings {
            cell_size: 0.1,
            ..settings()
        },
        NavSettings {
            max_columns: 1,
            ..settings()
        },
        NavSettings {
            max_nodes: 1,
            ..settings()
        },
        NavSettings {
            max_edges: 1,
            ..settings()
        },
    ] {
        assert!(
            LayeredNavMesh::build(
                source(&scene),
                settings,
                &mut NavWorkBudget::new(1000000).unwrap()
            )
            .is_err()
        );
    }
    let mut tiny = NavWorkBudget::new(1).unwrap();
    assert!(LayeredNavMesh::build(source(&scene), settings(), &mut tiny).is_err());
    assert_eq!(tiny.stats().used, 1);
    let nav = mesh(&scene);
    let route = path(&nav, [-2., 0., 0.], [2., 0., 0.]);
    let other = mesh(&scene);
    assert!(matches!(
        other.smooth_path(&route, &mut NavWorkBudget::new(100000).unwrap()),
        Err(NavError::Invalid(_))
    ));
    assert!(matches!(
        nav.find_path(
            [f32::NAN, 0., 0.],
            [2., 0., 0.],
            &mut NavSearchBudget::new(1000).unwrap(),
            &mut NavWorkBudget::new(1000).unwrap()
        ),
        Err(NavError::Invalid(_))
    ));
}

#[test]
fn partial_boundary_cells_remain_walkable_and_goal_links_use_travel_direction() {
    let scene = base();
    let nav = LayeredNavMesh::build(
        source(&scene),
        NavSettings {
            bounds: [[-1., -1., -1.], [1.1, 3., 1.2]],
            ..settings()
        },
        &mut NavWorkBudget::new(1000000).unwrap(),
    )
    .unwrap();
    assert!(
        nav.is_walkable([1.08, 0., 1.15], &mut NavWorkBudget::new(10000).unwrap())
            .unwrap()
    );
    let route = path(&nav, [-0.8, 0., -0.8], [1.08, 0., 1.15]);
    assert_eq!(route.points().last(), Some(&[1.08, 0., 1.15]));
    let mut scene = base();
    block(&mut scene, [0.49, 0.4, 0.49], [0.005, 0.4, 0.005]);
    let nav = LayeredNavMesh::build(
        source(&scene),
        NavSettings {
            bounds: [[0., -1., 0.], [1., 3., 1.]],
            endpoint_snap: 1.0,
            ..settings()
        },
        &mut NavWorkBudget::new(1000000).unwrap(),
    )
    .unwrap();
    let elevated = [0.49, 0.8, 0.49];
    assert!(
        nav.endpoint(
            elevated,
            EndpointRole::Start,
            &mut NavWorkBudget::new(100000).unwrap()
        )
        .is_ok(),
        "falling from the platform should reach the lower cell"
    );
    assert!(
        matches!(
            nav.endpoint(
                elevated,
                EndpointRole::Goal,
                &mut NavWorkBudget::new(100000).unwrap()
            ),
            Err(NavError::Endpoint)
        ),
        "walking from the lower cell cannot climb this platform"
    );
    assert!(matches!(
        nav.find_path(
            [0.1, 0., 0.1],
            elevated,
            &mut NavSearchBudget::new(10000).unwrap(),
            &mut NavWorkBudget::new(100000).unwrap()
        ),
        Err(NavError::Endpoint)
    ));
}

#[test]
fn partial_grid_octile_cost_matches_independent_relaxation_reference() {
    let mut scene = base();
    block(&mut scene, [0., 1., 0.], [0.1, 1., 0.7]);
    let nav = LayeredNavMesh::build(
        source(&scene),
        NavSettings {
            bounds: [[-1.5, -1., -1.5], [1.65, 3., 1.8]],
            ..settings()
        },
        &mut NavWorkBudget::new(2000000).unwrap(),
    )
    .unwrap();
    let a = [-1.2, 0., -1.2];
    let b = [1.6, 0., 1.7];
    let mut geometry = NavWorkBudget::new(100000).unwrap();
    let first = nav.endpoint(a, EndpointRole::Start, &mut geometry).unwrap();
    let last = nav.endpoint(b, EndpointRole::Goal, &mut geometry).unwrap();
    let mut costs = vec![f32::INFINITY; nav.data.nodes.len()];
    costs[first] = 0.;
    for _ in 0..costs.len() {
        let mut changed = false;
        for (i, edges) in nav.data.edges.iter().enumerate() {
            for edge in edges {
                let candidate = costs[i] + edge.cost;
                if candidate < costs[edge.target] {
                    costs[edge.target] = candidate;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let route = path(&nav, a, b);
    let measured = route
        .points()
        .windows(2)
        .map(|x| distance(x[0], x[1]))
        .sum::<f32>();
    let expected = costs[last]
        + distance(a, nav.data.nodes[first].surface.point)
        + distance(b, nav.data.nodes[last].surface.point);
    assert!(
        (measured - expected).abs() < 0.0001,
        "A* {measured} / reference {expected}"
    );
}

#[test]
fn a_clear_doorway_corner_endpoint_attaches_to_a_reachable_neighboring_cell() {
    let mut scene = base();
    block(&mut scene, [0., 1., 0.], [0.12, 1., 1.5]);
    let nav = LayeredNavMesh::build(
        source(&scene),
        NavSettings {
            bounds: [[-4., -1., -3.], [4., 3., 3.]],
            ..settings()
        },
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap();
    let point = [0.46127874, 0.018058002, -1.6354281];
    assert!(
        nav.is_walkable(point, &mut NavWorkBudget::new(100000).unwrap())
            .unwrap(),
        "a physically free point beside the door must not depend on a blocked cell center"
    );
    assert!(
        nav.find_path(
            point,
            [3., 0., 0.],
            &mut NavSearchBudget::new(100000).unwrap(),
            &mut NavWorkBudget::new(1000000).unwrap()
        )
        .is_ok()
    );
    assert!(
        nav.find_path(
            [3., 0., 0.],
            point,
            &mut NavSearchBudget::new(100000).unwrap(),
            &mut NavWorkBudget::new(1000000).unwrap()
        )
        .is_ok()
    );
    assert!(
        !nav.is_walkable([0., 0., 0.], &mut NavWorkBudget::new(100000).unwrap())
            .unwrap(),
        "neighbor attachment cannot escape an occupied endpoint"
    );
}

#[test]
fn a_motor_beside_the_street_wall_can_walk_out_of_the_extra_planning_margin() {
    let mut scene = Scene::new();
    block(&mut scene, [0., -0.15, 0.], [9., 0.15, 11.]);
    block(&mut scene, [-2., 1.2, 0.95], [0.1, 1.2, 1.05]);
    let settings = NavSettings {
        bounds: [[-2.5, -0.5, 0.], [1., 2.8, 5.]],
        cell_size: 0.25,
        ..Default::default()
    };
    let graph = LayeredNavMesh::build(
        source(&scene),
        settings,
        &mut NavWorkBudget::new(10_000_000).unwrap(),
    )
    .unwrap();
    let beside_wall = [-1.5730039, 0.017576, 1.063225];
    let player = [-0.0308602, 0.017478, 4.40212];
    let search = |a, b| {
        graph.find_path(
            a,
            b,
            &mut NavSearchBudget::new(100_000).unwrap(),
            &mut NavWorkBudget::new(1_000_000).unwrap(),
        )
    };
    let route = search(beside_wall, player).expect("a grounded motor can step away from this wall");
    assert_eq!(route.points().first(), Some(&beside_wall));
    assert_eq!(route.points().last(), Some(&player));
    assert!(matches!(
        search(player, beside_wall),
        Err(NavError::Endpoint)
    ));
    assert!(matches!(
        search([-1.65, 0.017576, 1.063225], player),
        Err(NavError::Endpoint)
    ));
}

#[test]
fn a_reachable_goal_near_a_wall_never_attaches_to_an_unenterable_skin_strip() {
    for half_height in [0.6, 3.] {
        let mut scene = base();
        block(&mut scene, [0.1, 1., 0.], [0.1, 1., 2.]);
        let settings = NavSettings {
            character: engine_scene::CharacterConfig {
                standing_half_height: half_height,
                ..Default::default()
            },
            bounds: [[-2.95, -1., -1.], [1.05, 3., 1.]],
            cell_size: 0.25,
            ..Default::default()
        };
        let start = [-2., 0., 0.125];
        let goal = [-0.44, 0., 0.125];
        let world = source(&scene).prepare();
        assert!(
            world
                .walk_connection(
                    start,
                    goal,
                    settings.character,
                    settings.clearance_margin,
                    &mut NavWorkBudget::new(100000).unwrap()
                )
                .unwrap()
        );
        let nav = LayeredNavMesh::build(
            source(&scene),
            settings,
            &mut NavWorkBudget::new(10000000).unwrap(),
        )
        .unwrap();
        let route = path(&nav, start, goal);
        assert_eq!(route.points().last().copied(), Some(goal));
        let reverse = path(&nav, goal, start);
        assert_eq!(reverse.points().last().copied(), Some(start));
    }
}
#[test]
fn endpoint_neighbor_scan_exhaustion_is_explicit_without_returning_a_false_path() {
    let mut scene = base();
    block(&mut scene, [0., 1., 0.], [0.12, 1., 1.5]);
    let nav = LayeredNavMesh::build(
        source(&scene),
        NavSettings {
            bounds: [[-4., -1., -3.], [4., 3., 3.]],
            ..settings()
        },
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap();
    let point = [0.46127874, 0.018058002, -1.6354281];
    assert!(matches!(
        nav.is_walkable(point, &mut NavWorkBudget::new(1).unwrap()),
        Err(NavError::Geometry(NavGeometryError::Limit(_)))
    ));
    assert!(
        nav.is_walkable(point, &mut NavWorkBudget::new(100000).unwrap())
            .unwrap()
    );
}
