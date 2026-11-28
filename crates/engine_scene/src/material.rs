use crate::{ModelReference, SceneDataError};
use engine_core::AssetId;
use thiserror::Error;

/// A material asset path/identity, separate from a model reference.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct MaterialReference(ModelReference);
impl MaterialReference {
    pub fn new(path: impl Into<String>) -> Result<Self, SceneDataError> {
        ModelReference::new(path)
            .map(Self)
            .map_err(|error| match error {
                SceneDataError::Invalid(message) => SceneDataError::Invalid(message.replacen(
                    "model reference",
                    "material reference",
                    1,
                )),
                error => error,
            })
    }
    pub fn with_id(mut self, id: AssetId) -> Self {
        self.0 = self.0.with_id(id);
        self
    }
    pub fn id(&self) -> Option<AssetId> {
        self.0.id()
    }
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
#[error("invalid scene material: {0}")]
pub struct MaterialOverrideError(pub String);
