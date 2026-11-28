use super::AppConfig;
use crate::{
    input::preferences::InputPreferences,
    save_fs::NativeSaveFs,
    save_store::{AtomicStore, RecoveryIssue, RecoverySource, SaveReceipt, SlotName, StoreError},
    settings::{
        AudioVolumes, SettingsCodec, SettingsLoadReport, SettingsLoadStatus, SettingsPreferences,
    },
};
impl AppConfig {
    /// Opt in to restoring validated settings before native/headless startup.
    /// Missing/damaged files retain the supplied configuration and emit diagnostics.
    /// Writes remain explicit; this does not touch a profile without an identity.
    pub fn with_persistent_settings(mut self, enabled: bool) -> Self {
        self.persistent_settings = enabled;
        self
    }
    /// Offer the native pause menu and restore its preferences for this game identity.
    pub fn with_game_settings_menu(mut self, key: crate::input::InputKey) -> Self {
        self.settings_menu_key = Some(key);
        self.with_persistent_settings(true)
    }
    pub fn settings_preferences(&self) -> Result<SettingsPreferences, String> {
        let preferences = SettingsPreferences {
            window: self.window,
            render: self.render,
            camera: self.camera,
            camera_mode: self.camera_mode,
            ui_scale: self.ui_scale,
            audio: AudioVolumes::capture(self.audio_output.mix),
            input: InputPreferences::capture(&self.input_map)?,
        };
        preferences.validate()?;
        Ok(preferences)
    }
    /// Prepare all fields and bindings before changing any current setting.
    /// Intended for startup/configuration; native runtime handles are not modified.
    pub fn apply_settings_preferences(
        &mut self,
        preferences: &SettingsPreferences,
    ) -> Result<(), String> {
        preferences.validate()?;
        let input = preferences.input.prepare(&self.input_map)?;
        let mix = preferences.audio.apply(self.audio_output.mix)?;
        self.window = preferences.window;
        self.render = preferences.render;
        self.camera = preferences.camera;
        self.camera_mode = preferences.camera_mode;
        self.ui_scale = preferences.ui_scale;
        self.audio_output.mix = mix;
        self.input_map = input;
        Ok(())
    }
    /// Validate, write through the shared atomic store, then adopt the settings.
    /// On a write failure this AppConfig is unchanged. Use outside the frame loop.
    pub fn save_settings_preferences(
        &mut self,
        preferences: &SettingsPreferences,
    ) -> Result<SaveReceipt, String> {
        self.validate_ui_scale()
            .and_then(|_| self.validate_settings())
            .map_err(|e| e.to_string())?;
        preferences.validate()?;
        let input = preferences.input.prepare(&self.input_map)?;
        let mix = preferences.audio.apply(self.audio_output.mix)?;
        let identity = self
            .identity
            .clone()
            .ok_or("settings require a game identity")?;
        let paths = self
            .initialize_user_data()
            .map_err(|e| e.to_string())?
            .ok_or("settings require user-data paths")?;
        let codec = SettingsCodec::new(identity);
        let store = AtomicStore::new(
            NativeSaveFs::new(paths.root()).map_err(|e| e.to_string())?,
            codec.clone(),
        );
        let receipt = store
            .commit(&SlotName::settings_document(), |generation| {
                codec.encode(generation, preferences)
            })
            .map_err(|e| e.to_string())?;
        // All fallible preparation and publication completed; adoption is infallible.
        self.window = preferences.window;
        self.render = preferences.render;
        self.camera = preferences.camera;
        self.camera_mode = preferences.camera_mode;
        self.ui_scale = preferences.ui_scale;
        self.audio_output.mix = mix;
        self.input_map = input;
        Ok(receipt)
    }
    /// Semantic fallback may reject a valid record containing removed game actions.
    /// All candidates are copied under the same reader lock before preparation.
    pub fn restore_settings_preferences(&mut self) -> Result<SettingsLoadReport, String> {
        let identity = self
            .identity
            .clone()
            .ok_or("settings require a game identity")?;
        let paths = self
            .initialize_user_data()
            .map_err(|e| e.to_string())?
            .ok_or("settings require user-data paths")?;
        let codec = SettingsCodec::new(identity);
        let store = AtomicStore::new(
            NativeSaveFs::new(paths.root()).map_err(|e| e.to_string())?,
            codec.clone(),
        );
        let mut report = SettingsLoadReport::new(SettingsLoadStatus::Retained);
        let recovered = match store.recover(&SlotName::settings_document()) {
            Ok(value) => value,
            Err(StoreError::NoValidSave { issues }) => {
                if issues.is_empty() {
                    report.status = SettingsLoadStatus::Missing;
                }
                report.issues = issues;
                return Ok(report);
            }
            Err(error) => {
                report.issues.push(RecoveryIssue {
                    source: RecoverySource::Primary,
                    reason: error.to_string(),
                });
                return Ok(report);
            }
        };
        report.issues = recovered.issues;
        for record in recovered.candidates {
            let result = codec
                .decode(&record.bytes)
                .map_err(|e| e.to_string())
                .and_then(|(_, preferences)| self.apply_settings_preferences(&preferences));
            match result {
                Ok(()) => {
                    report.status = SettingsLoadStatus::Loaded;
                    report.source = Some(record.source);
                    report.generation = Some(record.info.generation);
                    return Ok(report);
                }
                Err(reason) => report.issues.push(RecoveryIssue {
                    source: record.source,
                    reason,
                }),
            }
        }
        Ok(report)
    }
    pub(crate) fn restore_startup_settings(
        &mut self,
    ) -> Result<SettingsLoadReport, crate::RuntimeError> {
        if !self.persistent_settings {
            return Ok(SettingsLoadReport::new(SettingsLoadStatus::Disabled));
        }
        let report = self
            .restore_settings_preferences()
            .map_err(|e| crate::RuntimeError::asset_settings(&e))?;
        for issue in &report.issues {
            tracing::warn!(source=?issue.source,reason=%issue.reason,"settings candidate rejected; retaining usable configuration or trying backup");
        }
        tracing::info!(status=?report.status,generation=?report.generation,source=?report.source,"startup settings recovery");
        Ok(report)
    }
}
