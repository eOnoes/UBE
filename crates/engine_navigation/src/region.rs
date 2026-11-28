//! Transactional local surface resampling. Connectivity is refreshed globally
//! against the new immutable geometry, with all operations charged to the caller.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavRegion {
    pub bounds: [[f32; 3]; 2],
}
impl NavRegion {
    pub(super) fn validate(self) -> Result<(), NavError> {
        if !self
            .bounds
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= engine_scene::MAX_COORDINATE)
            || (0..3).any(|i| self.bounds[0][i] > self.bounds[1][i])
        {
            return Err(NavError::Invalid(
                "region bounds must be finite and ordered",
            ));
        }
        Ok(())
    }
    fn covers(self, bounds: [[f32; 3]; 2]) -> bool {
        (0..3).all(|i| self.bounds[0][i] <= bounds[0][i] && self.bounds[1][i] >= bounds[1][i])
    }
}
#[derive(Clone, Debug)]
pub struct NavUpdateStats {
    pub sampled_columns: usize,
    pub reused_columns: usize,
    pub changed_bounds: Vec<[[f32; 3]; 2]>,
    pub build: NavBuildStats,
}
/// Initial layered standing-navigation provider. Builds/updates are synchronous
/// kernels intended for workers; runtime publication must validate owner/version.
pub trait NavProvider: Sized {
    fn build(
        source: NavGeometrySnapshot,
        settings: NavSettings,
        budget: &mut NavWorkBudget,
    ) -> Result<Self, NavError>;
    fn find_path(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        budget: &mut NavSearchBudget,
        geometry: &mut NavWorkBudget,
    ) -> Result<NavPath, NavError>;
    fn update_region(
        &mut self,
        source: NavGeometrySnapshot,
        region: NavRegion,
        budget: &mut NavWorkBudget,
    ) -> Result<NavUpdateStats, NavError>;
    fn is_walkable(&self, point: [f32; 3], budget: &mut NavWorkBudget) -> Result<bool, NavError>;
}
impl LayeredNavMesh {
    pub fn settings(&self) -> &NavSettings {
        &self.data.settings
    }
    pub fn path_is_current(&self, path: &NavPath) -> bool {
        Arc::ptr_eq(&self.publication, &path.publication)
    }
    /// Region must cover every changed source shape's old/new bounds, including
    /// any part outside the bake bounds. Incomplete coverage, native failure or
    /// work/capacity exhaustion preserves the old graph and its valid paths.
    /// Cells outside the radius-padded region reuse their exact surface samples;
    /// directed connectivity is recomputed globally with real native walking.
    pub fn update_region(
        &mut self,
        source: NavGeometrySnapshot,
        region: NavRegion,
        budget: &mut NavWorkBudget,
    ) -> Result<NavUpdateStats, NavError> {
        region.validate()?;
        let changed = source.changed_bounds(&self.geometry_key(), budget)?;
        for bounds in &changed {
            budget.charge()?;
            if !region.covers(*bounds) {
                return Err(NavError::Invalid("region does not cover changed geometry"));
            }
        }
        let count = self.data.columns.len();
        if changed.is_empty() {
            return Ok(NavUpdateStats {
                sampled_columns: 0,
                reused_columns: count,
                changed_bounds: changed,
                build: self.stats(),
            });
        }
        let settings = self.data.settings.clone();
        let dimensions = self.data.dimensions;
        let padding =
            NavQueryWorld::clearance_radius(settings.character, settings.clearance_margin)? + 0.1;
        let mut dirty = Vec::with_capacity(count);
        let mut outside_nodes = 0;
        for (column, nodes) in self.data.columns.iter().enumerate() {
            budget.charge()?;
            let [x, z] = Self::column_center(&settings, dimensions, column);
            let affected = x >= region.bounds[0][0] - padding
                && x <= region.bounds[1][0] + padding
                && z >= region.bounds[0][2] - padding
                && z <= region.bounds[1][2] + padding;
            dirty.push(affected);
            if !affected {
                outside_nodes += nodes.len();
            }
        }
        let mut remaining = settings
            .max_nodes
            .checked_sub(outside_nodes)
            .ok_or(NavError::Limit("walkable nodes"))?;
        let world = source.prepare();
        let mut samples = Vec::with_capacity(count);
        let mut sampled_columns = 0;
        for (column, &affected) in dirty.iter().enumerate() {
            budget.charge()?;
            if affected {
                samples.push(Self::sample_column(
                    &world,
                    &settings,
                    dimensions,
                    column,
                    &mut remaining,
                    budget,
                )?);
                sampled_columns += 1;
            } else {
                samples.push(
                    self.data.columns[column]
                        .iter()
                        .map(|&id| self.data.nodes[id].surface.clone())
                        .collect(),
                );
            }
        }
        let candidate = Self::from_samples(
            world,
            settings,
            dimensions,
            samples,
            sampled_columns,
            budget,
        )?;
        let stats = NavUpdateStats {
            sampled_columns,
            reused_columns: count - sampled_columns,
            changed_bounds: changed,
            build: candidate.stats(),
        };
        *self = candidate;
        Ok(stats)
    }
}
impl NavProvider for LayeredNavMesh {
    fn build(
        source: NavGeometrySnapshot,
        settings: NavSettings,
        budget: &mut NavWorkBudget,
    ) -> Result<Self, NavError> {
        LayeredNavMesh::build(source, settings, budget)
    }
    fn find_path(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        budget: &mut NavSearchBudget,
        geometry: &mut NavWorkBudget,
    ) -> Result<NavPath, NavError> {
        LayeredNavMesh::find_path(self, start, goal, budget, geometry)
    }
    fn update_region(
        &mut self,
        source: NavGeometrySnapshot,
        region: NavRegion,
        budget: &mut NavWorkBudget,
    ) -> Result<NavUpdateStats, NavError> {
        LayeredNavMesh::update_region(self, source, region, budget)
    }
    fn is_walkable(&self, point: [f32; 3], budget: &mut NavWorkBudget) -> Result<bool, NavError> {
        LayeredNavMesh::is_walkable(self, point, budget)
    }
}
#[cfg(test)]
mod tests;
