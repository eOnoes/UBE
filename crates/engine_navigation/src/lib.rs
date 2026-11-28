//! Layered static navigation from actual immutable collision geometry.
//! Includes regional updates, resumable searches and guarded build workers.
//! Runtime obstacle/agent services remain separate.
mod links;
mod region;
mod worker;
pub use worker::{
    NavBuildPoll, NavBuildTicket, NavBuildWorker, NavDiscardReason, NavOwner, NavShutdownStats,
};
mod search;
use engine_physics::{
    NavGeometryError, NavGeometryKey, NavGeometrySnapshot, NavQueryWorld, NavSurface,
    NavWorkBudget, NavWorkStats,
};
pub use region::{NavProvider, NavRegion, NavUpdateStats};
pub use search::{NavSearch, NavSearchMemory, NavSearchStatus};
use std::{cmp::Ordering, collections::BinaryHeap, sync::Arc};

pub use engine_scene::{NavSettings, NavSettingsError};
impl From<NavSettingsError> for NavError {
    fn from(error: NavSettingsError) -> Self {
        match error {
            NavSettingsError::Invalid(message) => Self::Invalid(message),
            NavSettingsError::Limit(message) => Self::Limit(message),
        }
    }
}
#[derive(Clone, Debug, thiserror::Error)]
pub enum NavError {
    #[error("navigation build worker is busy")]
    Busy,
    #[error("invalid navigation request: {0}")]
    Invalid(&'static str),
    #[error("navigation capacity: {0}")]
    Limit(&'static str),
    #[error(transparent)]
    Geometry(#[from] NavGeometryError),
    #[error("no walkable surface at endpoint")]
    Endpoint,
    #[error("no connected walking route")]
    NoPath,
    #[error("path search work budget exhausted")]
    SearchBudget,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavBuildStats {
    pub columns: usize,
    pub sampled_columns: usize,
    pub nodes: usize,
    pub directed_edges: usize,
    /// Longer candidates already connected by native-verified level steps.
    pub redundant_candidates: usize,
    pub work: NavWorkStats,
}
#[derive(Clone, Debug)]
pub struct NavNode {
    pub surface: NavSurface,
    column: usize,
}
#[derive(Clone, Copy)]
struct Edge {
    target: usize,
    cost: f32,
}
struct MeshData {
    settings: NavSettings,
    dimensions: [usize; 2],
    columns: Vec<Vec<usize>>,
    nodes: Vec<NavNode>,
    edges: Vec<Vec<Edge>>,
    world: NavQueryWorld,
    stats: NavBuildStats,
}
#[derive(Clone)]
pub struct LayeredNavMesh {
    data: Arc<MeshData>,
    publication: Arc<()>,
}
#[derive(Clone)]
pub struct NavPath {
    points: Vec<[f32; 3]>,
    geometry: NavGeometryKey,
    publication: Arc<()>,
    pub stats: NavSearchStats,
}
impl NavPath {
    pub fn points(&self) -> &[[f32; 3]] {
        &self.points
    }
    pub fn geometry_key(&self) -> NavGeometryKey {
        self.geometry.clone()
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavSearchStats {
    pub expanded: usize,
    pub edge_visits: usize,
    pub used: usize,
    pub peak_open: usize,
}
pub struct NavSearchBudget {
    limit: usize,
    stats: NavSearchStats,
}
impl NavSearchBudget {
    pub fn new(limit: usize) -> Result<Self, NavError> {
        if !(1..=10000000).contains(&limit) {
            return Err(NavError::Invalid("search budget must be1..10000000"));
        }
        Ok(Self {
            limit,
            stats: NavSearchStats::default(),
        })
    }
    pub fn stats(&self) -> NavSearchStats {
        self.stats
    }
    pub fn remaining(&self) -> usize {
        self.limit - self.stats.used
    }
    fn charge(&mut self) -> Result<(), NavError> {
        if self.stats.used == self.limit {
            return Err(NavError::SearchBudget);
        }
        self.stats.used += 1;
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct Open {
    node: usize,
    g: f32,
    f: f32,
}
impl PartialEq for Open {
    fn eq(&self, b: &Self) -> bool {
        self.node == b.node && self.g == b.g && self.f == b.f
    }
}
impl Eq for Open {}
impl Ord for Open {
    fn cmp(&self, b: &Self) -> Ordering {
        b.f.total_cmp(&self.f)
            .then_with(|| b.g.total_cmp(&self.g))
            .then_with(|| b.node.cmp(&self.node))
    }
}
impl PartialOrd for Open {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f32>()
        .sqrt()
}
fn heuristic(a: usize, b: usize, dimensions: [usize; 2], settings: &NavSettings) -> f32 {
    let x = (a % dimensions[0]).abs_diff(b % dimensions[0]) as f32;
    let z = (a / dimensions[0]).abs_diff(b / dimensions[0]) as f32;
    // Octile grid distance scaled by the smallest actual cell-centre spacing.
    // This remains admissible when the final cells cover partial bounds.
    let mut spacing = settings.cell_size;
    for (axis, dim) in [(0, dimensions[0]), (2, dimensions[1])] {
        if dim > 1 {
            let tail = settings.bounds[1][axis]
                - settings.bounds[0][axis]
                - (dim - 1) as f32 * settings.cell_size;
            spacing = spacing.min((settings.cell_size + tail) * 0.5);
        }
    }
    (x.max(z) + (std::f32::consts::SQRT_2 - 1.) * x.min(z)) * spacing
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EndpointRole {
    Start,
    Goal,
    Walkability,
}

impl LayeredNavMesh {
    /// Worker-safe synchronous kernel. Runtime must publish under both its scene
    /// lifecycle and current geometry key; this function does not mutate an owner.
    pub fn build(
        source: NavGeometrySnapshot,
        settings: NavSettings,
        budget: &mut NavWorkBudget,
    ) -> Result<Self, NavError> {
        let dimensions = settings.dimensions()?;
        let count = dimensions[0] * dimensions[1];
        let world = source.prepare();
        let mut samples = Vec::with_capacity(count);
        let mut remaining = settings.max_nodes;
        for column in 0..count {
            samples.push(Self::sample_column(
                &world,
                &settings,
                dimensions,
                column,
                &mut remaining,
                budget,
            )?);
        }
        Self::from_samples(world, settings, dimensions, samples, count, budget)
    }
    fn column_center(settings: &NavSettings, dimensions: [usize; 2], column: usize) -> [f32; 2] {
        let x = column % dimensions[0];
        let z = column / dimensions[0];
        let left = settings.bounds[0][0] + x as f32 * settings.cell_size;
        let near = settings.bounds[0][2] + z as f32 * settings.cell_size;
        [
            left + ((left + settings.cell_size).min(settings.bounds[1][0]) - left) * 0.5,
            near + ((near + settings.cell_size).min(settings.bounds[1][2]) - near) * 0.5,
        ]
    }
    fn sample_column(
        world: &NavQueryWorld,
        settings: &NavSettings,
        dimensions: [usize; 2],
        column: usize,
        remaining: &mut usize,
        budget: &mut NavWorkBudget,
    ) -> Result<Vec<NavSurface>, NavError> {
        budget.charge()?;
        let [x, z] = Self::column_center(settings, dimensions, column);
        let mut samples = Vec::new();
        let min_normal = settings
            .character
            .max_climb_angle_degrees
            .to_radians()
            .cos();
        for mut surface in world.source().surfaces_at(
            x,
            z,
            settings.bounds[0][1],
            settings.bounds[1][1],
            settings.max_surfaces_per_column,
            budget,
        )? {
            if surface.normal[1] + 0.00001 < min_normal {
                continue;
            }
            let Some(feet) = world.standing_feet(
                surface.point,
                settings.character,
                settings.clearance_margin,
                budget,
            )?
            else {
                continue;
            };
            if feet[1] < settings.bounds[0][1] || feet[1] > settings.bounds[1][1] {
                continue;
            }
            surface.point = feet;
            if *remaining == 0 {
                return Err(NavError::Limit("walkable nodes"));
            }
            *remaining -= 1;
            samples.push(surface);
        }
        Ok(samples)
    }
    fn from_samples(
        world: NavQueryWorld,
        settings: NavSettings,
        dimensions: [usize; 2],
        samples: Vec<Vec<NavSurface>>,
        sampled_columns: usize,
        budget: &mut NavWorkBudget,
    ) -> Result<Self, NavError> {
        let count = dimensions[0] * dimensions[1];
        if samples.len() != count {
            return Err(NavError::Invalid("column sample dimensions"));
        }
        let mut columns = vec![Vec::new(); count];
        let mut nodes = Vec::new();
        for (column, surfaces) in samples.into_iter().enumerate() {
            budget.charge()?;
            for surface in surfaces {
                if nodes.len() == settings.max_nodes {
                    return Err(NavError::Limit("walkable nodes"));
                }
                columns[column].push(nodes.len());
                nodes.push(NavNode { surface, column });
            }
        }
        let mut edges = vec![Vec::new(); nodes.len()];
        let mut walks = links::WalkingLinks {
            world: &world,
            settings: &settings,
            nodes: &nodes,
            dimensions,
            columns: &columns,
            redundant: 0,
            count: 0,
            pending: Vec::new(),
        };
        // Capsule clearance can leave a blocked column beside an otherwise
        // climbable curb. Short cardinal walking links bridge that radius band;
        // every link is verified with the actual fixed-step character controller.
        let reach = (2.
            * NavQueryWorld::clearance_radius(settings.character, settings.clearance_margin)?
            / settings.cell_size)
            .ceil()
            + 1.;
        if reach > settings.max_connection_cells as f32 {
            return Err(NavError::Invalid(
                "profile requires a larger walking-connection cell limit",
            ));
        }
        let reach = reach as i32;
        for diagonal in [false, true] {
            walks.connect(&mut edges, 1..=1, diagonal, None, budget)?;
        }
        let open_floor =
            links::OpenFloor::from_adjacent(dimensions, &columns, &nodes, &edges, budget)?;
        for diagonal in [false, true] {
            walks.connect(&mut edges, 2..=reach, diagonal, Some(&open_floor), budget)?;
        }
        let edge_count = walks.count;
        let stats = NavBuildStats {
            columns: count,
            sampled_columns,
            nodes: nodes.len(),
            directed_edges: edge_count,
            redundant_candidates: walks.redundant,
            work: budget.stats(),
        };
        Ok(Self {
            publication: Arc::new(()),
            data: Arc::new(MeshData {
                settings,
                dimensions,
                columns,
                nodes,
                edges,
                world,
                stats,
            }),
        })
    }
    pub fn stats(&self) -> NavBuildStats {
        self.data.stats
    }
    pub fn geometry_key(&self) -> NavGeometryKey {
        self.data.world.key()
    }
    pub fn nodes(&self) -> impl Iterator<Item = &NavNode> {
        self.data.nodes.iter()
    }
    fn endpoint(
        &self,
        point: [f32; 3],
        role: EndpointRole,
        budget: &mut NavWorkBudget,
    ) -> Result<usize, NavError> {
        if !point.iter().all(|v| v.is_finite()) {
            return Err(NavError::Invalid("endpoint is nonfinite"));
        }
        let s = &self.data.settings;
        if point[0] < s.bounds[0][0]
            || point[0] >= s.bounds[1][0]
            || point[2] < s.bounds[0][2]
            || point[2] >= s.bounds[1][2]
        {
            return Err(NavError::Endpoint);
        }
        // A physical actor can be pressed into the optional navigation buffer.
        // Its first step may leave using the real motor envelope. Candidate
        // graph nodes, ordinary links, walkability probes and goals keep the
        // full margin. walk_connection still requires clearance and support
        // at both ends and sweeps the controller along the whole first link.
        let margin = if role == EndpointRole::Start
            && s.clearance_margin > 0.
            && !self
                .data
                .world
                .capsule_clear(point, s.character, s.clearance_margin, budget)?
        {
            0.
        } else {
            s.clearance_margin
        };
        let x = ((point[0] - s.bounds[0][0]) / s.cell_size).floor() as usize;
        let z = ((point[2] - s.bounds[0][2]) / s.cell_size).floor() as usize;
        let own = z * self.data.dimensions[0] + x;
        let mut candidates = Vec::new();
        candidates
            .try_reserve_exact(s.max_surfaces_per_column)
            .map_err(|_| NavError::Limit("endpoint candidate allocation"))?;
        budget.charge()?;
        for &id in &self.data.columns[own] {
            budget.charge()?;
            if (self.data.nodes[id].surface.point[1] - point[1]).abs() <= s.endpoint_snap {
                candidates.push(id);
            }
        }
        let height = |id: usize| (self.data.nodes[id].surface.point[1] - point[1]).abs();
        let horizontal = |id: usize| {
            let p = self.data.nodes[id].surface.point;
            (p[0] - point[0]).powi(2) + (p[2] - point[2]).powi(2)
        };
        let connected = |id: usize, budget: &mut NavWorkBudget| -> Result<bool, NavError> {
            let center = self.data.nodes[id].surface.point;
            let (from, to) = if role != EndpointRole::Goal {
                (point, center)
            } else {
                (center, point)
            };
            Ok(self
                .data
                .world
                .walk_connection(from, to, s.character, margin, budget)?)
        };
        candidates.sort_by(|&a, &b| height(a).total_cmp(&height(b)).then_with(|| a.cmp(&b)));
        for &id in &candidates {
            if connected(id, budget)? {
                return Ok(id);
            }
        }
        // A clear continuous position can lie in a column whose CENTER is
        // blocked, particularly after following a smoothed doorway corner.
        // Attach through a real directional walk to nearby cells; never teleport
        // or treat a geometric-budget failure as a definitive missing route.
        let reach = s.endpoint_snap.max(s.cell_size);
        let range = |axis: usize, dimension: usize| {
            let index = |v: f32| {
                (((v - s.bounds[0][axis]) / s.cell_size).floor().max(0.) as usize)
                    .min(dimension - 1)
            };
            index(point[axis] - reach)..=index(point[axis] + reach)
        };
        let xs = range(0, self.data.dimensions[0]);
        let zs = range(2, self.data.dimensions[1]);
        candidates.clear();
        candidates
            .try_reserve_exact(xs.clone().count() * zs.clone().count() * s.max_surfaces_per_column)
            .map_err(|_| NavError::Limit("endpoint candidate allocation"))?;
        for nz in zs {
            for nx in xs.clone() {
                let column = nz * self.data.dimensions[0] + nx;
                if column == own {
                    continue;
                }
                budget.charge()?;
                for &id in &self.data.columns[column] {
                    budget.charge()?;
                    if height(id) <= s.endpoint_snap && horizontal(id) <= reach * reach {
                        candidates.push(id);
                    }
                }
            }
        }
        candidates.sort_by(|&a, &b| {
            height(a)
                .total_cmp(&height(b))
                .then_with(|| horizontal(a).total_cmp(&horizontal(b)))
                .then_with(|| a.cmp(&b))
        });
        for id in candidates {
            if connected(id, budget)? {
                return Ok(id);
            }
        }
        Err(NavError::Endpoint)
    }
    pub fn is_walkable(
        &self,
        point: [f32; 3],
        budget: &mut NavWorkBudget,
    ) -> Result<bool, NavError> {
        match self.endpoint(point, EndpointRole::Walkability, budget) {
            Ok(_) => Ok(true),
            Err(NavError::Endpoint) => Ok(false),
            Err(e) => Err(e),
        }
    }
    /// Bounded deterministic A*. Work includes heap pops and directed edge
    /// visits; exhaustion returns an explicit error and never a partial route.
    pub fn find_path(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        budget: &mut NavSearchBudget,
        geometry_work: &mut NavWorkBudget,
    ) -> Result<NavPath, NavError> {
        let mut search = self.begin_search(start, goal, geometry_work)?;
        loop {
            match search.advance(budget, 100000)? {
                NavSearchStatus::Complete => {
                    return search
                        .take_path()
                        .ok_or(NavError::Invalid("completed search lost its path"));
                }
                NavSearchStatus::NoPath => return Err(NavError::NoPath),
                NavSearchStatus::Failed => return Err(NavError::Invalid("search failed")),
                NavSearchStatus::Pending if budget.remaining() == 0 => {
                    return Err(NavError::SearchBudget);
                }
                NavSearchStatus::Pending => {}
            }
        }
    }
    /// Each shortcut uses the same real controller; walls/clearance/step limits
    /// are checked again. The budget may reject smoothing without changing input.
    pub fn smooth_path(
        &self,
        path: &NavPath,
        budget: &mut NavWorkBudget,
    ) -> Result<NavPath, NavError> {
        if !self.path_is_current(path) {
            return Err(NavError::Invalid("path belongs to another mesh"));
        }
        let mut points = vec![path.points[0]];
        let mut index = 0;
        while index + 1 < path.points.len() {
            let mut next = index + 1;
            for candidate in (index + 1..path.points.len()).rev() {
                budget.charge()?;
                if self.data.world.walk_connection(
                    path.points[index],
                    path.points[candidate],
                    self.data.settings.character,
                    self.data.settings.clearance_margin,
                    budget,
                )? {
                    next = candidate;
                    break;
                }
            }
            points.push(path.points[next]);
            index = next;
        }
        Ok(NavPath {
            points,
            geometry: self.geometry_key(),
            publication: self.publication.clone(),
            stats: path.stats,
        })
    }
}
#[cfg(test)]
mod tests;
