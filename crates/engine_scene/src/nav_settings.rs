//! Shared validated persistent navigation settings; no physics/runtime dependency.
use crate::CharacterConfig;
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NavSettingsError {
    #[error("invalid navigation settings: {0}")]
    Invalid(&'static str),
    #[error("navigation capacity: {0}")]
    Limit(&'static str),
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavSettings {
    pub bounds: [[f32; 3]; 2],
    pub cell_size: f32,
    pub character: CharacterConfig,
    pub clearance_margin: f32,
    /// Vertical endpoint tolerance. If the current column cannot attach, a real
    /// directional walk may attach within max(endpoint_snap,cell_size) horizontally.
    pub endpoint_snap: f32,
    pub max_columns: usize,
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_surfaces_per_column: usize,
    /// Upper bound; the native build also checks its full contact-skin envelope.
    pub max_connection_cells: usize,
}
impl Default for NavSettings {
    fn default() -> Self {
        Self {
            bounds: [[-8., -2., -8.], [8., 8., 8.]],
            cell_size: 0.5,
            character: CharacterConfig::default(),
            clearance_margin: 0.02,
            endpoint_snap: 0.5,
            max_columns: 65536,
            max_nodes: 65536,
            max_edges: 524288,
            max_surfaces_per_column: 8,
            max_connection_cells: 8,
        }
    }
}
impl NavSettings {
    pub fn validate(&self) -> Result<(), NavSettingsError> {
        self.dimensions().map(|_| ())
    }
    pub fn dimensions(&self) -> Result<[usize; 2], NavSettingsError> {
        self.character
            .validate()
            .map_err(|_| NavSettingsError::Invalid("character configuration"))?;
        if !self
            .bounds
            .iter()
            .flatten()
            .all(|v| v.is_finite() && v.abs() <= crate::MAX_COORDINATE)
            || (0..3).any(|i| self.bounds[0][i] >= self.bounds[1][i])
            || !self.cell_size.is_finite()
            || !(0.25..=0.5).contains(&self.cell_size)
            || !self.clearance_margin.is_finite()
            || !(0.0..=0.25).contains(&self.clearance_margin)
            || !self.endpoint_snap.is_finite()
            || !(0.01..=1.0).contains(&self.endpoint_snap)
            || !(1..=65536).contains(&self.max_columns)
            || !(1..=262144).contains(&self.max_nodes)
            || !(1..=2097152).contains(&self.max_edges)
            || !(1..=16).contains(&self.max_surfaces_per_column)
            || !(1..=64).contains(&self.max_connection_cells)
        {
            return Err(NavSettingsError::Invalid(
                "settings/bounds/limits outside finite ranges",
            ));
        }
        let dimensions = [
            ((self.bounds[1][0] - self.bounds[0][0]) / self.cell_size).ceil() as usize,
            ((self.bounds[1][2] - self.bounds[0][2]) / self.cell_size).ceil() as usize,
        ];
        if dimensions[0]
            .checked_mul(dimensions[1])
            .is_none_or(|n| n > self.max_columns)
        {
            return Err(NavSettingsError::Limit("grid columns"));
        }
        if self.character.walk_speed <= 0. {
            return Err(NavSettingsError::Invalid(
                "navigation requires positive walk speed",
            ));
        }
        let reach = ((2. * self.character.capsule_radius + 2. * self.clearance_margin)
            / self.cell_size)
            .ceil()
            + 1.;
        if reach > self.max_connection_cells as f32 {
            return Err(NavSettingsError::Invalid(
                "profile requires a larger walking-connection cell limit",
            ));
        }
        Ok(dimensions)
    }
}
