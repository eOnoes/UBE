use super::*;
use engine_audio::streaming::AudioStreamSource;

/// Registers prepared, scoped streaming resources. Installed by register_sound_loader.
pub fn register_stream_loader(server: &mut AssetServer) {
    let limit = server.decoded_byte_limit();
    server.register_loader::<StreamAsset>(move |context| {
        let config = AudioStreamSettings::default();
        let source = if context.root.is_packed() {
            if context
                .root
                .resource_kind(context.path.as_str())
                .map_err(|e| e.to_string())?
                != Some(engine_assets::pack::PackKind::Audio)
            {
                return Err("packed resource is not audio".into());
            }
            let bytes = context
                .root
                .read_view(context.path.as_str(), config.max_input_bytes)
                .map_err(|e| crate::asset_runtime::describe_error(&e))?;
            let retained = bytes.retained_bytes();
            if retained > limit {
                return Err("stream backing exceeds asset retention budget".into());
            }
            AudioStreamSource::shared_accounted(bytes, retained).map_err(|e| e.to_string())?
        } else {
            let path = context
                .root
                .resolve(context.path.as_str())
                .map_err(|e| crate::asset_runtime::describe_error(&e))?;
            AudioStreamSource::file(path)
        };
        let asset = StreamAsset::prepare(source, config)
            .map_err(|e| crate::asset_runtime::describe_error(&e))?;
        let bytes = asset.retained_bytes();
        if bytes > limit {
            return Err("stream backing exceeds asset retention budget".into());
        }
        Ok(Decoded::new(asset, bytes, 0))
    });
}
impl RuntimeAudio {
    pub(super) fn play_stream_on(
        &mut self,
        handle: &Handle<StreamAsset>,
        config: AudioStreamSettings,
        settings: VoiceSettings,
        server: &AssetServer,
        output: Option<&dyn VoiceOutput>,
    ) -> Result<VoiceHandle, VoiceError> {
        settings.validate()?;
        self.reap();
        if server.state(handle) != Some(AssetState::Ready) {
            self.skipped = self.skipped.saturating_add(1);
            return Err(VoiceError::NotReady);
        }
        let Some(output) = output else {
            self.silent = self.silent.saturating_add(1);
            return Err(VoiceError::Unavailable);
        };
        self.voices
            .try_reserve(1)
            .map_err(|e| VoiceError::Allocation(e.to_string()))?;
        let (group, policy) = self
            .groups
            .get(&handle.key())
            .copied()
            .ok_or(VoiceError::NotReady)?;
        let result = server
            .with_ready(handle, |asset| {
                output.admit_stream(asset, config, group, settings, policy)
            })
            .ok_or(VoiceError::NotReady)?;
        match result {
            Ok(ticket) => {
                self.reap();
                self.voices.push(Voice {
                    ticket: ticket.clone(),
                    _lease: VoiceLease::Stream {
                        _handle: handle.clone(),
                    },
                    attachment: None,
                });
                Ok(ticket)
            }
            Err(error) => {
                match error {
                    VoiceError::Unavailable => self.silent = self.silent.saturating_add(1),
                    _ => self.limited = self.limited.saturating_add(1),
                }
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests;
