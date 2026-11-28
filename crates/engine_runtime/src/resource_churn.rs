//! Sustained real scene/asset/GPU-owner lifecycle diagnostic; no native window or audio output.
use crate::{asset_runtime::RuntimeAssets, audio_runtime::RuntimeUploader};
use engine_assets::{
    AssetRegistry, AssetRoot, AssetServerConfig, AssetState, CommitBudget, CookCachePolicy, Handle,
    MaterialAsset, ReloadState, StaticModel, TextureAsset,
};
use engine_render::{GpuSnapshot, HeadlessAssetHost, RenderItem};
use engine_scene::{Entity, MaterialReference, ModelReference, Scene, Transform};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
#[derive(Clone, Debug)]
pub struct ResourceChurnConfig {
    pub seconds: u64,
    pub warmup_seconds: u64,
    pub root: PathBuf,
}
impl Default for ResourceChurnConfig {
    fn default() -> Self {
        Self {
            seconds: 600,
            warmup_seconds: 20,
            root: "artifacts/resource-churn".into(),
        }
    }
}
use crate::process_memory::process_memory as memory;
#[cfg(all(test, feature = "asset-tools", feature = "playtest-headless"))]
pub(crate) fn sample_process_memory() -> Result<[usize; 2], String> {
    let memory = memory()?;
    Ok([memory.private, memory.working])
}
fn png(root: &Path, name: &str, color: [u8; 4]) -> Result<(), String> {
    image::RgbaImage::from_pixel(32, 32, image::Rgba(color))
        .save(root.join(name))
        .map_err(|e| e.to_string())
}
fn color(seed: u64) -> [u8; 4] {
    [
        40 + (seed.wrapping_mul(17) % 170) as u8,
        70 + (seed.wrapping_mul(31) % 160) as u8,
        90 + (seed.wrapping_mul(13) % 140) as u8,
        255,
    ]
}
fn model(root: &Path, seed: u64) -> Result<(), String> {
    let doc = serde_json::json!({"asset":{"version":"2.0","generator":"UBE original churn quad"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"scale":[0.8+(seed%7) as f32*0.02,1.,1.]}],"meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2},"indices":3,"material":0}]}],"materials":[{"pbrMetallicRoughness":{"baseColorFactor":[1.,1.,1.,1.],"baseColorTexture":{"index":0}}}],"images":[{"uri":"shared.png"}],"textures":[{"source":0}],"buffers":[{"uri":"mesh.bin","byteLength":140}],"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":48},{"buffer":0,"byteOffset":96,"byteLength":32},{"buffer":0,"byteOffset":128,"byteLength":12}],"accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[-0.4,-0.4,0],"max":[0.4,0.4,0]},{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":4,"type":"VEC2"},{"bufferView":3,"componentType":5123,"count":6,"type":"SCALAR"}]});
    fs::write(root.join("model.gltf"), serde_json::to_vec(&doc).unwrap()).map_err(|e| e.to_string())
}
fn fixture(root: &Path) -> Result<(), String> {
    fs::create_dir(root).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    for v in [
        [-0.4f32, -0.4, 0.],
        [0.4, -0.4, 0.],
        [0.4, 0.4, 0.],
        [-0.4, 0.4, 0.],
        [0., 0., 1.],
        [0., 0., 1.],
        [0., 0., 1.],
        [0., 0., 1.],
    ] {
        for f in v {
            bytes.extend(f.to_le_bytes());
        }
    }
    for v in [[0f32, 1.], [1., 1.], [1., 0.], [0., 0.]] {
        for f in v {
            bytes.extend(f.to_le_bytes());
        }
    }
    for i in [0u16, 1, 2, 0, 2, 3] {
        bytes.extend(i.to_le_bytes());
    }
    fs::write(root.join("mesh.bin"), bytes).map_err(|e| e.to_string())?;
    png(root, "shared.png", color(0))?;
    for i in 0..8 {
        png(root, &format!("cancel{i}.png"), [5, 9, 13, 255])?;
    }
    model(root, 0)?;
    fs::write(root.join("surface.material.json"),br#"{"version":1,"base_color_factor":[1,1,1,1],"base_color_texture":{"asset":{"path":"shared.png"}}}"#).map_err(|e|e.to_string())?;
    let samples = 1024u32;
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + samples * 4).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(48000u32.to_le_bytes());
    wav.extend(192000u32.to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((samples * 4).to_le_bytes());
    for i in 0..samples {
        let s = ((i as f32 * 0.13).sin() * 5000.) as i16;
        wav.extend(s.to_le_bytes());
        wav.extend(s.to_le_bytes());
    }
    fs::write(root.join("clip.wav"), wav).map_err(|e| e.to_string())?;
    let root = AssetRoot::discover(Some(root)).map_err(|e| e.to_string())?;
    engine_assets::create_metadata(&root, &[]).map_err(|e| e.to_string())?;
    Ok(())
}
#[derive(Default)]
struct Counters {
    cycles: u64,
    partial: u64,
    reused: u64,
    failed_reloads: u64,
    watched: u64,
    cancelled: u64,
    cpu_peak: usize,
    gpu_peak: usize,
}
fn commit(
    assets: &mut RuntimeAssets,
    host: &mut HeadlessAssetHost,
    c: &mut Counters,
    bytes: usize,
) -> Result<(), String> {
    assets.server.commit(
        CommitBudget {
            bytes,
            time: Duration::from_millis(3),
        },
        &mut RuntimeUploader { renderer: host },
    );
    let s = assets.server.stats();
    c.reused += s.reused_bytes_this_frame as u64;
    c.cpu_peak = c.cpu_peak.max(s.cpu_bytes + s.queued_cpu_bytes);
    c.gpu_peak = c.gpu_peak.max(s.gpu_bytes);
    if s.uploaded_bytes_this_frame > 0 && s.pending + s.reload_pending > 0 {
        c.partial += 1;
    }
    if s.cpu_bytes + s.queued_cpu_bytes > 8 * 1024 * 1024
        || s.gpu_bytes > 8 * 1024 * 1024
        || s.cached_bytes > 64 * 1024
    {
        return Err("generated workload exceeded configured residency envelope".into());
    }
    Ok(())
}
fn wait(
    assets: &mut RuntimeAssets,
    host: &mut HeadlessAssetHost,
    c: &mut Counters,
    mut ready: impl FnMut(&RuntimeAssets) -> bool,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        commit(assets, host, c, 2048)?;
        if ready(assets) {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!(
                "churn transition timeout: {:?}",
                assets.server.stats()
            ));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn ready<T>(assets: &RuntimeAssets, h: &Handle<T>) -> bool {
    assets.server.state(h) == Some(AssetState::Ready)
}
fn has_color(
    assets: &RuntimeAssets,
    m: &Handle<StaticModel>,
    t: &Handle<TextureAsset>,
    s: &Handle<MaterialAsset>,
    color: [u8; 4],
) -> bool {
    assets
        .server
        .with_ready(m, |a| {
            a.meshes[0]
                .material
                .base_color_texture
                .as_ref()
                .unwrap()
                .image
                .rgba8[..4]
                == color
        })
        .unwrap_or(false)
        && assets
            .server
            .with_ready(t, |a| a.image.rgba8[..4] == color)
            .unwrap_or(false)
        && assets
            .server
            .with_ready(s, |a| {
                a.material.base_color_texture.as_ref().unwrap().image.rgba8[..4] == color
            })
            .unwrap_or(false)
}
fn snapshot(
    assets: &RuntimeAssets,
    host: &mut HeadlessAssetHost,
    scene: &Scene,
    entities: [Entity; 2],
) -> Result<GpuSnapshot, String> {
    let items = entities.map(|e| RenderItem {
        model_index: assets.live.index(e, &assets.server, 0),
        material_override: assets
            .live
            .material_handle(e)
            .and_then(|h| host.material_binding(h.key())),
        pose: None,
        transform: scene.world_matrix(e).unwrap(),
    });
    host.snapshot(&items)
}
fn pixels(s: &GpuSnapshot, color: [u8; 4]) -> Result<(), String> {
    let light = 0.25 + 0.75 * (0.6f64 / (0.4f64 * 0.4 + 0.8 * 0.8 + 0.6 * 0.6).sqrt());
    let expected = color.map(|c| {
        let s = f64::from(c) / 255.;
        let linear = if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        };
        (linear * light * 255.).round() as u8
    });
    if s.left[..3]
        .iter()
        .zip(&expected)
        .any(|(a, b)| a.abs_diff(*b) > 2)
        || s.right[..3]
            .iter()
            .zip(&expected)
            .any(|(a, b)| a.abs_diff(*b) > 2)
    {
        return Err(format!(
            "GPU pixels differ from independent sRGB/lighting expectation: {s:?}, expected {expected:?}"
        ));
    }
    Ok(())
}
fn cycle(
    assets: &mut RuntimeAssets,
    host: &mut HeadlessAssetHost,
    scene: &mut Scene,
    root: &Path,
    c: &mut Counters,
) -> Result<u64, String> {
    let seed = c.cycles * 2;
    png(root, "shared.png", color(seed))?;
    model(root, seed)?;
    let left = scene.spawn(Transform::default().with_translation([-0.5, 0., 0.]));
    let right = scene.spawn(Transform::default().with_translation([0.5, 0., 0.]));
    for e in [left, right] {
        scene.set_model(
            e,
            Some(ModelReference::new("model.gltf").map_err(|e| e.to_string())?),
        );
        scene
            .try_set_material(
                e,
                Some(MaterialReference::new("surface.material.json").map_err(|e| e.to_string())?),
            )
            .map_err(|e| e.to_string())?;
    }
    assets.live.sync(scene, &mut assets.server);
    let m = assets
        .live
        .entry_handle(left)
        .ok_or("missing scene model lease")?;
    let alias = assets.live.entry_handle(right).unwrap();
    let mat = assets.live.material_handle(left).unwrap().clone();
    let tex = assets.server.load::<TextureAsset>("shared.png");
    let audio = assets.server.load::<engine_audio::AudioClip>("clip.wav");
    let key = m.key();
    if key != alias.key() {
        return Err("scene aliases did not share the asset key".into());
    }
    wait(assets, host, c, |a| {
        ready(a, &m) && ready(a, &mat) && ready(a, &tex) && ready(a, &audio)
    })?;
    let old = snapshot(assets, host, scene, [left, right])?;
    pixels(&old, color(seed))?;
    for h in [&m, &alias] {
        assets.server.reload(h).map_err(|e| e.to_string())?;
    }
    assets.server.reload(&mat).map_err(|e| e.to_string())?;
    assets.server.reload(&tex).map_err(|e| e.to_string())?;
    wait(assets, host, c, |a| a.server.stats().reload_pending == 0)?;
    if snapshot(assets, host, scene, [left, right])? != old {
        return Err("identical reload changed pixels".into());
    }
    fs::write(root.join("shared.png"), b"invalid png").map_err(|e| e.to_string())?;
    assets.server.reload(&m).map_err(|e| e.to_string())?;
    assets.server.reload(&mat).map_err(|e| e.to_string())?;
    assets.server.reload(&tex).map_err(|e| e.to_string())?;
    wait(assets, host, c, |a| {
        matches!(a.server.reload_state(&m), Some(ReloadState::Failed(_)))
            && matches!(a.server.reload_state(&mat), Some(ReloadState::Failed(_)))
            && matches!(a.server.reload_state(&tex), Some(ReloadState::Failed(_)))
    })?;
    if !ready(assets, &m) || snapshot(assets, host, scene, [left, right])? != old {
        return Err("failed reload lost the working resident".into());
    }
    c.failed_reloads += 3;
    png(root, "shared.png", color(seed + 1))?;
    model(root, seed + 1)?;
    let watched = c.cycles.is_multiple_of(3);
    if !watched {
        assets.server.reload(&m).map_err(|e| e.to_string())?;
        assets.server.reload(&mat).map_err(|e| e.to_string())?;
        assets.server.reload(&tex).map_err(|e| e.to_string())?;
    }
    wait(assets, host, c, |a| {
        has_color(a, &m, &tex, &mat, color(seed + 1))
    })?;
    let new = snapshot(assets, host, scene, [left, right])?;
    pixels(&new, color(seed + 1))?;
    if new.checksum == old.checksum || m.key() != key || alias.key() != key {
        return Err("replacement failed framebuffer/stable-key checks".into());
    }
    if watched {
        c.watched += 1;
    }
    let weak = assets
        .server
        .with_ready(&tex, |a| Arc::downgrade(&a.image))
        .unwrap();
    let mut cancel = (0..8)
        .map(|i| assets.server.load::<TextureAsset>(format!("cancel{i}.png")))
        .collect::<Vec<_>>();
    let end = Instant::now() + Duration::from_secs(10);
    while !cancel.iter().any(|h| host.has_upload(h.key())) {
        commit(assets, host, c, 16)?;
        if Instant::now() > end {
            return Err("partial cancellation setup timed out".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let partial = cancel
        .iter()
        .position(|h| host.has_upload(h.key()))
        .unwrap();
    let keep_index = (partial + 1) % cancel.len();
    let keep = cancel.swap_remove(keep_index);
    drop(cancel);
    wait(assets, host, c, |a| ready(a, &keep))?;
    drop(keep);
    c.cancelled += 7;
    for e in [left, right] {
        scene.despawn(e);
    }
    assets.live.sync(scene, &mut assets.server);
    drop((m, alias, mat, tex, audio));
    assets.clear(&mut RuntimeUploader { renderer: host });
    wait(assets, host, c, |a| {
        let s = a.server.stats();
        s.outstanding_jobs == 0 && s.queued_cpu_bytes == 0 && s.decoding_jobs == 0
    })?;
    host.wait()?;
    let s = assets.server.stats();
    let g = host.stats(key.server_id());
    if s.live
        + s.cached
        + s.pending
        + s.ready
        + s.failed
        + s.reload_pending
        + s.cpu_bytes
        + s.gpu_bytes
        != 0
        || g.managed_models
            + g.managed_materials
            + g.managed_textures
            + g.uploads
            + g.logical_gpu_bytes
            != 0
        || g.total_models != 1
        || weak.upgrade().is_some()
    {
        return Err(format!("quiescent resource leak: {s:?}, {g:?}"));
    }
    if g.pool_keys.iter().any(|&n| n > 16384)
        || g.pool_capacities.iter().any(|&n| n > 32768)
        || g.statistics_entries > 256
    {
        return Err("GPU cache metadata exceeded fixed bounds".into());
    }
    c.cycles += 1;
    Ok(key.server_id())
}
fn slope(samples: &[[u64; 8]]) -> f64 {
    if samples.len() < 2 {
        return 0.;
    }
    let n = samples.len() as f64;
    let mx = samples.iter().map(|s| s[0] as f64 / 1000.).sum::<f64>() / n;
    let my = samples.iter().map(|s| s[2] as f64).sum::<f64>() / n;
    let den = samples
        .iter()
        .map(|s| (s[0] as f64 / 1000. - mx).powi(2))
        .sum::<f64>();
    if den == 0. {
        0.
    } else {
        samples
            .iter()
            .map(|s| (s[0] as f64 / 1000. - mx) * (s[2] as f64 - my))
            .sum::<f64>()
            / den
    }
}
pub fn run_resource_churn(config: ResourceChurnConfig) -> Result<serde_json::Value, String> {
    if !(1..=3600).contains(&config.seconds) || config.warmup_seconds > 60 || config.root.exists() {
        return Err(
            "churn needs 1..3600 measured seconds, at most60 warmup, and a fresh output root"
                .into(),
        );
    }
    memory()?;
    if let Some(parent) = config.root.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::create_dir(&config.root).map_err(|e| e.to_string())?;
    let source = config.root.join("sources");
    fixture(&source)?;
    let cache = config.root.join("cache");
    let root = AssetRoot::discover(Some(&source)).map_err(|e| e.to_string())?;
    let registry = AssetRegistry::scan(&root).map_err(|e| e.to_string())?;
    let mut assets = RuntimeAssets::new(
        root,
        registry,
        AssetServerConfig {
            development_cook_cache: Some(cache.clone()),
            development_watch: Some(Default::default()),
            development_cook_policy: CookCachePolicy {
                max_bytes: 128 * 1024,
                max_entries: 8,
                max_idle_age: None,
            },
            cache_bytes: 64 * 1024,
            cache_entries: 8,
            max_pending: 16,
            max_decoded_bytes: 256 * 1024,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    let mut host = HeadlessAssetHost::new()?;
    let base_live = host.stats(0).pool_live;
    let mut scene = Scene::new();
    let mut c = Counters::default();
    let warm = Instant::now();
    let mut warm_private = memory()?.private;
    while warm.elapsed() < Duration::from_secs(config.warmup_seconds) {
        cycle(&mut assets, &mut host, &mut scene, &source, &mut c)?;
        warm_private = warm_private.max(memory()?.private);
    }
    let initial_cycles = c.cycles;
    let start = Instant::now();
    let mut next_sample = Duration::ZERO;
    let mut next_heartbeat = Duration::ZERO;
    let mut samples = Vec::with_capacity(config.seconds as usize + 4);
    let mut max_objects = 0;
    let mut max_disk = 0;
    while start.elapsed() < Duration::from_secs(config.seconds) {
        let server = cycle(&mut assets, &mut host, &mut scene, &source, &mut c)?;
        let g = host.stats(server);
        if g.pool_live != base_live {
            return Err(format!(
                "live GPU owners {:?} did not return to baseline {base_live:?}",
                g.pool_live
            ));
        }
        let mut bytes = 0;
        let mut objects = 0;
        for entry in fs::read_dir(&cache).map_err(|e| e.to_string())? {
            let e = entry.map_err(|e| e.to_string())?;
            if e.path().extension().is_some_and(|x| x == "ubec") {
                bytes += e.metadata().map_err(|e| e.to_string())?.len();
                objects += 1;
            }
        }
        if bytes > 128 * 1024 || objects > 8 {
            return Err("on-disk cook quota exceeded".into());
        }
        max_disk = max_disk.max(bytes);
        max_objects = max_objects.max(objects);
        let elapsed = start.elapsed();
        if elapsed >= next_sample {
            let m = memory()?;
            samples.push([
                elapsed.as_millis() as u64,
                c.cycles,
                m.private as u64,
                m.working as u64,
                g.pool_keys[0] as u64,
                g.pool_keys[1] as u64,
                g.pool_keys[2] as u64,
                bytes,
            ]);
            next_sample = elapsed + Duration::from_secs(1);
        }
        if elapsed >= next_heartbeat {
            let m = memory()?;
            println!(
                "CHURN_HEARTBEAT elapsed_s={:.1} cycles={} private={} working={} quiescent_cpu_gpu=0 cache_objects={objects}",
                elapsed.as_secs_f64(),
                c.cycles - initial_cycles,
                m.private,
                m.working
            );
            next_heartbeat = elapsed + Duration::from_secs(5);
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let stats = assets.server.stats();
    let late = samples
        .iter()
        .filter(|s| s[0] >= config.seconds.saturating_sub(180) * 1000)
        .copied()
        .collect::<Vec<_>>();
    let trend = slope(&late);
    let peak = samples.iter().map(|s| s[2]).max().unwrap_or(0);
    let tail_range =
        late.iter().map(|s| s[2]).max().unwrap_or(0) - late.iter().map(|s| s[2]).min().unwrap_or(0);
    let physical_plateau = peak <= warm_private as u64 + 128 * 1024 * 1024
        && tail_range <= 32 * 1024 * 1024
        // A short smoke run cannot establish a late 180-second slope.
        && (config.seconds < 180 || trend <= 64. * 1024.);
    if c.cycles - initial_cycles < 1
        || c.reused == 0
        || stats.cooking.hits == 0
        || stats.cooking.cache_evictions == 0
        || c.watched == 0
        || c.partial == 0
    {
        return Err("churn did not exercise required transitions".into());
    }
    Ok(
        serde_json::json!({"passed":physical_plateau,"physical_trend_evaluated":config.seconds>=180,"measured_seconds":elapsed,"requested_seconds":config.seconds,"warmup_seconds":config.warmup_seconds,"ten_minute_run":config.seconds>=600&&elapsed>=600.,"measured_cycles":c.cycles-initial_cycles,"total_cycles":c.cycles,"failed_reload_preservations":c.failed_reloads,"watched_recoveries":c.watched,"cancelled_leases":c.cancelled,"partial_commits":c.partial,"reused_payload_bytes":c.reused,"cpu_peak_bytes":c.cpu_peak,"gpu_peak_bytes":c.gpu_peak,"final_cpu_gpu_bytes":[0,0],"cache_hits":stats.cooking.hits,"cache_builds":stats.cooking.builds,"cache_evictions":stats.cooking.cache_evictions,"max_cache_objects":max_objects,"max_cache_bytes":max_disk,"warm_private_peak":warm_private,"private_peak":peak,"late_private_range":tail_range,"late_private_slope_bytes_per_second":trend,"physical_plateau":physical_plateau,"samples_columns":["elapsed_ms","cycles","private_commit","working_set","gpu_image_keys","gpu_material_keys","gpu_token_keys","cook_bytes"],"samples":samples,"private_memory_definition":"Windows PROCESS_MEMORY_COUNTERS_EX.PrivateUsage, not resident RAM","physical_guards":"warm+128MiB peak, last180s range32MiB and slope64KiB/s; workload/driver-specific observation","window_created":false,"output_device_opened":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_memory_trend_distinguishes_flat_and_linear_growth() {
        let flat = (0..100)
            .map(|i| [i * 1000, i, 1024, 0, 0, 0, 0, 0])
            .collect::<Vec<_>>();
        assert_eq!(slope(&flat), 0.);
        let rising = (0..100)
            .map(|i| [i * 1000, i, 1024 + i * 131072, 0, 0, 0, 0, 0])
            .collect::<Vec<_>>();
        assert!(slope(&rising) > 128. * 1024. - 1.);
    }
}
