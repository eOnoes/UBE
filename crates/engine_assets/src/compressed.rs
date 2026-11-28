//! Validated worker-retained DDS blocks. Fallback pixels remain available to every backend.
use crate::{DdsFormat, TextureColorSpace};
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CompressedTexture {
    pub(crate) format: DdsFormat,
    pub(crate) color_space: TextureColorSpace,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) levels: Vec<Vec<u8>>,
}
impl CompressedTexture {
    pub fn format(&self) -> DdsFormat {
        self.format
    }
    pub fn color_space(&self) -> TextureColorSpace {
        self.color_space
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn level_count(&self) -> usize {
        self.levels.len()
    }
    pub fn level(&self, index: usize) -> Option<&[u8]> {
        self.levels.get(index).map(Vec::as_slice)
    }
    pub fn bytes(&self) -> usize {
        self.levels.iter().map(Vec::len).sum()
    }
    pub(crate) fn heap_bytes(&self) -> usize {
        self.levels.capacity() * size_of::<Vec<u8>>()
            + self.levels.iter().map(Vec::capacity).sum::<usize>()
    }
}
