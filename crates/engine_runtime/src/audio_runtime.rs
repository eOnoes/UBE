use crate::{AppConfig, RuntimeError};
use engine_assets::{
    AssetKey, AssetPayload, AssetServer, AssetState, AssetUploader, Decoded, Handle, ResidentAsset,
    UploadAllowance, UploadStep,
};
use engine_audio::streaming::{AudioStreamSettings, StreamAsset};
use engine_audio::{
    AudioClip, AudioDeviceState, AudioDeviceStats, AudioListener, AudioMixSettings, AudioMixStats,
    AudioOutput, AudioPlaybackStats, SoundId, SoundPolicy, SpatialSettings, VoiceError,
    VoiceHandle, VoiceSettings, VoiceStats,
};
use std::collections::HashMap;
mod streams;
pub use streams::register_stream_loader;

trait VoiceOutput {
    fn admit_stream(
        &self,
        asset: &StreamAsset,
        config: AudioStreamSettings,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError>;
    fn admit(
        &self,
        clip: &AudioClip,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError>;
}
impl VoiceOutput for AudioOutput {
    fn admit_stream(
        &self,
        asset: &StreamAsset,
        config: AudioStreamSettings,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        self.play_stream(asset, config, group, settings, policy)
    }
    fn admit(
        &self,
        clip: &AudioClip,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        self.play_voice(clip, group, settings, policy)
    }
}
#[cfg(test)]
impl VoiceOutput for engine_audio::OfflineVoiceMixer {
    fn admit_stream(
        &self,
        asset: &StreamAsset,
        config: AudioStreamSettings,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        self.play_stream(asset, config, group, settings, policy)
    }
    fn admit(
        &self,
        clip: &AudioClip,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        self.play(clip, group, settings, policy)
    }
}

/// Register the actual scoped WAV/Ogg Vorbis decoder. AppConfig runtimes install this automatically.
pub fn register_sound_loader(server: &mut AssetServer) {
    register_stream_loader(server);
    let limit = server.decoded_byte_limit();
    server.register_loader::<AudioClip>(move |context| {
        if context.root.is_packed() {
            if context
                .root
                .resource_kind(context.path.as_str())
                .map_err(|e| e.to_string())?
                .is_some_and(|k| k != engine_assets::pack::PackKind::Audio)
            {
                return Err("packed resource is not audio".into());
            }
            let bytes = context
                .root
                .read_view(context.path.as_str(), engine_audio::MAX_AUDIO_INPUT as u64)
                .map_err(|e| crate::asset_runtime::describe_error(&e))?;
            let clip = AudioClip::decode_bytes_limited(&bytes, context.path.as_str(), limit)
                .map_err(|e| crate::asset_runtime::describe_error(&e))?;
            let size = clip.retained_bytes();
            return Ok(Decoded::new(clip, size, 0));
        }
        let path = context
            .root
            .resolve(context.path.as_str())
            .map_err(|e| crate::asset_runtime::describe_error(&e))?;
        let clip = if let Some(bytes) =
            context.cooked_bytes(engine_assets::CookAssetKind::Audio, limit)?
        {
            AudioClip::decode_bytes_limited(&bytes, path, limit)
        } else {
            AudioClip::load_limited(path, limit)
        }
        .map_err(|e| crate::asset_runtime::describe_error(&e))?;
        let bytes = clip.retained_bytes();
        tracing::debug!(
            path = context.path.as_str(),
            worker = std::thread::current().name(),
            bytes,
            "sound decoded on worker"
        );
        Ok(Decoded::new(clip, bytes, 0))
    });
}
pub(crate) struct RuntimeUploader<'a, T: AssetUploader = engine_render::Renderer> {
    pub renderer: &'a mut T,
}
impl<T: AssetUploader> AssetUploader for RuntimeUploader<'_, T> {
    fn transfer_bytes(&mut self, key: AssetKey, payload: &AssetPayload) -> Result<usize, String> {
        if payload.downcast_ref::<AudioClip>().is_some()
            || payload.downcast_ref::<StreamAsset>().is_some()
        {
            Ok(0)
        } else {
            self.renderer.transfer_bytes(key, payload)
        }
    }
    fn step(
        &mut self,
        key: AssetKey,
        payload: &AssetPayload,
        allowance: UploadAllowance,
    ) -> Result<UploadStep, String> {
        if payload.downcast_ref::<AudioClip>().is_some()
            || payload.downcast_ref::<StreamAsset>().is_some()
        {
            Ok(UploadStep {
                reused_bytes: 0,
                bytes: 0,
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 0,
                    gpu_bytes: 0,
                }),
            })
        } else {
            self.renderer.step(key, payload, allowance)
        }
    }
    fn discard(&mut self, key: AssetKey, resident: Option<ResidentAsset>) {
        self.renderer.discard(key, resident);
    }
    fn supports_reuse(&self) -> bool {
        true
    }
    fn promote(
        &mut self,
        current: AssetKey,
        replacement: AssetKey,
        previous: Option<ResidentAsset>,
    ) -> AssetKey {
        self.renderer.promote(current, replacement, previous)
    }
    fn managed_gpu_bytes(&self, server_id: u64) -> Option<usize> {
        self.renderer.managed_gpu_bytes(server_id)
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioStats {
    pub mix: AudioMixStats,
    pub device: AudioDeviceStats,
    pub skipped_no_output: usize,
    pub playback: AudioPlaybackStats,
    pub voices: VoiceStats,
    pub pending_bindings: usize,
    pub ready_bindings: usize,
    pub failed_bindings: usize,
    pub retained_voice_leases: usize,
    pub skipped_not_ready: usize,
    pub skipped_voice_limit: usize,
    pub unregistered_requests: usize,
}
enum VoiceLease {
    Clip { _handle: Handle<AudioClip> },
    Stream { _handle: Handle<StreamAsset> },
}
struct Voice {
    ticket: VoiceHandle,
    _lease: VoiceLease,
    attachment: Option<(engine_scene::Entity, [f32; 3])>,
}
#[derive(Default)]
pub(crate) struct RuntimeAudio {
    footstep: Option<Handle<AudioClip>>,
    effects: HashMap<String, Handle<AudioClip>>,
    streams: HashMap<String, (Handle<StreamAsset>, AudioStreamSettings)>,
    groups: HashMap<AssetKey, (SoundId, SoundPolicy)>,
    voices: Vec<Voice>,
    skipped: usize,
    limited: usize,
    unknown: usize,
    silent: usize,
    startup_failed: bool,
    listener_invalid: bool,
}
impl RuntimeAudio {
    pub fn new(config: &AppConfig, server: &mut AssetServer) -> Result<Self, RuntimeError> {
        config.validate_settings()?;
        let footstep = config
            .footstep_sound_path()
            .map(|path| {
                path.to_str()
                    .ok_or_else(|| RuntimeError::asset_settings("sound paths must be UTF-8"))
                    .map(|path| server.load::<AudioClip>(path))
            })
            .transpose()?;
        let mut effects = HashMap::new();
        for (name, path) in config.sound_effects() {
            let path = path
                .to_str()
                .ok_or_else(|| RuntimeError::asset_settings("sound paths must be UTF-8"))?;
            effects.insert(name.clone(), server.load::<AudioClip>(path));
        }
        let mut streams = HashMap::new();
        for (name, path, settings) in config.streaming_sounds() {
            let path = path
                .to_str()
                .ok_or_else(|| RuntimeError::asset_settings("sound paths must be UTF-8"))?;
            streams.insert(name.clone(), (server.load::<StreamAsset>(path), *settings));
        }
        let mut groups = HashMap::new();
        let mut next = 1;
        let mut bind = |key: AssetKey, policy: SoundPolicy| -> Result<(), RuntimeError> {
            if let Some((_, previous)) = groups.get(&key) {
                if *previous != policy {
                    return Err(RuntimeError::asset_settings(
                        "aliases of one audio asset must have identical sound policies",
                    ));
                }
            } else {
                groups.insert(key, (SoundId(next), policy));
                next += 1;
            }
            Ok(())
        };
        if let Some(handle) = &footstep {
            bind(handle.key(), config.footstep_sound_policy())?;
        }
        let mut names: Vec<_> = effects.keys().collect();
        names.sort();
        for name in names {
            bind(effects[name].key(), config.sound_policy(name))?;
        }
        let mut names: Vec<_> = streams.keys().collect();
        names.sort();
        for name in names {
            bind(streams[name].0.key(), config.sound_policy(name))?;
        }
        let mut voices = Vec::new();
        voices
            .try_reserve_exact(config.audio_output_settings().voice_limits.max_voices)
            .map_err(|e| {
                RuntimeError::asset_settings(&format!("allocate audio asset leases: {e}"))
            })?;
        Ok(Self {
            footstep,
            effects,
            streams,
            groups,
            voices,
            ..Default::default()
        })
    }
    pub fn open_output(
        &mut self,
        settings: engine_audio::AudioOutputSettings,
        open: impl FnOnce(
            engine_audio::AudioOutputSettings,
        ) -> Result<AudioOutput, engine_audio::AudioError>,
    ) -> Result<Option<AudioOutput>, RuntimeError> {
        use engine_audio::AudioOutputPolicy;
        settings.validate().map_err(RuntimeError::audio_settings)?;
        self.startup_failed = false;
        if settings.policy == AudioOutputPolicy::Disabled
            || (!self.configured() && settings.policy != AudioOutputPolicy::Required)
        {
            tracing::info!("audio disabled");
            return Ok(None);
        }
        match open(settings) {
            Ok(output) => {
                tracing::info!(
                    game_sounds = self.effects_count(),
                    "audio output service starting"
                );
                Ok(Some(output))
            }
            Err(error) if settings.policy == AudioOutputPolicy::Optional => {
                tracing::warn!(%error,"audio service could not start; continuing silently");
                self.startup_failed = true;
                Ok(None)
            }
            Err(error) => Err(RuntimeError::audio(error)),
        }
    }
    pub fn configured(&self) -> bool {
        self.footstep.is_some() || !self.effects.is_empty() || !self.streams.is_empty()
    }
    pub fn effects_count(&self) -> usize {
        self.effects.len() + self.streams.len()
    }
    pub fn reap(&mut self) {
        self.voices.retain(|voice| !voice.ticket.is_finished());
    }
    fn play_on(
        &mut self,
        handle: &Handle<AudioClip>,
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
        // Reserve before admission. A failed owner allocation cannot orphan a started voice.
        self.voices
            .try_reserve(1)
            .map_err(|e| VoiceError::Allocation(e.to_string()))?;
        let (group, policy) = self
            .groups
            .get(&handle.key())
            .copied()
            .ok_or(VoiceError::NotReady)?;
        match server
            .with_ready(handle, |clip| output.admit(clip, group, settings, policy))
            .ok_or(VoiceError::NotReady)?
        {
            Ok(ticket) => {
                self.reap(); // A successful admission may have stolen an older lease.
                self.voices.push(Voice {
                    ticket: ticket.clone(),
                    _lease: VoiceLease::Clip {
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
    pub fn footstep(
        &mut self,
        position: [f32; 3],
        server: &AssetServer,
        output: &Option<AudioOutput>,
    ) -> bool {
        let handle = self.footstep.clone();
        handle.is_some_and(|handle| {
            self.play_on(
                &handle,
                VoiceSettings {
                    spatial: Some(SpatialSettings {
                        position,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                server,
                output.as_ref().map(|o| o as &dyn VoiceOutput),
            )
            .is_ok()
        })
    }
    pub fn effect(
        &mut self,
        name: &str,
        server: &AssetServer,
        output: &Option<AudioOutput>,
    ) -> bool {
        self.request(name, VoiceSettings::default(), server, output)
            .is_ok()
    }
    pub fn request(
        &mut self,
        name: &str,
        settings: VoiceSettings,
        server: &AssetServer,
        output: &Option<AudioOutput>,
    ) -> Result<VoiceHandle, VoiceError> {
        self.request_on(
            name,
            settings,
            server,
            output.as_ref().map(|o| o as &dyn VoiceOutput),
        )
    }
    fn request_on(
        &mut self,
        name: &str,
        settings: VoiceSettings,
        server: &AssetServer,
        output: Option<&dyn VoiceOutput>,
    ) -> Result<VoiceHandle, VoiceError> {
        if let Some(handle) = self.effects.get(name).cloned() {
            self.play_on(&handle, settings, server, output)
        } else if let Some((handle, config)) = self.streams.get(name).cloned() {
            self.play_stream_on(&handle, config, settings, server, output)
        } else {
            self.unknown = self.unknown.saturating_add(1);
            tracing::warn!(effect = name, "game requested an unregistered sound effect");
            Err(VoiceError::NotReady)
        }
    }
    pub fn apply_requests(
        &mut self,
        requests: Vec<crate::SoundRequest>,
        server: &AssetServer,
        output: &Option<AudioOutput>,
        plugin: &mut dyn crate::GamePlugin,
    ) {
        self.apply_requests_on(
            requests,
            server,
            output.as_ref().map(|o| o as &dyn VoiceOutput),
            plugin,
        );
    }
    fn apply_requests_on(
        &mut self,
        requests: Vec<crate::SoundRequest>,
        server: &AssetServer,
        output: Option<&dyn VoiceOutput>,
        plugin: &mut dyn crate::GamePlugin,
    ) {
        for request in requests {
            let (id, result) = self.start_requested_sound(request, server, output);
            plugin.on_voice_started(id, result);
        }
    }
    fn start_requested_sound(
        &mut self,
        request: crate::SoundRequest,
        server: &AssetServer,
        output: Option<&dyn VoiceOutput>,
    ) -> (u64, Result<VoiceHandle, VoiceError>) {
        (
            request.request_id,
            self.request_on(&request.sound, request.settings, server, output),
        )
    }

    pub fn stats(&self, server: &AssetServer, output: &Option<AudioOutput>) -> AudioStats {
        let mut stats = AudioStats {
            mix: output
                .as_ref()
                .map_or_else(Default::default, AudioOutput::mix_stats),
            device: output.as_ref().map_or_else(
                || {
                    if self.startup_failed {
                        AudioDeviceStats {
                            state: AudioDeviceState::Silent,
                            worker_errors: 1,
                            ..Default::default()
                        }
                    } else {
                        Default::default()
                    }
                },
                AudioOutput::device_stats,
            ),
            skipped_no_output: self.silent,
            playback: output
                .as_ref()
                .map_or_else(Default::default, AudioOutput::playback_stats),
            voices: output
                .as_ref()
                .map_or_else(Default::default, AudioOutput::voice_stats),
            retained_voice_leases: self.voices.len(),
            skipped_not_ready: self.skipped,
            skipped_voice_limit: self.limited,
            unregistered_requests: self.unknown,
            ..Default::default()
        };
        for handle in self.footstep.iter().chain(self.effects.values()) {
            match server.state(handle) {
                Some(AssetState::Pending) => stats.pending_bindings += 1,
                Some(AssetState::Ready) => stats.ready_bindings += 1,
                Some(AssetState::Failed(_)) => stats.failed_bindings += 1,
                None => {}
            }
        }
        for (handle, _) in self.streams.values() {
            match server.state(handle) {
                Some(AssetState::Pending) => stats.pending_bindings += 1,
                Some(AssetState::Ready) => stats.ready_bindings += 1,
                Some(AssetState::Failed(_)) => stats.failed_bindings += 1,
                None => {}
            }
        }
        stats
    }
    pub fn clear(&mut self) {
        for voice in &self.voices {
            let _ = voice.ticket.stop(std::time::Duration::ZERO);
        }
        self.footstep = None;
        self.effects.clear();
        self.streams.clear();
        self.groups.clear();
        self.voices.clear();
    }
    fn request_emitter_on(
        &mut self,
        request: crate::EmitterRequest,
        scene: &engine_scene::Scene,
        server: &AssetServer,
        output: Option<&dyn VoiceOutput>,
    ) -> Result<VoiceHandle, VoiceError> {
        let position = emitter_position(scene, request.entity, request.local_offset)?;
        let mut settings = request.sound.settings;
        if let Some(spatial) = &mut settings.spatial {
            spatial.position = position;
        }
        let handle = self.request_on(&request.sound.sound, settings, server, output)?;
        if let Some(voice) = self.voices.last_mut() {
            voice.attachment = Some((request.entity, request.local_offset));
        }
        Ok(handle)
    }
    pub(crate) fn apply_gameplay_audio(
        &mut self,
        requests: impl IntoIterator<Item = crate::gameplay_context::GameplayAudioRequest>,
        scene: &engine_scene::Scene,
        server: &AssetServer,
        output: &Option<AudioOutput>,
        plugin: &mut dyn crate::GamePlugin,
    ) {
        self.apply_gameplay_audio_on(
            requests,
            scene,
            server,
            output.as_ref().map(|o| o as &dyn VoiceOutput),
            plugin,
        );
    }

    fn apply_gameplay_audio_on(
        &mut self,
        requests: impl IntoIterator<Item = crate::gameplay_context::GameplayAudioRequest>,
        scene: &engine_scene::Scene,
        server: &AssetServer,
        output: Option<&dyn VoiceOutput>,
        plugin: &mut dyn crate::GamePlugin,
    ) {
        use crate::gameplay_context::GameplayAudioRequest;
        for request in requests {
            let (id, result) = match request {
                GameplayAudioRequest::Sound(sound) => {
                    self.start_requested_sound(sound, server, output)
                }
                GameplayAudioRequest::Emitter(emitter) => (
                    emitter.sound.request_id,
                    self.request_emitter_on(emitter, scene, server, output),
                ),
            };
            plugin.on_voice_started(id, result);
        }
    }

    pub fn update_emitters(&mut self, scene: &engine_scene::Scene) {
        for voice in &self.voices {
            if voice.ticket.is_finished() || voice.ticket.is_stopping() {
                continue;
            }
            if let Some((entity, offset)) = voice.attachment {
                let updated = (|| {
                    let position = emitter_position(scene, entity, offset)?;
                    if let Some(mut spatial) = voice.ticket.spatial()? {
                        spatial.position = position;
                        voice.ticket.set_spatial(Some(spatial))?;
                    }
                    Ok::<(), VoiceError>(())
                })();
                if updated.is_err() {
                    let _ = voice.ticket.stop(std::time::Duration::ZERO);
                }
            }
        }
    }
    pub fn cancel_emitters(&mut self) {
        for voice in &self.voices {
            if voice.attachment.is_some() {
                let _ = voice.ticket.stop(std::time::Duration::ZERO);
            }
        }
    }
    pub fn cancel_session_voices(&mut self) {
        for voice in &self.voices {
            let _ = voice.ticket.stop(std::time::Duration::ZERO);
        }
        self.voices.clear();
    }
    pub fn update_listener(
        &mut self,
        camera: &engine_render::Camera,
        output: &Option<AudioOutput>,
    ) {
        let Some(output) = output else {
            return;
        };
        match output.set_listener(listener_from_camera(camera)) {
            Ok(()) => self.listener_invalid = false,
            Err(error) => {
                if !self.listener_invalid {
                    tracing::warn!(%error,"audio listener update rejected; keeping previous listener");
                }
                self.listener_invalid = true;
            }
        }
    }
    pub fn apply_mix(
        settings: AudioMixSettings,
        output: &Option<AudioOutput>,
        plugin: &mut dyn crate::GamePlugin,
    ) {
        let result = settings
            .validate()
            .map_err(VoiceError::from)
            .and_then(|()| {
                output
                    .as_ref()
                    .ok_or(VoiceError::Unavailable)?
                    .set_mix(settings)
            });
        plugin.on_audio_mix_result(result);
    }
}

fn emitter_position(
    scene: &engine_scene::Scene,
    entity: engine_scene::Entity,
    offset: [f32; 3],
) -> Result<[f32; 3], VoiceError> {
    SpatialSettings {
        position: offset,
        ..Default::default()
    }
    .validate()?;
    let matrix = scene.world_matrix(entity).ok_or(VoiceError::Attachment)?;
    let position = std::array::from_fn(|i| {
        matrix[3][i]
            + matrix[0][i] * offset[0]
            + matrix[1][i] * offset[1]
            + matrix[2][i] * offset[2]
    });
    SpatialSettings {
        position,
        ..Default::default()
    }
    .validate()?;
    Ok(position)
}
fn listener_from_camera(camera: &engine_render::Camera) -> AudioListener {
    let position = camera.position();
    let target = camera.target();
    AudioListener {
        position,
        forward: std::array::from_fn(|i| target[i] - position[i]),
        up: camera.up(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    fn server() -> AssetServer {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let root = engine_assets::AssetRoot::select(Some(&path), None, &path, &path).unwrap();
        let registry = engine_assets::AssetRegistry::scan(&root).unwrap();
        let mut server = AssetServer::new(
            root,
            registry,
            engine_assets::AssetServerConfig {
                cache_bytes: 0,
                ..Default::default()
            },
        )
        .unwrap();
        register_sound_loader(&mut server);
        server
    }
    struct Cpu;
    impl AssetUploader for Cpu {
        fn step(
            &mut self,
            _: AssetKey,
            p: &AssetPayload,
            _: UploadAllowance,
        ) -> Result<UploadStep, String> {
            assert!(p.downcast_ref::<AudioClip>().is_some());
            assert_eq!(p.upload_bytes, 0);
            Ok(UploadStep {
                reused_bytes: 0,
                bytes: 0,
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 0,
                    gpu_bytes: 0,
                }),
            })
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
    }
    fn finish(server: &mut AssetServer) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while server.stats().pending > 0 {
            assert!(Instant::now() < deadline);
            server.commit(Default::default(), &mut Cpu);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    #[ignore = "explicit headless cooked Ogg CLI fixture proof; UBE_AUDIO_PROOF_ROOT required"]
    fn cooked_ogg_worker_proof() {
        let path =
            std::path::PathBuf::from(std::env::var_os("UBE_AUDIO_PROOF_ROOT").expect("proof root"));
        let root = engine_assets::AssetRoot::select(Some(&path), None, &path, &path).unwrap();
        let registry = engine_assets::AssetRegistry::scan(&root).unwrap();
        let mut server = AssetServer::new(
            root,
            registry,
            engine_assets::AssetServerConfig {
                cache_bytes: 0,
                ..Default::default()
            },
        )
        .unwrap();
        register_sound_loader(&mut server);
        let clip = server.load::<AudioClip>("clip.ogg");
        let alias = server.load::<AudioClip>("assets/clip.ogg");
        assert_eq!(clip, alias);
        finish(&mut server);
        assert_eq!(server.state(&clip), Some(AssetState::Ready));
        assert_ne!(
            server.decode_thread(&clip),
            Some(std::thread::current().id())
        );
        let (channels, rate, frames, bytes) = server
            .with_ready(&clip, |a| {
                (
                    a.channels(),
                    a.sample_rate(),
                    a.frames(),
                    a.retained_bytes(),
                )
            })
            .unwrap();
        assert_eq!((channels, rate, frames), (2, 48000, 24000));
        assert_eq!(server.stats().cpu_bytes, bytes);
        let weak = clip.downgrade();
        drop(clip);
        drop(alias);
        server.commit(Default::default(), &mut Cpu);
        assert_eq!(server.stats().cpu_bytes, 0);
        assert_eq!(server.stats().gpu_bytes, 0);
        assert!(weak.upgrade().is_none());
        let bad = server.load::<AudioClip>("bad.ogg");
        finish(&mut server);
        assert!(matches!(server.state(&bad), Some(AssetState::Failed(_))));
        assert_eq!(bad, server.load::<AudioClip>("bad.ogg"));
        assert_eq!(server.stats().cpu_bytes, 0);
        println!(
            "AUDIO_WORKER_PASS channels={channels} rate={rate} frames={frames} final_cpu=0 final_gpu=0 failed_isolated=true window_created=false output_device_opened=false"
        );
    }
    #[cfg(feature = "development-cook")]
    #[test]
    #[ignore = "explicit automatic WAV cook/normal audio worker proof; no windows/devices"]
    fn development_cook_audio_worker_proof() {
        use std::{fs, path::PathBuf};
        let path = PathBuf::from(
            std::env::var_os("UBE_DEVELOPMENT_COOK_PROOF_ROOT").expect("source root"),
        );
        let cache = PathBuf::from(
            std::env::var_os("UBE_DEVELOPMENT_COOK_PROOF_CACHE").expect("fresh cache"),
        );
        let root = engine_assets::AssetRoot::discover(Some(&path)).unwrap();
        let mut original = None;
        for pass in 0..3 {
            let registry = engine_assets::AssetRegistry::scan(&root).unwrap();
            let id = registry.metadata("clip.wav").unwrap().unwrap().id;
            let mut server = AssetServer::new(
                root.clone(),
                registry,
                engine_assets::AssetServerConfig {
                    development_cook_cache: Some(cache.clone()),
                    cache_bytes: 0,
                    ..Default::default()
                },
            )
            .unwrap();
            register_sound_loader(&mut server);
            let h = server.load::<AudioClip>("clip.wav");
            let alias = server.load::<AudioClip>(engine_assets::AssetRequest::Id {
                id,
                path_hint: "stale.wav".into(),
            });
            assert_eq!(h, alias);
            finish(&mut server);
            assert_eq!(server.state(&h), Some(AssetState::Ready));
            assert_ne!(server.decode_thread(&h), Some(std::thread::current().id()));
            assert_eq!(
                server.with_ready(&h, |c| (c.channels(), c.sample_rate(), c.frames())),
                Some((2, 48000, 24000))
            );
            let stats = server.development_cook_stats();
            assert_eq!((stats.requests, stats.failures), (1, 0));
            match pass {
                0 => assert_eq!((stats.builds, stats.producers), (1, 1)),
                1 => assert_eq!((stats.hits, stats.producers), (1, 0)),
                _ => assert_eq!((stats.repairs, stats.producers), (1, 1)),
            }
            let weak = h.downgrade();
            drop((h, alias));
            server.commit(Default::default(), &mut Cpu);
            assert!(weak.upgrade().is_none());
            assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
            let objects: Vec<_> = fs::read_dir(&cache)
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|e| e == "ubec"))
                .collect();
            assert_eq!(objects.len(), 1);
            let bytes = fs::read(&objects[0]).unwrap();
            if let Some(first) = &original {
                assert_eq!(first, &bytes);
            } else {
                original = Some(bytes.clone());
            }
            if pass == 1 {
                let mut corrupt = bytes;
                *corrupt.last_mut().unwrap() ^= 1;
                fs::write(&objects[0], corrupt).unwrap();
            }
        }
        println!(
            "DEV_COOK_AUDIO_PASS cold=true warm=true repaired=true source_id=true frames=24000 rate=48000 channels=2 final_cpu=0 final_gpu=0 window_created=false output_device_opened=false"
        );
    }
    #[test]
    fn aliases_share_one_worker_decoded_clip_and_release_without_device() {
        let mut server = server();
        let config = AppConfig::new("sound-test")
            .without_audio()
            .with_sound_effect("a", "audio/footstep.wav")
            .with_sound_effect("b", "assets/audio/footstep.wav");
        let mut sounds = RuntimeAudio::new(&config, &mut server).unwrap();
        assert_eq!(sounds.effects["a"], sounds.effects["b"]);
        assert!(!sounds.effect("a", &server, &None));
        assert_eq!(sounds.stats(&server, &None).skipped_not_ready, 1);
        finish(&mut server);
        assert_eq!(server.stats().ready, 1);
        assert_eq!(sounds.stats(&server, &None).ready_bindings, 2);
        assert!(!sounds.effect("a", &server, &None));
        assert_eq!(sounds.stats(&server, &None).skipped_no_output, 1);
        assert_ne!(
            server.decode_thread(&sounds.effects["a"]),
            Some(std::thread::current().id())
        );
        assert!(
            server
                .with_ready(&sounds.effects["a"], AudioClip::frames)
                .unwrap()
                > 1000
        );
        assert_eq!(server.stats().gpu_bytes, 0);
        sounds.clear();
        server.commit(Default::default(), &mut Cpu);
        assert_eq!(server.stats().cpu_bytes, 0);
        assert_eq!(server.stats().live, 0);
    }
    #[test]
    fn runtime_optional_failure_is_silent_required_failure_propagates_and_disabled_never_opens() {
        use engine_audio::{AudioError, AudioOutputPolicy as Policy, AudioOutputSettings};
        let mut server = server();
        let config = AppConfig::new("device policy")
            .without_audio()
            .with_sound_effect("probe", "audio/footstep.wav");
        let mut sounds = RuntimeAudio::new(&config, &mut server).unwrap();
        let disabled = AudioOutputSettings {
            policy: Policy::Disabled,
            ..Default::default()
        };
        assert!(
            sounds
                .open_output(disabled, |_| panic!("disabled opened output"))
                .unwrap()
                .is_none()
        );
        let output = sounds
            .open_output(AudioOutputSettings::default(), |_| {
                Err(AudioError::Output("synthetic unavailable".into()))
            })
            .unwrap();
        assert!(output.is_none());
        let stats = sounds.stats(&server, &output);
        assert_eq!(stats.device.state, AudioDeviceState::Silent);
        assert_eq!(stats.device.worker_errors, 1);
        let required = AudioOutputSettings {
            policy: Policy::Required,
            ..Default::default()
        };
        let error = sounds
            .open_output(required, |_| {
                Err(AudioError::Output("synthetic required failure".into()))
            })
            .err()
            .unwrap();
        assert!(
            crate::asset_runtime::describe_error(&error).contains("synthetic required failure")
        );
        let mut unconfigured = RuntimeAudio::default();
        assert!(
            unconfigured
                .open_output(AudioOutputSettings::default(), |_| panic!(
                    "unconfigured optional output opened"
                ))
                .unwrap()
                .is_none()
        );
        assert!(
            unconfigured
                .open_output(required, |_| Err(AudioError::Output(
                    "required even without bindings".into()
                )))
                .is_err()
        );
    }
    #[test]
    fn missing_sound_is_cached_failed_silence_and_unregistered_names_are_distinct() {
        let mut server = server();
        let config = AppConfig::new("bad-sound")
            .without_audio()
            .with_sound_effect("bad", "audio/no-such-clip.wav");
        let mut sounds = RuntimeAudio::new(&config, &mut server).unwrap();
        finish(&mut server);
        assert_eq!(sounds.stats(&server, &None).failed_bindings, 1);
        assert!(!sounds.effect("bad", &server, &None));
        assert!(!sounds.effect("bad", &server, &None));
        assert!(!sounds.effect("unknown", &server, &None));
        let stats = sounds.stats(&server, &None);
        assert_eq!(stats.skipped_not_ready, 2);
        assert_eq!(stats.unregistered_requests, 1);
        assert_eq!(stats.playback.queued_voices, 0);
        assert_eq!(server.stats().outstanding_jobs, 0);
        assert_eq!(server.stats().failed, 1);
    }

    #[test]
    fn gameplay_audio_requests_start_real_voices_and_preserve_emitter_tracking() {
        use crate::gameplay_context::GameplayAudioRequest::{Emitter, Sound};
        #[derive(Default)]
        struct Receiver(Vec<(u64, VoiceHandle)>);
        impl crate::GamePlugin for Receiver {
            fn on_voice_started(&mut self, id: u64, result: Result<VoiceHandle, VoiceError>) {
                self.0.push((id, result.unwrap()));
            }
        }
        let mut server = server();
        let config = AppConfig::new("context-audio")
            .without_audio()
            .with_sound_effect("steps", "audio/footstep.wav");
        let mut audio = RuntimeAudio::new(&config, &mut server).unwrap();
        finish(&mut server);
        let mut scene = crate::Scene::new();
        let entity = scene.spawn(Default::default());
        let mixer = engine_audio::OfflineVoiceMixer::new(Default::default()).unwrap();
        let request = |id| crate::SoundRequest {
            request_id: id,
            sound: "steps".into(),
            settings: VoiceSettings {
                looping: true,
                ..Default::default()
            },
        };
        let mut emitter = request(21);
        emitter.settings.spatial = Some(SpatialSettings::default());
        let mut receiver = Receiver::default();
        audio.apply_gameplay_audio_on(
            [
                Emitter(crate::EmitterRequest {
                    sound: emitter,
                    entity,
                    local_offset: [1., 0., 0.],
                }),
                Sound(request(22)),
            ],
            &scene,
            &server,
            Some(&mixer),
            &mut receiver,
        );
        assert_eq!(
            receiver.0.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [21, 22]
        );
        assert_eq!(
            receiver.0[0].1.spatial().unwrap().unwrap().position,
            [1., 0., 0.]
        );
        let mut pcm = [0.0; 1024];
        mixer.render(&mut pcm).unwrap();
        assert!(pcm.iter().any(|sample| sample.abs() > 0.0001));
        scene.despawn(entity);
        audio.update_emitters(&scene);
        receiver.0[1].1.stop(Duration::ZERO).unwrap();
        mixer.render(&mut pcm).unwrap();
        assert!(receiver.0.iter().all(|(_, handle)| handle.is_finished()));
    }

    #[test]
    fn feedback_results_alias_admission_controls_and_asset_leases_use_the_real_mixer() {
        #[derive(Default)]
        struct Game {
            results: Vec<(u64, Result<VoiceHandle, VoiceError>)>,
        }
        impl crate::GamePlugin for Game {
            fn on_voice_started(&mut self, id: u64, result: Result<VoiceHandle, VoiceError>) {
                self.results.push((id, result));
            }
        }
        let mut server = server();
        let policy = SoundPolicy {
            cooldown: Duration::from_millis(10),
            max_instances: 1,
        };
        let config = AppConfig::new("voice-feedback")
            .without_audio()
            .with_sound_effect("a", "audio/footstep.wav")
            .with_sound_effect("b", "assets/audio/footstep.wav")
            .with_sound_policy("a", policy)
            .with_sound_policy("b", policy);
        let mut sounds = RuntimeAudio::new(&config, &mut server).unwrap();
        finish(&mut server);
        let weak = sounds.effects["a"].downgrade();
        let mixer = engine_audio::OfflineVoiceMixer::new(Default::default()).unwrap();
        let mut game = Game::default();
        let request = |id, sound: &str| crate::SoundRequest {
            request_id: id,
            sound: sound.into(),
            settings: VoiceSettings {
                looping: true,
                ..Default::default()
            },
        };
        sounds.apply_requests_on(
            vec![
                request(101, "a"),
                request(102, "b"),
                request(103, "missing"),
            ],
            &server,
            Some(&mixer),
            &mut game,
        );
        assert_eq!(
            game.results.iter().map(|r| r.0).collect::<Vec<_>>(),
            vec![101, 102, 103]
        );
        assert!(matches!(game.results[1].1, Err(VoiceError::Cooldown)));
        assert!(matches!(game.results[2].1, Err(VoiceError::NotReady)));
        let h = game.results[0].1.as_ref().unwrap().clone();
        let mut pcm = vec![0.; 960];
        mixer.render(&mut pcm).unwrap();
        assert!(pcm.iter().any(|s| *s != 0.));
        assert!(matches!(
            sounds.request_on("b", Default::default(), &server, Some(&mixer)),
            Err(VoiceError::Instances)
        ));
        h.set_gain(0.).unwrap();
        mixer.render(&mut pcm).unwrap();
        assert!(pcm.iter().all(|s| *s == 0.));
        h.set_gain(0.5).unwrap();
        h.set_pitch(2.).unwrap();
        h.set_paused(true).unwrap();
        mixer.render(&mut pcm).unwrap();
        assert!(pcm.iter().all(|s| *s == 0.));
        sounds.effects.clear(); // Only the admitted voice lease now pins the shared asset.
        server.commit(Default::default(), &mut Cpu);
        assert!(weak.upgrade().is_some());
        assert!(server.stats().cpu_bytes > 0);
        h.stop(Duration::from_millis(10)).unwrap();
        mixer.render(&mut pcm).unwrap();
        sounds.reap();
        server.commit(Default::default(), &mut Cpu);
        assert_eq!(h.end_reason(), Some(engine_audio::VoiceEnd::Stopped));
        assert!(weak.upgrade().is_none());
        assert_eq!(server.stats().cpu_bytes, 0);
        assert_eq!(mixer.stats().resident_sources, 0);
        assert!(sounds.voices.is_empty());
        sounds.apply_requests(vec![request(104, "missing")], &server, &None, &mut game);
        assert_eq!(game.results.len(), 4);
        assert_eq!(game.results[3].0, 104);
    }

    #[test]
    fn replacing_an_asset_preserves_the_old_voice_pcm_until_its_handle_stops() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let mut server = server();
        let generation = Arc::new(AtomicUsize::new(0));
        let worker_generation = generation.clone();
        server.register_loader::<AudioClip>(move |_| {
            let value: i16 = if worker_generation.fetch_add(1, Ordering::Relaxed) == 0 {
                8192
            } else {
                16384
            };
            let mut wav = Vec::new();
            wav.extend(b"RIFF");
            wav.extend(44u32.to_le_bytes());
            wav.extend(b"WAVEfmt ");
            wav.extend(16u32.to_le_bytes());
            wav.extend(1u16.to_le_bytes());
            wav.extend(1u16.to_le_bytes());
            wav.extend(48000u32.to_le_bytes());
            wav.extend(96000u32.to_le_bytes());
            wav.extend(2u16.to_le_bytes());
            wav.extend(16u16.to_le_bytes());
            wav.extend(b"data");
            wav.extend(8u32.to_le_bytes());
            for _ in 0..4 {
                wav.extend(value.to_le_bytes());
            }
            let clip = AudioClip::decode_bytes_limited(&wav, "generated-generation.wav", 4096)
                .map_err(|e| e.to_string())?;
            let bytes = clip.retained_bytes();
            Ok(Decoded::new(clip, bytes, 0))
        });
        let config = AppConfig::new("version retention")
            .without_audio()
            .with_sound_effect("a", "audio/footstep.wav");
        let mut sounds = RuntimeAudio::new(&config, &mut server).unwrap();
        finish(&mut server);
        let mixer = engine_audio::OfflineVoiceMixer::new(Default::default()).unwrap();
        let settings = VoiceSettings {
            looping: true,
            ..Default::default()
        };
        let first = sounds
            .request_on("a", settings, &server, Some(&mixer))
            .unwrap();
        let mut pcm = [0.; 8];
        mixer.render(&mut pcm).unwrap();
        assert_eq!(pcm, [0.25; 8]);
        let handle = sounds.effects["a"].clone();
        let key = handle.key();
        server.reload(&handle).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while server.stats().outstanding_jobs != 0 || generation.load(Ordering::Relaxed) < 2 {
            assert!(Instant::now() < deadline);
            server.commit(Default::default(), &mut Cpu);
            std::thread::sleep(Duration::from_millis(1));
        }
        server.commit(Default::default(), &mut Cpu);
        assert_eq!(handle.key(), key);
        mixer.render(&mut pcm).unwrap();
        assert_eq!(pcm, [0.25; 8]);
        let second = sounds
            .request_on("a", settings, &server, Some(&mixer))
            .unwrap();
        mixer.render(&mut pcm).unwrap();
        assert_eq!(pcm, [0.75; 8]);
        first.stop(Duration::ZERO).unwrap();
        mixer.render(&mut pcm).unwrap();
        assert_eq!(pcm, [0.5; 8]);
        assert!(!second.is_finished());
        second.stop(Duration::ZERO).unwrap();
        mixer.render(&mut pcm).unwrap();
        assert_eq!(pcm, [0.; 8]);
        sounds.clear();
        drop(handle);
        server.commit(Default::default(), &mut Cpu);
        assert_eq!(server.stats().cpu_bytes, 0);
        assert_eq!(mixer.stats().resident_sources, 0);
    }

    #[test]
    fn attached_emitters_follow_world_offsets_and_cancel_on_despawn_reuse_and_replacement() {
        use crate::{EmitterRequest, Scene, SoundRequest, Transform};
        let mut server = server();
        let config = AppConfig::new("emitters")
            .without_audio()
            .with_sound_effect("a", "audio/footstep.wav");
        let mut sounds = RuntimeAudio::new(&config, &mut server).unwrap();
        finish(&mut server);
        let mixer = engine_audio::OfflineVoiceMixer::new(Default::default()).unwrap();
        let mut scene = Scene::new();
        let entity = scene.spawn(Transform::default().with_translation([-1., 0., 0.]));
        let request = |entity| EmitterRequest {
            sound: SoundRequest {
                request_id: 42,
                sound: "a".into(),
                settings: VoiceSettings {
                    looping: true,
                    spatial: Some(Default::default()),
                    ..Default::default()
                },
            },
            entity,
            local_offset: [0.; 3],
        };
        let authored = engine_scene::AudioEmitter {
            gain: 0.6,
            min_distance: 0.5,
            max_distance: 18.0,
            rolloff: engine_audio::DistanceRolloff::InverseSquare,
            ..engine_scene::AudioEmitter::new("a")
        };
        assert!(EmitterRequest::from_scene(&scene, entity, 42).is_none());
        scene
            .try_set_audio_emitter(entity, Some(authored.clone()))
            .unwrap();
        let mut source = EmitterRequest::from_scene(&scene, entity, 42).unwrap();
        assert_eq!(source.sound.request_id, 42);
        assert_eq!(source.sound.settings.gain, authored.gain);
        let spatial = source.sound.settings.spatial.unwrap();
        assert_eq!(
            (spatial.min_distance, spatial.max_distance, spatial.rolloff),
            (
                authored.min_distance,
                authored.max_distance,
                authored.rolloff
            )
        );
        source.sound.settings.looping = true;
        scene
            .try_set_audio_emitter(
                entity,
                Some(engine_scene::AudioEmitter {
                    spatial: false,
                    ..authored
                }),
            )
            .unwrap();
        assert!(
            EmitterRequest::from_scene(&scene, entity, 43)
                .unwrap()
                .sound
                .settings
                .spatial
                .is_none()
        );
        let h = sounds
            .request_emitter_on(source, &scene, &server, Some(&mixer))
            .unwrap();
        let mut data = vec![0.; 1024];
        mixer.render(&mut data).unwrap();
        assert!(data.as_chunks::<2>().0.iter().any(|f| f[0] != 0.));
        assert!(data.as_chunks::<2>().0.iter().all(|f| f[1] == 0.));
        scene
            .try_set_local_transform(entity, Transform::default().with_translation([1., 0., 0.]))
            .unwrap();
        sounds.update_emitters(&scene);
        mixer.render(&mut data).unwrap();
        assert!(data.as_chunks::<2>().0.iter().any(|f| f[1] != 0.));
        assert!(data.as_chunks::<2>().0.iter().all(|f| f[0] == 0.));
        h.set_spatial(None).unwrap();
        sounds.update_emitters(&scene);
        mixer.render(&mut data).unwrap();
        assert!(data.as_chunks::<2>().0.iter().all(|f| f[0] == f[1]));
        assert!(scene.despawn(entity));
        let reused = scene.spawn(Transform::default());
        assert_eq!(entity.index(), reused.index());
        assert_ne!(entity, reused);
        sounds.update_emitters(&scene);
        mixer.render(&mut data).unwrap();
        assert!(h.is_finished());
        assert!(data.iter().all(|s| *s == 0.));
        assert!(matches!(
            sounds.request_emitter_on(request(entity), &scene, &server, Some(&mixer)),
            Err(VoiceError::Attachment)
        ));
        let old = sounds
            .request_emitter_on(request(reused), &scene, &server, Some(&mixer))
            .unwrap();
        sounds.cancel_emitters();
        let mut replacement = Scene::new();
        replacement.spawn(Transform::default());
        sounds.update_emitters(&replacement);
        mixer.render(&mut data).unwrap();
        assert!(old.is_finished());
        let parent = scene.spawn(Transform {
            translation: [1., 2., 3.],
            scale: [2.; 3],
            rotation: [
                0.,
                std::f32::consts::FRAC_1_SQRT_2,
                0.,
                std::f32::consts::FRAC_1_SQRT_2,
            ],
        });
        let child = scene.spawn(Transform::default().with_translation([1., 0., 0.]));
        scene.set_parent(child, Some(parent)).unwrap();
        let actual = emitter_position(&scene, child, [0., 0., 1.]).unwrap();
        for (got, want) in actual.into_iter().zip([3., 2., 1.]) {
            assert!((got - want).abs() < 1e-5);
        }
        assert!(emitter_position(&scene, child, [f32::NAN; 3]).is_err());
        sounds.clear();
        server.commit(Default::default(), &mut Cpu);
        assert_eq!(server.stats().cpu_bytes, 0);
        assert_eq!(mixer.stats().resident_sources, 0);
    }

    #[test]
    fn camera_modes_and_mix_feedback_use_the_production_listener_and_settings_path() {
        #[derive(Default)]
        struct Game {
            results: Vec<Result<(), VoiceError>>,
            voices: Vec<u64>,
        }
        impl crate::GamePlugin for Game {
            fn on_audio_mix_result(&mut self, result: Result<(), VoiceError>) {
                self.results.push(result);
            }
            fn on_voice_started(&mut self, id: u64, _result: Result<VoiceHandle, VoiceError>) {
                self.voices.push(id);
            }
        }
        let mut game = Game::default();
        let output = Some(
            AudioOutput::start(engine_audio::AudioOutputSettings {
                policy: engine_audio::AudioOutputPolicy::Disabled,
                ..Default::default()
            })
            .unwrap(),
        );
        let mix = AudioMixSettings {
            master: 0.4,
            ..Default::default()
        };
        RuntimeAudio::apply_mix(mix, &output, &mut game);
        assert!(game.results[0].is_ok());
        assert_eq!(output.as_ref().unwrap().mix_stats().settings, mix);
        RuntimeAudio::apply_mix(mix, &None, &mut game);
        assert!(matches!(game.results[1], Err(VoiceError::Unavailable)));
        RuntimeAudio::apply_mix(
            AudioMixSettings {
                master: f32::NAN,
                ..mix
            },
            &output,
            &mut game,
        );
        assert!(matches!(game.results[2], Err(VoiceError::Mix(_))));
        assert_eq!(output.as_ref().unwrap().mix_stats().settings, mix);
        let mut controller = crate::camera_controller::CameraController::default();
        let mixer = engine_audio::OfflineVoiceMixer::new(Default::default()).unwrap();
        for _ in 0..3 {
            let camera = controller.render_camera(0.5);
            let listener = listener_from_camera(&camera);
            listener.validate().unwrap();
            assert_eq!(listener.position, camera.position());
            mixer.set_listener(listener).unwrap();
            assert_eq!(mixer.mix_stats().listener, listener);
            controller.cycle_camera_mode();
        }
        let mut server = server();
        let mut sounds = RuntimeAudio::new(
            &AppConfig::new("reject emitter").without_audio(),
            &mut server,
        )
        .unwrap();
        let mut scene = crate::Scene::new();
        let entity = scene.spawn(Default::default());
        scene.despawn(entity);
        sounds.apply_gameplay_audio(
            [crate::gameplay_context::GameplayAudioRequest::Emitter(
                crate::EmitterRequest {
                    sound: crate::SoundRequest {
                        request_id: 789,
                        sound: "missing".into(),
                        settings: Default::default(),
                    },
                    entity,
                    local_offset: [0.; 3],
                },
            )],
            &scene,
            &server,
            &None,
            &mut game,
        );
        assert_eq!(game.voices, vec![789]);
    }

    #[test]
    fn invalid_and_conflicting_alias_policies_are_rejected_before_output() {
        let mut server = server();
        let config = AppConfig::new("alias policies")
            .without_audio()
            .with_sound_effect("a", "audio/footstep.wav")
            .with_sound_effect("b", "assets/audio/footstep.wav")
            .with_sound_policy(
                "b",
                SoundPolicy {
                    max_instances: 1,
                    ..Default::default()
                },
            );
        let error = RuntimeAudio::new(&config, &mut server).err().unwrap();
        assert!(crate::asset_runtime::describe_error(&error).contains("aliases"));
        for config in [
            AppConfig::new("unknown policy").with_sound_policy("typo", Default::default()),
            AppConfig::new("invalid policy").with_footstep_sound_policy(SoundPolicy {
                max_instances: 0,
                ..Default::default()
            }),
        ] {
            assert!(config.validate_settings().is_err());
        }
    }
}
