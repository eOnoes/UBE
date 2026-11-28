use super::*;
use std::path::Path;
struct Payload;
struct Backend {
    plan: Result<usize, String>,
    plans: usize,
    steps: usize,
    uploaded: usize,
    over_ack: bool,
    discards: usize,
}
impl AssetUploader for Backend {
    fn transfer_bytes(&mut self, _: AssetKey, _: &AssetPayload) -> Result<usize, String> {
        self.plans += 1;
        self.plan.clone()
    }
    fn supports_reuse(&self) -> bool {
        true
    }
    fn step(
        &mut self,
        _: AssetKey,
        _: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        self.steps += 1;
        let expected = *self.plan.as_ref().unwrap();
        let n = a.bytes.min(expected - self.uploaded);
        self.uploaded += n;
        Ok(UploadStep {
            bytes: n,
            reused_bytes: if self.over_ack { expected + 1 } else { 0 },
            pending_gpu_bytes: self.uploaded,
            ready: (self.uploaded == expected).then_some(ResidentAsset {
                token: 1,
                gpu_bytes: expected,
            }),
        })
    }
    fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {
        self.discards += 1;
    }
}
fn server(nominal: usize) -> AssetServer {
    let root = AssetRoot::discover(Some(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
    ))
    .unwrap();
    let registry = AssetRegistry::scan_legacy(&root).unwrap();
    let mut s = AssetServer::new(
        root,
        registry,
        AssetServerConfig {
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    s.register_loader::<Payload>(move |_| Ok(Decoded::new(Payload, 128, nominal)));
    s
}
fn finish(
    s: &mut AssetServer,
    h: &Handle<Payload>,
    b: &mut Backend,
) -> (usize, usize, usize, usize) {
    let end = Instant::now() + Duration::from_secs(3);
    let mut totals = (0, 0, 0, 0);
    while s.state(h) == Some(AssetState::Pending) {
        assert!(Instant::now() < end);
        let r = s.commit(
            CommitBudget {
                bytes: 4,
                time: Duration::from_millis(100),
            },
            b,
        );
        assert!(r.uploaded_bytes <= 4);
        totals.0 += r.uploaded_bytes;
        totals.1 += r.reused_bytes;
        totals.2 += r.nominal_planned_bytes;
        totals.3 += r.planned_upload_bytes;
        thread::sleep(Duration::from_millis(1));
    }
    totals
}
#[test]
fn explicit_smaller_and_larger_plans_complete_exactly_once_without_fake_reuse() {
    for nominal in [4, 64] {
        let mut s = server(nominal);
        let h = s.load::<Payload>("planned.glb");
        let mut b = Backend {
            plan: Ok(16),
            plans: 0,
            steps: 0,
            uploaded: 0,
            over_ack: false,
            discards: 0,
        };
        assert_eq!(finish(&mut s, &h, &mut b), (16, 0, nominal, 16));
        assert_eq!(s.state(&h), Some(AssetState::Ready));
        assert_eq!((b.plans, b.steps), (1, 4));
        drop(h);
        s.commit(Default::default(), &mut b);
        assert_eq!((s.stats().cpu_bytes, s.stats().gpu_bytes), (0, 0));
        assert_eq!(b.discards, 1);
    }
}
#[test]
fn failed_unbounded_and_over_acknowledged_plans_reject_without_residency() {
    for (plan, over_ack) in [
        (Err("plan refused".into()), false),
        (Ok(usize::MAX), false),
        (Ok(8), true),
    ] {
        let mut s = server(64);
        let h = s.load::<Payload>("bad-plan.glb");
        let mut b = Backend {
            plan,
            plans: 0,
            steps: 0,
            uploaded: 0,
            over_ack,
            discards: 0,
        };
        finish(&mut s, &h, &mut b);
        assert!(matches!(s.state(&h), Some(AssetState::Failed(_))));
        assert_eq!(b.plans, 1);
        assert_eq!(b.steps, usize::from(over_ack));
        assert_eq!(b.discards, 1);
        assert!(s.resident(&h).is_none());
        assert_eq!((s.stats().cpu_bytes, s.stats().gpu_bytes), (0, 0));
    }
}
