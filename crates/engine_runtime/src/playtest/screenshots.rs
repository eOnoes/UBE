//! Protected exact-tick scene PNGs and bounded reference-image assertions.
use super::*;
use image::ImageEncoder;
use std::{fs::File, io::Cursor, path::PathBuf};
const MAX_SHOTS: usize = 32;
const MAX_DIMENSION: u32 = 2048;
const MAX_PNG_BYTES: usize = 32 * 1024 * 1024;
const MAX_REFERENCE_RGBA: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageTolerance {
    pub max_channel_error: u8,
    pub max_differing_pixels: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageReference {
    pub path: PathBuf,
    #[serde(default)]
    pub tolerance: ImageTolerance,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenshotRequest {
    pub tick: u64,
    pub width: u32,
    pub height: u32,
    pub output: PathBuf,
    #[serde(default)]
    pub reference: Option<ImageReference>,
}
impl ScreenshotRequest {
    pub fn new(tick: u64, output: impl Into<PathBuf>, width: u32, height: u32) -> Self {
        Self {
            tick,
            width,
            height,
            output: output.into(),
            reference: None,
        }
    }
    pub fn compare_to(mut self, path: impl Into<PathBuf>, tolerance: ImageTolerance) -> Self {
        self.reference = Some(ImageReference {
            path: path.into(),
            tolerance,
        });
        self
    }
}
pub fn load_screenshot_plan(
    path: impl AsRef<Path>,
) -> Result<Vec<ScreenshotRequest>, PlaytestError> {
    let mut bytes = Vec::new();
    File::open(path)?.take(65537).read_to_end(&mut bytes)?;
    if bytes.len() > 65536 {
        return Err(invalid("screenshot plan exceeds64KiB"));
    }
    let requests: Vec<ScreenshotRequest> = serde_json::from_slice(&bytes)?;
    if requests.len() > MAX_SHOTS {
        return Err(invalid("at most32screenshots per session"));
    }
    Ok(requests)
}
#[derive(Clone, Debug, Serialize)]
pub struct ImageComparison {
    pub passed: bool,
    pub differing_pixels: u32,
    pub max_channel_error: u8,
    pub mean_absolute_channel_error: f64,
    pub tolerance: ImageTolerance,
}
#[derive(Clone, Debug, Serialize)]
pub struct ScreenshotResult {
    pub tick: u64,
    pub width: u32,
    pub height: u32,
    pub output: PathBuf,
    pub passed: bool,
    pub status: String,
    pub png_sha256: Option<String>,
    pub rgba_sha256: Option<String>,
    pub reference_sha256: Option<String>,
    pub comparison: Option<ImageComparison>,
    pub camera_position: Option<[f32; 3]>,
    pub camera_target: Option<[f32; 3]>,
    pub srgb: Option<bool>,
    pub draw_calls: Option<usize>,
    pub triangles: Option<u64>,
    pub error: Option<String>,
}
struct Reference {
    rgba: Vec<u8>,
    sha: String,
}
struct Entry {
    request: ScreenshotRequest,
    file: File,
    reference: Option<Reference>,
    result: ScreenshotResult,
}
pub(crate) struct Manager {
    entries: Vec<Entry>,
    next: usize,
    pending: bool,
    failed: bool,
    camera: Option<engine_render::Camera>,
}
pub(crate) struct CaptureView {
    pub width: u32,
    pub height: u32,
    pub camera: engine_render::Camera,
}
fn validate(request: &ScreenshotRequest, ticks: usize) -> Result<(), PlaytestError> {
    if request.tick == 0
        || request.tick > ticks as u64
        || request.width == 0
        || request.height == 0
        || request.width > MAX_DIMENSION
        || request.height > MAX_DIMENSION
    {
        return Err(invalid(
            "screenshot tick/dimensions outside session/1..2048",
        ));
    }
    if request
        .output
        .to_str()
        .is_none_or(|p| p.is_empty() || p.len() > 4096)
    {
        return Err(invalid("screenshot output requires bounded UTF8 path"));
    }
    if request
        .reference
        .as_ref()
        .is_some_and(|r| r.tolerance.max_differing_pixels > request.width * request.height)
    {
        return Err(invalid("image tolerance exceeds pixel count"));
    }
    Ok(())
}
fn reference(
    request: &ScreenshotRequest,
    remaining: usize,
) -> Result<Option<Reference>, PlaytestError> {
    let Some(reference) = &request.reference else {
        return Ok(None);
    };
    let file = File::open(&reference.path)?;
    if file.metadata()?.len() > MAX_PNG_BYTES as u64 {
        return Err(invalid("reference PNG exceeds32MiB"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_PNG_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PNG_BYTES
        || bytes.len() < 24
        || bytes[..8] != *b"\x89PNG\r\n\x1a\n"
        || bytes[8..16] != *b"\0\0\0\rIHDR"
    {
        return Err(invalid("reference must be a bounded PNG with IHDR"));
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width != request.width
        || height != request.height
        || width as usize * height as usize * 4 > remaining
    {
        return Err(invalid(
            "reference dimensions or aggregate64MiB RGBA budget exceeded",
        ));
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader
        .decode()
        .map_err(|e| invalid(e.to_string()))?
        .to_rgba8();
    if rgba.dimensions() != (width, height) {
        return Err(invalid("decoded reference dimensions changed"));
    }
    Ok(Some(Reference {
        rgba: rgba.into_raw(),
        sha: digest(&bytes),
    }))
}
fn compare(
    actual: &[u8],
    expected: &[u8],
    tolerance: ImageTolerance,
) -> Result<ImageComparison, PlaytestError> {
    if actual.len() != expected.len() || actual.is_empty() || !actual.len().is_multiple_of(4) {
        return Err(invalid("RGBA comparison sizes differ"));
    }
    let mut pixels = 0u32;
    let mut maximum = 0;
    let mut total = 0u64;
    for (a, b) in actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
    {
        let mut different = false;
        for (&a, &b) in a.iter().zip(b) {
            let error = a.abs_diff(b);
            maximum = maximum.max(error);
            total += u64::from(error);
            different |= error > tolerance.max_channel_error;
        }
        pixels += u32::from(different);
    }
    Ok(ImageComparison {
        passed: pixels <= tolerance.max_differing_pixels,
        differing_pixels: pixels,
        max_channel_error: maximum,
        mean_absolute_channel_error: total as f64 / actual.len() as f64,
        tolerance,
    })
}
struct PngWriter<'a> {
    file: &'a mut File,
    hash: Sha256,
    bytes: usize,
}
impl Write for PngWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_PNG_BYTES.saturating_sub(self.bytes) {
            return Err(std::io::Error::other("PNG output exceeds32MiB"));
        }
        let n = self.file.write(bytes)?;
        self.hash.update(&bytes[..n]);
        self.bytes += n;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}
impl Manager {
    pub(crate) fn new(
        mut requests: Vec<ScreenshotRequest>,
        ticks: usize,
    ) -> Result<Self, PlaytestError> {
        if requests.len() > MAX_SHOTS {
            return Err(invalid("at most32screenshots per session"));
        }
        requests.sort_by_key(|r| r.tick);
        let mut prepared = Vec::new();
        let mut previous = 0;
        let mut remaining = MAX_REFERENCE_RGBA;
        for request in requests {
            validate(&request, ticks)?;
            if request.tick == previous {
                return Err(invalid("duplicate screenshot tick"));
            }
            previous = request.tick;
            let reference = reference(&request, remaining)
                .map_err(|e| invalid(format!("screenshot tick{} reference: {e}", request.tick)))?;
            remaining -= reference.as_ref().map_or(0, |r| r.rgba.len());
            prepared.push((request, reference));
        }
        let mut entries = Vec::new();
        for (request, reference) in prepared {
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&request.output)
                .map_err(|e| {
                    invalid(format!(
                        "screenshot tick{} output {}: {e}",
                        request.tick,
                        request.output.display()
                    ))
                })?;
            let result = ScreenshotResult {
                tick: request.tick,
                width: request.width,
                height: request.height,
                output: request.output.clone(),
                passed: false,
                status: "not_reached".into(),
                png_sha256: None,
                rgba_sha256: None,
                reference_sha256: reference.as_ref().map(|r| r.sha.clone()),
                comparison: None,
                camera_position: None,
                camera_target: None,
                srgb: None,
                draw_calls: None,
                triangles: None,
                error: None,
            };
            entries.push(Entry {
                request,
                file,
                reference,
                result,
            });
        }
        Ok(Self {
            entries,
            next: 0,
            pending: false,
            failed: false,
            camera: None,
        })
    }
    pub(crate) fn reached(&mut self, tick: u64) {
        if self
            .entries
            .get(self.next)
            .is_some_and(|e| e.request.tick == tick)
        {
            self.pending = true;
            self.entries[self.next].result.status = "pending".into();
        }
    }
    pub(crate) fn pending(&self) -> bool {
        self.pending
    }
    pub(crate) fn pending_aspect(&self) -> Option<f32> {
        self.pending
            .then(|| self.entries.get(self.next))
            .flatten()
            .map(|entry| entry.request.width as f32 / entry.request.height as f32)
    }
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }
    pub(crate) fn freeze(&mut self, camera: engine_render::Camera) {
        if self.pending && self.camera.is_none() {
            self.camera = Some(camera);
        }
    }
    pub(crate) fn view(&self) -> Result<Option<CaptureView>, PlaytestError> {
        if !self.pending {
            return Ok(None);
        }
        let entry = self
            .entries
            .get(self.next)
            .ok_or_else(|| invalid("capture entry missing"))?;
        Ok(Some(CaptureView {
            width: entry.request.width,
            height: entry.request.height,
            camera: self
                .camera
                .ok_or_else(|| invalid("capture camera not frozen"))?,
        }))
    }
    pub(crate) fn fail(&mut self, error: &str) {
        if let Some(entry) = self.entries.get_mut(self.next) {
            if entry.result.status != "mismatch" {
                entry.result.status = "failed".into();
            }
            entry.result.error = Some(error.chars().take(4096).collect());
        }
        self.pending = false;
        self.failed = true;
        self.camera = None;
    }
    pub(crate) fn accept(
        &mut self,
        frame: engine_render::CapturedFrame,
    ) -> Result<(), PlaytestError> {
        let result = self.accept_inner(frame);
        if let Err(error) = &result {
            self.fail(&error.to_string());
        }
        result
    }
    fn accept_inner(&mut self, frame: engine_render::CapturedFrame) -> Result<(), PlaytestError> {
        let view = self
            .view()?
            .ok_or_else(|| invalid("no screenshot is pending"))?;
        if frame.width != view.width
            || frame.height != view.height
            || frame.rgba8.len() != view.width as usize * view.height as usize * 4
        {
            return Err(invalid("captured RGBA dimensions mismatch"));
        }
        let entry = self
            .entries
            .get_mut(self.next)
            .ok_or_else(|| invalid("capture entry missing"))?;
        let result = &mut entry.result;
        result.camera_position = Some(view.camera.position());
        result.camera_target = Some(view.camera.target());
        result.srgb = Some(frame.srgb);
        result.draw_calls = Some(frame.draw_calls);
        result.triangles = Some(frame.triangles);
        result.rgba_sha256 = Some(digest(&frame.rgba8));
        if let Some(reference) = &entry.reference {
            result.comparison = Some(compare(
                &frame.rgba8,
                &reference.rgba,
                entry
                    .request
                    .reference
                    .as_ref()
                    .ok_or_else(|| invalid("reference settings absent"))?
                    .tolerance,
            )?);
        }
        let mut writer = PngWriter {
            file: &mut entry.file,
            hash: Sha256::new(),
            bytes: 0,
        };
        image::codecs::png::PngEncoder::new(&mut writer)
            .write_image(
                &frame.rgba8,
                view.width,
                view.height,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|e| invalid(e.to_string()))?;
        writer.flush()?;
        result.png_sha256 = Some(format!("{:x}", writer.hash.finalize()));
        entry.file.sync_all()?;
        result.passed = result.comparison.as_ref().is_none_or(|c| c.passed);
        result.status = if entry.reference.is_none() {
            "captured"
        } else if result.passed {
            "matched"
        } else {
            "mismatch"
        }
        .into();
        if !result.passed {
            return Err(invalid(format!(
                "screenshot assertion failed at tick{}",
                result.tick
            )));
        }
        self.pending = false;
        self.camera = None;
        self.next += 1;
        Ok(())
    }
    pub(crate) fn all_passed(&self) -> bool {
        self.entries.iter().all(|e| e.result.passed)
    }
    pub(crate) fn results(&self) -> Vec<ScreenshotResult> {
        self.entries.iter().map(|e| e.result.clone()).collect()
    }
}

#[cfg(test)]
mod tests;
