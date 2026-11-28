//! Resumable deterministic search; no geometry queries or whole-node-array
//! initialization occur inside a frame advance. Sparse fixed pages allocate
//! only as visited, and initialization/reconstruction/reversal consume work.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavSearchStatus {
    Pending,
    Complete,
    NoPath,
    Failed,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavSearchMemory {
    pub initialized_headers: usize,
    pub allocated_pages: usize,
    pub stored_nodes: usize,
}
#[derive(Clone, Copy)]
struct Record {
    g: f32,
    previous: usize,
}
type Page = Box<[Option<Record>; 64]>;
#[derive(Clone, Copy)]
enum Phase {
    Init,
    Pop,
    Edges { node: usize, next: usize },
    Reconstruct { node: usize },
    Reverse { left: usize, right: usize },
    Complete,
    NoPath,
    Failed,
}
pub struct NavSearch {
    mesh: Arc<MeshData>,
    publication: Arc<()>,
    first: usize,
    last: usize,
    start: [f32; 3],
    goal: [f32; 3],
    pages: Vec<Option<Page>>,
    open: BinaryHeap<Open>,
    route: Vec<[f32; 3]>,
    phase: Phase,
    stats: NavSearchStats,
    memory: NavSearchMemory,
    result: Option<NavPath>,
    failure: Option<NavError>,
}
impl LayeredNavMesh {
    /// Endpoint geometry work is charged separately before admission. The mesh
    /// remains immutable and retained across frames; callers must drop/discard
    /// this job when their owner or published geometry/settings version changes.
    pub fn begin_search(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        geometry: &mut NavWorkBudget,
    ) -> Result<NavSearch, NavError> {
        let first = self.endpoint(start, EndpointRole::Start, geometry)?;
        let last = self.endpoint(goal, EndpointRole::Goal, geometry)?;
        Ok(NavSearch {
            mesh: self.data.clone(),
            publication: self.publication.clone(),
            first,
            last,
            start,
            goal,
            pages: Vec::with_capacity(self.data.nodes.len().div_ceil(64)),
            open: BinaryHeap::new(),
            route: Vec::new(),
            phase: Phase::Init,
            stats: NavSearchStats::default(),
            memory: NavSearchMemory::default(),
            result: None,
            failure: None,
        })
    }
}
impl NavSearch {
    pub fn status(&self) -> NavSearchStatus {
        match self.phase {
            Phase::Complete => NavSearchStatus::Complete,
            Phase::NoPath => NavSearchStatus::NoPath,
            Phase::Failed => NavSearchStatus::Failed,
            _ => NavSearchStatus::Pending,
        }
    }
    pub fn stats(&self) -> NavSearchStats {
        self.stats
    }
    pub fn memory(&self) -> NavSearchMemory {
        self.memory
    }
    pub fn geometry_key(&self) -> NavGeometryKey {
        self.mesh.world.key()
    }
    pub fn belongs_to(&self, mesh: &LayeredNavMesh) -> bool {
        Arc::ptr_eq(&self.publication, &mesh.publication)
    }
    pub fn take_path(&mut self) -> Option<NavPath> {
        self.result.take()
    }
    pub fn failure(&self) -> Option<&NavError> {
        self.failure.as_ref()
    }
    fn record(&self, node: usize) -> Option<Record> {
        self.pages
            .get(node / 64)?
            .as_ref()?
            .get(node % 64)
            .copied()
            .flatten()
    }
    fn set_record(&mut self, node: usize, value: Record) {
        let slot = &mut self.pages[node / 64];
        if slot.is_none() {
            *slot = Some(Box::new([None; 64]));
            self.memory.allocated_pages += 1;
        }
        let page = slot.as_mut().expect("initialized search page");
        if page[node % 64].is_none() {
            self.memory.stored_nodes += 1;
        }
        page[node % 64] = Some(value);
    }
    /// At most quantum algorithmic steps, sharing the caller's real frame budget.
    /// Exhaustion is Pending and preserves heap/edge cursor/scores/reconstruction;
    /// a later budget resumes exactly. Allocation is bounded fixed64-record pages.
    /// This is operation accounting, not a CPU-instruction or wall-clock promise.
    pub fn advance(
        &mut self,
        budget: &mut NavSearchBudget,
        quantum: usize,
    ) -> Result<NavSearchStatus, NavError> {
        if !(1..=100000).contains(&quantum) {
            return Err(NavError::Invalid("search quantum must be1..100000"));
        }
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        for _ in 0..quantum {
            if self.status() != NavSearchStatus::Pending || budget.remaining() == 0 {
                break;
            }
            budget.charge()?;
            self.stats.used += 1;
            if let Err(error) = self.step(budget) {
                self.phase = Phase::Failed;
                self.failure = Some(error.clone());
                return Err(error);
            }
        }
        Ok(self.status())
    }
    fn step(&mut self, budget: &mut NavSearchBudget) -> Result<(), NavError> {
        match self.phase {
            Phase::Init => {
                self.pages.push(None);
                self.memory.initialized_headers += 1;
                if self.pages.len() == self.mesh.nodes.len().div_ceil(64) {
                    self.set_record(
                        self.first,
                        Record {
                            g: 0.,
                            previous: usize::MAX,
                        },
                    );
                    self.open.push(Open {
                        node: self.first,
                        g: 0.,
                        f: heuristic(
                            self.mesh.nodes[self.first].column,
                            self.mesh.nodes[self.last].column,
                            self.mesh.dimensions,
                            &self.mesh.settings,
                        ),
                    });
                    self.stats.peak_open = 1;
                    budget.stats.peak_open = budget.stats.peak_open.max(1);
                    self.phase = Phase::Pop;
                }
            }
            Phase::Pop => {
                let Some(next) = self.open.pop() else {
                    self.phase = Phase::NoPath;
                    return Ok(());
                };
                let saved = self
                    .record(next.node)
                    .ok_or(NavError::Invalid("queued node lost its score"))?;
                if next.g > saved.g {
                    return Ok(());
                }
                self.stats.expanded += 1;
                budget.stats.expanded += 1;
                if next.node == self.last {
                    self.route.push(self.goal);
                    self.phase = Phase::Reconstruct { node: self.last };
                } else {
                    self.phase = Phase::Edges {
                        node: next.node,
                        next: 0,
                    };
                }
            }
            Phase::Edges { node, next } => {
                let Some(edge) = self.mesh.edges[node].get(next).copied() else {
                    self.phase = Phase::Pop;
                    return Ok(());
                };
                self.phase = Phase::Edges {
                    node,
                    next: next + 1,
                };
                self.stats.edge_visits += 1;
                budget.stats.edge_visits += 1;
                let saved = self
                    .record(node)
                    .ok_or(NavError::Invalid("expanded node lost its score"))?;
                let candidate = saved.g + edge.cost;
                if self.record(edge.target).is_none_or(|old| candidate < old.g) {
                    if self.open.len() == self.mesh.settings.max_edges {
                        return Err(NavError::Limit("open search entries"));
                    }
                    self.set_record(
                        edge.target,
                        Record {
                            g: candidate,
                            previous: node,
                        },
                    );
                    self.open.push(Open {
                        node: edge.target,
                        g: candidate,
                        f: candidate
                            + heuristic(
                                self.mesh.nodes[edge.target].column,
                                self.mesh.nodes[self.last].column,
                                self.mesh.dimensions,
                                &self.mesh.settings,
                            ),
                    });
                    self.stats.peak_open = self.stats.peak_open.max(self.open.len());
                    budget.stats.peak_open = budget.stats.peak_open.max(self.open.len());
                }
            }
            Phase::Reconstruct { node } => {
                self.route.push(self.mesh.nodes[node].surface.point);
                if self.route.len() > self.mesh.nodes.len() + 1 {
                    return Err(NavError::Invalid("path predecessor cycle"));
                }
                if node == self.first {
                    self.route.push(self.start);
                    self.phase = Phase::Reverse {
                        left: 0,
                        right: self.route.len() - 1,
                    };
                } else {
                    let old = self
                        .record(node)
                        .ok_or(NavError::Invalid("path node lost predecessor"))?;
                    if old.previous == usize::MAX {
                        return Err(NavError::Invalid("path predecessor missing"));
                    }
                    self.phase = Phase::Reconstruct { node: old.previous };
                }
            }
            Phase::Reverse { left, right } => {
                if left < right {
                    self.route.swap(left, right);
                    self.phase = Phase::Reverse {
                        left: left + 1,
                        right: right - 1,
                    };
                } else {
                    self.result = Some(NavPath {
                        points: std::mem::take(&mut self.route),
                        geometry: self.geometry_key(),
                        publication: self.publication.clone(),
                        stats: self.stats,
                    });
                    self.phase = Phase::Complete;
                }
            }
            Phase::Complete | Phase::NoPath | Phase::Failed => {}
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
