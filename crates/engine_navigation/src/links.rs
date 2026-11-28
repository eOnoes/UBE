//! Preserve graph admission order while validating independent walks in batches.
use super::*;

pub(super) struct WalkingLinks<'a> {
    pub world: &'a NavQueryWorld,
    pub settings: &'a NavSettings,
    pub nodes: &'a [NavNode],
    pub columns: &'a [Vec<usize>],
    pub dimensions: [usize; 2],
    pub redundant: usize,
    pub count: usize,
    pub pending: Vec<(usize, usize)>,
}

impl WalkingLinks<'_> {
    pub fn connect(
        &mut self,
        edges: &mut [Vec<Edge>],
        steps: std::ops::RangeInclusive<i32>,
        diagonal: bool,
        open_floor: Option<&OpenFloor>,
        budget: &mut NavWorkBudget,
    ) -> Result<(), NavError> {
        let reach = *steps.end();
        let (nodes, columns, dimensions, settings) =
            (self.nodes, self.columns, self.dimensions, self.settings);
        for id in 0..nodes.len() {
            let from = &nodes[id];
            let x = (from.column % dimensions[0]) as i32;
            let z = (from.column / dimensions[0]) as i32;
            let open_cardinals = !diagonal
                && open_floor
                    .is_some_and(|floor| floor.covers(x - reach, z - reach, x + reach, z + reach));
            for (dx, dz) in if diagonal {
                [(1, 1), (1, -1), (-1, 1), (-1, -1)]
            } else {
                [(1, 0), (-1, 0), (0, 1), (0, -1)]
            } {
                for step in steps.clone() {
                    budget.charge()?;
                    let nx = x + dx * step;
                    let nz = z + dz * step;
                    if nx < 0 || nz < 0 || nx >= dimensions[0] as i32 || nz >= dimensions[1] as i32
                    {
                        continue;
                    }
                    if open_cardinals
                        || (diagonal
                            && open_floor.is_some_and(|floor| {
                                floor.covers(x.min(nx), z.min(nz), x.max(nx), z.max(nz))
                            }))
                    {
                        self.redundant += 1;
                        continue;
                    }
                    let column = nz as usize * dimensions[0] + nx as usize;
                    for &to in &columns[column] {
                        budget.charge()?;
                        let target = &nodes[to];
                        let run = distance(
                            [from.surface.point[0], 0., from.surface.point[2]],
                            [target.surface.point[0], 0., target.surface.point[2]],
                        );
                        let rise = (target.surface.point[1] - from.surface.point[1]).abs();
                        let max_rise = settings
                            .character
                            .step_height
                            .max(settings.character.snap_distance)
                            .max(
                                run * settings
                                    .character
                                    .max_climb_angle_degrees
                                    .to_radians()
                                    .tan(),
                            )
                            + 0.05;
                        if rise > max_rise {
                            continue;
                        }
                        if diagonal {
                            let c1 = z as usize * dimensions[0] + nx as usize;
                            let c2 = nz as usize * dimensions[0] + x as usize;
                            let via = |column: usize| {
                                edges[id].iter().any(|e: &Edge| {
                                    nodes[e.target].column == column
                                        && edges[e.target].iter().any(|n| n.target == to)
                                })
                            };
                            if !via(c1) || !via(c2) {
                                continue;
                            }
                        }
                        self.pending.push((id, to));
                        if self.pending.len() == NavQueryWorld::MAX_WALK_BATCH {
                            self.flush(edges, budget)?;
                        }
                    }
                }
            }
        }
        self.flush(edges, budget)
    }

    fn flush(
        &mut self,
        edges: &mut [Vec<Edge>],
        budget: &mut NavWorkBudget,
    ) -> Result<(), NavError> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let endpoints: Vec<_> = self
            .pending
            .iter()
            .map(|&(from, to)| (self.nodes[from].surface.point, self.nodes[to].surface.point))
            .collect();
        let answers = self.world.walk_connections(
            &endpoints,
            self.settings.character,
            self.settings.clearance_margin,
            budget,
        )?;
        for (((from, to), (start, end)), accepted) in
            self.pending.drain(..).zip(endpoints).zip(answers)
        {
            if accepted {
                if self.count == self.settings.max_edges {
                    return Err(NavError::Limit("directed edges"));
                }
                edges[from].push(Edge {
                    target: to,
                    cost: distance(start, end),
                });
                self.count += 1;
            }
        }
        Ok(())
    }
}

/// A rectangle of single-layer columns with a complete eight-way walking grid.
/// Every link was checked by the native controller in this exact bake. Missing
/// directions, height changes, stacked floors and map borders break the patch.
pub(super) struct OpenFloor {
    stride: usize,
    rows: usize,
    incomplete: Vec<usize>,
}
impl OpenFloor {
    pub fn from_adjacent(
        dimensions: [usize; 2],
        columns: &[Vec<usize>],
        nodes: &[NavNode],
        edges: &[Vec<Edge>],
        budget: &mut NavWorkBudget,
    ) -> Result<Self, NavError> {
        let [width, height] = dimensions;
        let stride = width + 1;
        let mut incomplete = vec![0; stride * (height + 1)];
        for z in 0..height {
            let mut bad_in_row = 0;
            for x in 0..width {
                budget.charge()?;
                let complete = match columns[z * width + x].as_slice() {
                    [id] if x > 0 && z > 0 && x + 1 < width && z + 1 < height => {
                        edges[*id].len() == 8
                            && edges[*id].iter().all(|edge| {
                                let next = &nodes[edge.target];
                                columns[next.column].len() == 1
                                    && next.surface.point[1] == nodes[*id].surface.point[1]
                            })
                    }
                    _ => false,
                };
                bad_in_row += usize::from(!complete);
                incomplete[(z + 1) * stride + x + 1] = incomplete[z * stride + x + 1] + bad_in_row;
            }
        }
        Ok(Self {
            stride,
            rows: height,
            incomplete,
        })
    }
    /// A missing long cardinal could also have served as a corner leg for
    /// another diagonal. The caller checks the full reach around its origin,
    /// so those diagonals also have complete adjacent routes. Elsewhere the
    /// original long cardinal and both native corner witnesses remain required.
    pub fn covers(&self, x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
        if x0 < 0 || z0 < 0 || x1 as usize >= self.stride - 1 || z1 as usize >= self.rows {
            return false;
        }
        let (x0, z0, x1, z1) = (x0 as usize, z0 as usize, x1 as usize + 1, z1 as usize + 1);
        let sum = |x, z| self.incomplete[z * self.stride + x];
        sum(x1, z1) - sum(x1, z0) == sum(x0, z1) - sum(x0, z0)
    }
}
