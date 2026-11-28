//! Checked, serializable model-local pose intent. Contains no renderer or filesystem state.
use serde::{Deserialize, Deserializer, Serialize};
use std::{fmt, sync::Arc};
pub const MAX_MODEL_POSE_EDITS: usize = 1024;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPoseError(pub String);
impl fmt::Display for ModelPoseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid model pose: {}", self.0)
    }
}
impl std::error::Error for ModelPoseError {}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "[[f32;4];4]", into = "[[f32;4];4]")]
pub struct AffineTransform([[f32; 4]; 4]);
impl AffineTransform {
    pub fn new(columns: [[f32; 4]; 4]) -> Result<Self, ModelPoseError> {
        Self::try_from(columns)
    }
    pub fn columns(self) -> [[f32; 4]; 4] {
        self.0
    }
    /// Validate an affine transform and return the inverse and determinant used by normal transforms.
    pub fn checked_inverse_and_determinant(
        m: [[f32; 4]; 4],
    ) -> Result<(glam::Mat4, f32), ModelPoseError> {
        let matrix = glam::Mat4::from_cols_array_2d(&m);
        let determinant = matrix.determinant();
        let invalid = || ModelPoseError("expected a finite, invertible affine matrix".into());
        if !matrix.is_finite()
            || m[0][3] != 0.
            || m[1][3] != 0.
            || m[2][3] != 0.
            || m[3][3] != 1.
            || !determinant.is_finite()
            || determinant == 0.
        {
            return Err(invalid());
        }
        let inverse = matrix.inverse();
        if !inverse.is_finite() {
            return Err(invalid());
        }
        Ok((inverse, determinant))
    }
}
impl TryFrom<[[f32; 4]; 4]> for AffineTransform {
    type Error = ModelPoseError;
    fn try_from(m: [[f32; 4]; 4]) -> Result<Self, Self::Error> {
        Self::checked_inverse_and_determinant(m)?;
        Ok(Self(m))
    }
}
impl From<AffineTransform> for [[f32; 4]; 4] {
    fn from(m: AffineTransform) -> Self {
        m.0
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "by", content = "value", rename_all = "snake_case")]
pub enum ModelNodeSelector {
    Name(String),
    SourceIndex(u32),
}
impl From<&str> for ModelNodeSelector {
    fn from(name: &str) -> Self {
        Self::Name(name.into())
    }
}
impl ModelNodeSelector {
    pub fn validate(&self) -> Result<(), ModelPoseError> {
        if let Self::Name(name) = self
            && (name.trim().is_empty() || name.len() > 1024)
        {
            return Err(ModelPoseError(
                "node name must contain 1..=1024 UTF-8 bytes".into(),
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelNodeTransform {
    pub node: ModelNodeSelector,
    pub local: AffineTransform,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ModelPose {
    edits: Vec<ModelNodeTransform>,
}
impl ModelPose {
    pub const fn new() -> Self {
        Self { edits: Vec::new() }
    }
    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }
    pub fn edits(&self) -> &[ModelNodeTransform] {
        &self.edits
    }
    pub fn set_local(
        &mut self,
        node: impl Into<ModelNodeSelector>,
        local: [[f32; 4]; 4],
    ) -> Result<(), ModelPoseError> {
        let node = node.into();
        node.validate()?;
        let local = AffineTransform::new(local)?;
        if let Some(edit) = self.edits.iter_mut().find(|e| e.node == node) {
            edit.local = local;
            return Ok(());
        }
        if self.edits.len() == MAX_MODEL_POSE_EDITS {
            return Err(ModelPoseError("pose edit count exceeds 1024".into()));
        }
        self.edits.push(ModelNodeTransform { node, local });
        Ok(())
    }
    pub fn remove(&mut self, node: &ModelNodeSelector) -> bool {
        let n = self.edits.len();
        self.edits.retain(|e| &e.node != node);
        n != self.edits.len()
    }
    pub fn shared(self) -> Arc<Self> {
        Arc::new(self)
    }
}
impl<'de> Deserialize<'de> for ModelPose {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = ModelPose;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("at most 1024 distinct checked node transforms")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<ModelPose, A::Error> {
                use serde::de::Error;
                let mut pose = ModelPose::new();
                while let Some(edit) = seq.next_element::<ModelNodeTransform>()? {
                    if pose.edits.len() == MAX_MODEL_POSE_EDITS {
                        return Err(A::Error::custom("pose edit count exceeds 1024"));
                    }
                    edit.node.validate().map_err(A::Error::custom)?;
                    if pose.edits.iter().any(|e| e.node == edit.node) {
                        return Err(A::Error::custom("duplicate pose node selector"));
                    }
                    pose.edits.push(edit);
                }
                Ok(pose)
            }
        }
        d.deserialize_seq(Visitor)
    }
}
