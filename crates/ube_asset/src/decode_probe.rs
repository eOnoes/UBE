//! Headless diagnostic: exercises actual worker decode and CPU-only acknowledgements.
//! It neither creates a graphics device nor measures GPU upload performance.
use engine_assets::{
    AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState,
    AssetUploader, CommitBudget, ResidentAsset, StaticModel, UploadAllowance, UploadStep,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};
#[derive(Default)]
struct CpuSink {
    progress: HashMap<AssetKey, usize>,
    released: usize,
}
impl AssetUploader for CpuSink {
    fn step(
        &mut self,
        key: AssetKey,
        payload: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        if payload.downcast_ref::<StaticModel>().is_none() {
            return Err("probe expected a StaticModel".into());
        }
        let done = self.progress.entry(key).or_default();
        let bytes = (payload.upload_bytes - *done).min(a.bytes);
        *done += bytes;
        Ok(UploadStep {
            reused_bytes: 0,
            pending_gpu_bytes: 0,
            bytes,
            ready: (*done == payload.upload_bytes).then_some(ResidentAsset {
                token: 1,
                gpu_bytes: 0,
            }),
        })
    }
    fn discard(&mut self, key: AssetKey, _: Option<ResidentAsset>) {
        if self.progress.remove(&key).is_some() {
            self.released += 1;
        }
    }
}
pub fn run(args: impl Iterator<Item = String>) -> Result<(), Box<dyn std::error::Error>> {
    let mut args = args;
    let mut root = None;
    let mut path = None;
    let mut bytes = 4096usize;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                if root.is_some() {
                    return Err("duplicate --root".into());
                }
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ));
            }
            "--upload-bytes" => {
                bytes = args
                    .next()
                    .ok_or("--upload-bytes needs a positive integer")?
                    .parse()?;
                if bytes == 0 {
                    return Err("--upload-bytes must be positive".into());
                }
            }
            _ if arg.starts_with('-') => {
                return Err(format!("unknown decode-probe option {arg}").into());
            }
            _ => {
                if path.replace(arg).is_some() {
                    return Err("decode-probe accepts exactly one model".into());
                }
            }
        }
    }
    let path = path.ok_or("decode-probe needs a model virtual path")?;
    let root = AssetRoot::discover(root.as_deref())?;
    let registry = AssetRegistry::scan_legacy(&root)?;
    let mut server = AssetServer::new(
        root,
        registry,
        AssetServerConfig {
            cache_bytes: 0,
            ..Default::default()
        },
    )?;
    let handle = server.load::<StaticModel>(path.clone());
    let alias = server.load::<StaticModel>(path);
    let shared = handle == alias;
    let initial = format!("{:?}", server.state(&handle));
    let main = thread::current().id();
    let mut sink = CpuSink::default();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut frames = 0;
    let mut max_bytes = 0;
    let mut total = 0;
    while server.state(&handle) == Some(AssetState::Pending) {
        if Instant::now() > deadline {
            return Err("decode-probe timed out after 30 seconds".into());
        }
        let report = server.commit(
            CommitBudget {
                bytes,
                time: Duration::from_millis(2),
            },
            &mut sink,
        );
        assert!(report.uploaded_bytes <= bytes);
        max_bytes = max_bytes.max(report.uploaded_bytes);
        total += report.uploaded_bytes;
        frames += 1;
        thread::sleep(Duration::from_millis(1));
    }
    let failure = match server.state(&handle) {
        Some(AssetState::Failed(error)) => Some(error.to_string()),
        _ => None,
    };
    let worker = server.decode_thread(&handle);
    let cpu = server.stats().cpu_bytes;
    let mesh_count = server.with_ready(&handle, |model| model.meshes.len());
    let terminal = format!("{:?}", server.state(&handle));
    drop(alias);
    drop(handle);
    server.commit(Default::default(), &mut sink);
    let after = server.stats();
    println!(
        "{}",
        serde_json::to_string_pretty(
            &serde_json::json!({"mode":"CPU-only diagnostic; no graphics device or GPU upload","initial_state":initial,"terminal_state":terminal,"request_alias_shared":shared,"decoded_on_worker":worker.is_some_and(|id|id!=main),"decode_thread":format!("{worker:?}"),"main_thread":format!("{main:?}"),"workers":2,"mesh_count":mesh_count,"retained_cpu_before_drop":cpu,"retained_cpu_after_drop":after.cpu_bytes,"retained_gpu_bytes":after.gpu_bytes,"ready_after_drop":after.ready,"failed_after_drop":after.failed,"byte_allowance_per_commit":bytes,"maximum_accounted_bytes_per_commit":max_bytes,"total_accounted_bytes":total,"commit_frames":frames,"cpu_sink_releases":sink.released,"failure":failure})
        )?
    );
    server.clear(&mut sink);
    if let Some(error) = failure {
        return Err(error.into());
    }
    Ok(())
}
