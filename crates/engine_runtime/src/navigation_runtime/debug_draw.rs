//! Presentation-only, bounded extraction of current baked cells and NPC routes.
use super::*;
use engine_render::{DebugLine, MAX_DEBUG_LINES};
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationDebugOptions {
    pub profile: Option<u8>,
    pub cells: bool,
    pub paths: bool,
    pub max_cells: usize,
    pub max_lines: usize,
    pub height_offset: f32,
}
impl Default for NavigationDebugOptions {
    fn default() -> Self {
        Self {
            profile: None,
            cells: false,
            paths: false,
            max_cells: 2048,
            max_lines: 16384,
            height_offset: 0.03,
        }
    }
}
impl NavigationDebugOptions {
    pub fn validate(self) -> Result<(), String> {
        if self
            .profile
            .is_some_and(|p| usize::from(p) >= engine_scene::MAX_NAV_PROFILES)
            || self.max_cells > 65536
            || self.max_lines > MAX_DEBUG_LINES
            || !self.height_offset.is_finite()
            || !(0.0..=1.0).contains(&self.height_offset)
        {
            return Err("navigation debug profile/cells/lines/height outside finite bounds".into());
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavigationDebugStats {
    pub ready_profiles: usize,
    pub stale_profiles: usize,
    pub total_cells: usize,
    pub drawn_cells: usize,
    pub dropped_cells: usize,
    pub total_path_segments: usize,
    pub drawn_path_segments: usize,
    pub dropped_path_segments: usize,
    pub lines: usize,
    pub capture_operations: u64,
}
#[derive(Clone, Debug, Default)]
pub struct NavigationDebugGeometry {
    pub lines: Vec<DebugLine>,
    pub stats: NavigationDebugStats,
}
impl NavigationRuntime {
    /// Does not poll workers, advance time/input or change saved state. Omitted
    /// work is counted explicitly. Routes get priority over the sampled grid.
    pub(crate) fn debug_geometry(
        &self,
        scene: &Scene,
        physics: &PhysicsWorld,
        options: NavigationDebugOptions,
    ) -> Result<NavigationDebugGeometry, String> {
        options.validate()?;
        let mut out = NavigationDebugGeometry::default();
        if !options.cells && !options.paths {
            return Ok(out);
        }
        let mut current = BTreeMap::new();
        let mut budget = NavWorkBudget::new(500000).expect("valid diagnostic capture budget");
        for (&slot, profile) in &self.profiles {
            if options.profile.is_some_and(|p| p != slot) {
                continue;
            }
            let Some(graph) = profile.worker.graph() else {
                continue;
            };
            if scene.physics_changes_pending()
                || !scene.mesh_colliders_resolved()
                || !scene.nav_worlds().any(|(_, v)| v == &profile.definition)
            {
                out.stats.stale_profiles += 1;
                continue;
            }
            let key = physics
                .navigation_geometry(
                    NavGeometryFilter {
                        mask: profile.definition.mask,
                        interaction: profile.definition.layers,
                    },
                    Default::default(),
                )
                .and_then(|s| s.with_scene_obstacles(scene, &mut budget))
                .map(|s| s.key());
            if !key.is_ok_and(|key| key == graph.geometry_key()) {
                out.stats.stale_profiles += 1;
                continue;
            }
            current.insert(slot, graph);
            out.stats.ready_profiles += 1;
            if options.cells {
                out.stats.total_cells += graph.stats().nodes;
            }
        }
        let paths = if options.paths {
            self.agents
                .values()
                .filter_map(|a| a.path.as_ref())
                .map(|p| p.points().len().saturating_sub(1))
                .sum::<usize>()
        } else {
            0
        };
        let reserve = out
            .stats
            .total_cells
            .saturating_mul(4)
            .saturating_add(paths)
            .min(options.max_lines);
        out.lines
            .try_reserve_exact(reserve)
            .map_err(|_| "navigation debug line allocation failed".to_owned())?;
        if options.paths {
            for (&id, agent) in &self.agents {
                let Some(graph) = current.get(&agent.definition.profile) else {
                    continue;
                };
                if !scene
                    .find_persistent(id)
                    .and_then(|e| scene.nav_agent(e))
                    .is_some_and(|v| v == &agent.definition)
                {
                    continue;
                }
                let Some(path) = agent.path.as_ref().filter(|p| graph.path_is_current(p)) else {
                    continue;
                };
                out.stats.total_path_segments += path.points().len().saturating_sub(1);
                for segment in path
                    .points()
                    .windows(2)
                    .take(options.max_lines - out.lines.len())
                {
                    let mut start = segment[0];
                    let mut end = segment[1];
                    start[1] += options.height_offset;
                    end[1] += options.height_offset;
                    out.lines.push(DebugLine {
                        start,
                        end,
                        color: [1., 0.75, 0.05, 1.],
                    });
                    out.stats.drawn_path_segments += 1;
                }
            }
        }
        if options.cells {
            for graph in current.values() {
                let settings = graph.settings();
                let count = (options.max_cells - out.stats.drawn_cells)
                    .min((options.max_lines - out.lines.len()) / 4);
                for node in graph.nodes().take(count) {
                    let p = node.surface.point;
                    let n = node.surface.normal;
                    let x = settings.bounds[0][0]
                        + ((p[0] - settings.bounds[0][0]) / settings.cell_size).floor()
                            * settings.cell_size;
                    let z = settings.bounds[0][2]
                        + ((p[2] - settings.bounds[0][2]) / settings.cell_size).floor()
                            * settings.cell_size;
                    let right = (x + settings.cell_size).min(settings.bounds[1][0]);
                    let far = (z + settings.cell_size).min(settings.bounds[1][2]);
                    let point = |x: f32, z: f32| {
                        [
                            x,
                            p[1] - (n[0] * (x - p[0]) + n[2] * (z - p[2])) / n[1]
                                + options.height_offset,
                            z,
                        ]
                    };
                    let corners = [
                        point(x, z),
                        point(right, z),
                        point(right, far),
                        point(x, far),
                    ];
                    for i in 0..4 {
                        out.lines.push(DebugLine {
                            start: corners[i],
                            end: corners[(i + 1) % 4],
                            color: [0.05, 1., 0.75, 1.],
                        });
                    }
                    out.stats.drawn_cells += 1;
                }
            }
        }
        out.stats.lines = out.lines.len();
        out.stats.dropped_cells = out.stats.total_cells - out.stats.drawn_cells;
        out.stats.dropped_path_segments =
            out.stats.total_path_segments - out.stats.drawn_path_segments;
        out.stats.capture_operations = budget.stats().used;
        Ok(out)
    }
}
