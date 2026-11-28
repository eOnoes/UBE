//! Bounded, owned settings.toml records using the shared atomic-store protocol.
use crate::{
    input::preferences::InputPreferences,
    save_format::GameIdentity,
    save_store::{RecordCodec, RecordFault, RecordInfo, RecoveryIssue, RecoverySource},
};
use engine_core::{CameraConfig, RenderSettings, WindowSettings};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
pub const SETTINGS_FORMAT_VERSION: u32 = 1;
pub const MAX_SETTINGS_BYTES: usize = 512 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioVolumes {
    pub master: f32,
    pub music: f32,
    pub sfx: f32,
    pub ambient: f32,
    pub ui: f32,
    pub voice: f32,
}
impl AudioVolumes {
    pub fn capture(mix: engine_audio::AudioMixSettings) -> Self {
        Self {
            master: mix.master,
            music: mix.music,
            sfx: mix.sfx,
            ambient: mix.ambient,
            ui: mix.ui,
            voice: mix.voice,
        }
    }
    /// Retains the game's ducking and device/output policy.
    pub fn apply(
        self,
        mut mix: engine_audio::AudioMixSettings,
    ) -> Result<engine_audio::AudioMixSettings, String> {
        mix.master = self.master;
        mix.music = self.music;
        mix.sfx = self.sfx;
        mix.ambient = self.ambient;
        mix.ui = self.ui;
        mix.voice = self.voice;
        mix.validate().map_err(|e| e.to_string())?;
        Ok(mix)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsPreferences {
    pub window: WindowSettings,
    pub render: RenderSettings,
    pub camera: CameraConfig,
    pub camera_mode: crate::CameraMode,
    pub ui_scale: f32,
    pub audio: AudioVolumes,
    pub input: InputPreferences,
}
impl SettingsPreferences {
    pub fn validate(&self) -> Result<(), String> {
        self.window
            .validate()
            .and_then(|_| self.render.validate())
            .and_then(|_| self.camera.validate())
            .map_err(|e| e.to_string())?;
        if !self.ui_scale.is_finite() || !(0.5..=3.).contains(&self.ui_scale) {
            return Err("UI scale must be finite in0.5..=3".into());
        }
        self.audio.apply(Default::default())?;
        self.input.validate()
    }
    /// Validated unframed import/export for a settings editor. Managed records
    /// carry ownership/generation/checksum comments and must be committed by the store.
    pub fn from_toml(text: &str) -> Result<Self, String> {
        if text.len() > MAX_SETTINGS_BYTES {
            return Err("settings exceed byte limit".into());
        }
        let value: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        value.validate()?;
        Ok(value)
    }
    pub fn to_toml(&self) -> Result<String, String> {
        self.validate()?;
        let value = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let mut out = String::new();
        table(&value, "", &mut out)?;
        if out.len() > MAX_SETTINGS_BYTES {
            return Err("settings exceed byte limit".into());
        }
        Ok(out)
    }
}
// Fixed-schema emitter only; parsing uses the pinned TOML parser. JSON string
// escapes are a subset of TOML basic-string escapes. No null/datetime/nonfinite
// values or arbitrary keys are accepted. Arrays contain bounded inline tables.
fn inline(value: &serde_json::Value) -> Result<String, String> {
    use serde_json::Value::*;
    Ok(match value {
        Null => return Err("null is not a settings value".into()),
        Bool(v) => v.to_string(),
        Number(v) => v.to_string(),
        String(v) => serde_json::to_string(v).map_err(|e| e.to_string())?,
        Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(inline)
                .collect::<Result<Vec<_>, _>>()?
                .join(", ")
        ),
        Object(items) => format!(
            "{{ {} }}",
            items
                .iter()
                .map(|(k, v)| Ok(format!(
                    "{} = {}",
                    serde_json::to_string(k).map_err(|e| e.to_string())?,
                    inline(v)?
                )))
                .collect::<Result<Vec<_>, std::string::String>>()?
                .join(", ")
        ),
    })
}
fn table(value: &serde_json::Value, path: &str, out: &mut String) -> Result<(), String> {
    let fields = value
        .as_object()
        .ok_or("settings table must be an object")?;
    if !path.is_empty() {
        out.push_str(&format!("\n[{path}]\n"));
    }
    for (key, value) in fields.iter().filter(|(_, v)| !v.is_object()) {
        out.push_str(&format!("{key} = {}\n", inline(value)?));
    }
    for (key, value) in fields.iter().filter(|(_, v)| v.is_object()) {
        let next = if path.is_empty() {
            key.clone()
        } else {
            format!("{path}.{key}")
        };
        table(value, &next, out)?;
    }
    Ok(())
}
#[derive(Clone, Debug)]
pub struct SettingsCodec {
    identity: GameIdentity,
}
impl SettingsCodec {
    pub fn new(identity: GameIdentity) -> Self {
        Self { identity }
    }
    pub fn encode(
        &self,
        generation: u64,
        preferences: &SettingsPreferences,
    ) -> Result<Vec<u8>, String> {
        if generation == 0
            || GameIdentity::new(self.identity.studio(), self.identity.game())? != self.identity
        {
            return Err("invalid settings generation or identity".into());
        }
        let body = preferences.to_toml()?;
        let checksum = self.fingerprint(generation, preferences)?;
        let text = format!(
            "# UBE settings {SETTINGS_FORMAT_VERSION}\n# studio {}\n# game {}\n# generation {generation}\n# checksum {}\n\n{body}",
            self.identity.studio(),
            self.identity.game(),
            hex(checksum)
        );
        if text.len() > MAX_SETTINGS_BYTES {
            return Err("settings record exceeds byte limit".into());
        }
        Ok(text.into_bytes())
    }
    fn fingerprint(
        &self,
        generation: u64,
        prefs: &SettingsPreferences,
    ) -> Result<[u8; 32], String> {
        let bytes =
            serde_json::to_vec(&(SETTINGS_FORMAT_VERSION, &self.identity, generation, prefs))
                .map_err(|e| e.to_string())?;
        Ok(Sha256::digest(bytes).into())
    }
    pub fn decode(&self, bytes: &[u8]) -> Result<(RecordInfo, SettingsPreferences), RecordFault> {
        // Establish ownership before classifying damaged body bytes. Never repair
        // unknown/truncated ownership or a different game's file automatically.
        let mut lines = bytes.splitn(7, |b| *b == b'\n');
        let mut header = Vec::new();
        for _ in 0..6 {
            let line = lines
                .next()
                .ok_or_else(|| RecordFault::Foreign("truncated settings header".into()))?;
            if line.len() > 256 {
                return Err(RecordFault::Foreign("oversized settings header".into()));
            }
            header.push(
                std::str::from_utf8(line)
                    .map_err(|_| RecordFault::Foreign("settings header encoding".into()))?
                    .trim_end_matches('\r'),
            );
        }
        let foreign = || RecordFault::Foreign("unrecognized settings ownership".into());
        let version = header[0]
            .strip_prefix("# UBE settings ")
            .and_then(|v| v.parse::<u32>().ok())
            .ok_or_else(foreign)?;
        if header[1] != format!("# studio {}", self.identity.studio())
            || header[2] != format!("# game {}", self.identity.game())
        {
            return Err(foreign());
        }
        if version != SETTINGS_FORMAT_VERSION {
            return Err(RecordFault::Unsupported(version));
        }
        let generation = header[3].strip_prefix("# generation ").and_then(|s| {
            s.parse::<u64>()
                .ok()
                .filter(|g| *g > 0 && g.to_string() == s)
        });
        let damaged = |reason: String| RecordFault::Damaged { reason, generation };
        let generation = generation.ok_or_else(|| damaged("invalid settings generation".into()))?;
        if bytes.len() > MAX_SETTINGS_BYTES || !header[5].is_empty() {
            return Err(damaged("invalid settings record size/separator".into()));
        }
        let body = lines
            .next()
            .ok_or_else(|| damaged("missing settings body".into()))?;
        let body = std::str::from_utf8(body).map_err(|e| damaged(e.to_string()))?;
        let prefs = SettingsPreferences::from_toml(body).map_err(damaged)?;
        let fingerprint = self.fingerprint(generation, &prefs).map_err(damaged)?;
        if header[4] != format!("# checksum {}", hex(fingerprint)) {
            return Err(damaged("settings checksum mismatch".into()));
        }
        Ok((
            RecordInfo {
                generation,
                fingerprint,
            },
            prefs,
        ))
    }
}
fn hex(bytes: [u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
impl RecordCodec for SettingsCodec {
    fn max_record_bytes(&self) -> usize {
        MAX_SETTINGS_BYTES
    }
    fn inspect(&self, bytes: &[u8]) -> Result<RecordInfo, RecordFault> {
        self.decode(bytes).map(|(i, _)| i)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsLoadStatus {
    Disabled,
    Missing,
    Retained,
    Loaded,
}
#[derive(Clone, Debug)]
pub struct SettingsLoadReport {
    pub status: SettingsLoadStatus,
    pub source: Option<RecoverySource>,
    pub generation: Option<u64>,
    pub issues: Vec<RecoveryIssue>,
}
impl SettingsLoadReport {
    pub(crate) fn new(status: SettingsLoadStatus) -> Self {
        Self {
            status,
            source: None,
            generation: None,
            issues: Vec::new(),
        }
    }
}
#[cfg(test)]
mod tests;
