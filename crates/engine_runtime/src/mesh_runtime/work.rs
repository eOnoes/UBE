//! One owner-scoped CPU worker; bounded admission, weak canceled tickets, joined
//! shutdown. No graphics object or scene reference crosses this boundary.
use super::*;
#[cfg(all(
    test,
    feature = "asset-tools",
    feature = "resource-churn",
    feature = "playtest-headless"
))]
mod completion_gate;
#[cfg(all(
    test,
    feature = "asset-tools",
    feature = "resource-churn",
    feature = "playtest-headless"
))]
pub(crate) use completion_gate::CompletionGate;
use engine_assets::AssetReadSnapshot;
use engine_scene::BodyKind;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Weak,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle, ThreadId},
};
#[cfg(all(test, feature = "asset-tools"))]
type TestGate = Arc<(Mutex<(bool, bool)>, std::sync::Condvar)>;
pub(super) enum Input {
    Model(
        AssetReadSnapshot<StaticModel>,
        MeshColliderSelection,
        MeshPreparationBudget,
    ),
    Prepared(Arc<PreparedMeshCollider>),
    #[cfg(all(test, feature = "asset-tools"))]
    Blocked(TestGate, Arc<PreparedMeshCollider>),
}
pub(super) struct Completed {
    pub source: Arc<PreparedMeshCollider>,
    pub warm: Arc<engine_physics::PreparedMeshGeometry>,
    pub worker: ThreadId,
}
struct State {
    result: Mutex<Option<Result<Completed, String>>>,
    admitted: Arc<AtomicUsize>,
}
impl Drop for State {
    fn drop(&mut self) {
        self.admitted.fetch_sub(1, Ordering::AcqRel);
    }
}
#[derive(Clone)]
pub(super) struct Ticket(Arc<State>);
impl Ticket {
    pub fn ready(&self) -> bool {
        self.0.result.lock().map_or(true, |result| result.is_some())
    }
    pub fn take(&self) -> Option<Result<Completed, String>> {
        match self.0.result.lock() {
            Ok(mut result) => result.take(),
            Err(_) => Some(Err("mesh preparation result is unavailable".into())),
        }
    }
}
struct Job {
    input: Input,
    world: [[f32; 4]; 4],
    body: BodyKind,
    target: Weak<State>,
}
#[derive(Default)]
pub(crate) struct MeshWork {
    // Test-only scheduling: finish real worker IO/native construction before
    // returning the ticket, forcing delivery between owner entity visits.
    #[cfg(all(test, feature = "asset-tools"))]
    finish_before_submit_returns: bool,
    sender: Option<SyncSender<Job>>,
    worker: Option<JoinHandle<()>>,
    admitted: Arc<AtomicUsize>,
    #[cfg(all(
        test,
        feature = "asset-tools",
        feature = "resource-churn",
        feature = "playtest-headless"
    ))]
    completion_gate: Option<completion_gate::Hold>,
}
impl MeshWork {
    #[cfg(all(
        test,
        feature = "asset-tools",
        feature = "resource-churn",
        feature = "playtest-headless"
    ))]
    pub(crate) fn pause_completion(&mut self) -> CompletionGate {
        assert!(
            self.worker.is_none(),
            "install native gate before first work"
        );
        let (gate, hold) = completion_gate::create();
        self.completion_gate = Some(hold);
        gate
    }
    pub(super) fn submit(
        &mut self,
        input: Input,
        world: [[f32; 4]; 4],
        body: BodyKind,
    ) -> Result<Option<Ticket>, String> {
        if self.admitted.load(Ordering::Acquire) >= 8 {
            return Ok(None);
        }
        if self.sender.is_none() {
            let (sender, receiver) = mpsc::sync_channel::<Job>(8);
            #[cfg(all(
                test,
                feature = "asset-tools",
                feature = "resource-churn",
                feature = "playtest-headless"
            ))]
            let completion_gate = self.completion_gate.clone();
            let worker = thread::Builder::new()
                .name("ube-mesh-prepare".into())
                .spawn(move || {
                    while let Ok(job) = receiver.recv() {
                        if job.target.strong_count() == 0 {
                            continue;
                        }
                        let result = catch_unwind(AssertUnwindSafe(|| {
                            let source = match job.input {
                                Input::Model(model, selection, budget) => Arc::new(
                                    PreparedMeshCollider::from_model_with_budget(
                                        &model, &selection, budget,
                                    )
                                    .map_err(|e| e.to_string())?,
                                ),
                                Input::Prepared(source) => source,
                                #[cfg(all(test, feature = "asset-tools"))]
                                Input::Blocked(gate, source) => {
                                    let mut state = gate.0.lock().unwrap();
                                    state.0 = true;
                                    gate.1.notify_all();
                                    while !state.1 {
                                        state = gate.1.wait(state).unwrap();
                                    }
                                    source
                                }
                            };
                            let warm = Arc::new(
                                source
                                    .prepare(job.world, job.body)
                                    .map_err(|e| e.to_string())?,
                            );
                            Ok(Completed {
                                source,
                                warm,
                                worker: thread::current().id(),
                            })
                        }))
                        .unwrap_or_else(|_| Err("mesh preparation worker panicked".into()));
                        #[cfg(all(
                            test,
                            feature = "asset-tools",
                            feature = "resource-churn",
                            feature = "playtest-headless"
                        ))]
                        if let Some(gate) = &completion_gate {
                            gate.wait(result.is_ok());
                        }
                        if let Some(target) = job.target.upgrade()
                            && let Ok(mut slot) = target.result.lock()
                        {
                            *slot = Some(result);
                        }
                    }
                })
                .map_err(|e| format!("could not start mesh preparation worker: {e}"))?;
            self.sender = Some(sender);
            self.worker = Some(worker);
        }
        self.admitted.fetch_add(1, Ordering::AcqRel);
        let ticket = Ticket(Arc::new(State {
            result: Mutex::new(None),
            admitted: self.admitted.clone(),
        }));
        let job = Job {
            input,
            world,
            body,
            target: Arc::downgrade(&ticket.0),
        };
        match self
            .sender
            .as_ref()
            .expect("initialized mesh worker")
            .try_send(job)
        {
            Ok(()) => {
                #[cfg(all(test, feature = "asset-tools"))]
                if self.finish_before_submit_returns {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    while !ticket.ready() {
                        if std::time::Instant::now() >= deadline {
                            return Err("test worker completion deadline exceeded".into());
                        }
                        thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                Ok(Some(ticket))
            }
            Err(TrySendError::Full(_)) => Ok(None),
            Err(TrySendError::Disconnected(_)) => {
                Err("mesh preparation worker disconnected".into())
            }
        }
    }
    pub(crate) fn shutdown(&mut self) -> Result<(), String> {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| "mesh preparation worker terminated during shutdown")?;
        }
        Ok(())
    }
}
impl Drop for MeshWork {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            tracing::error!(%error);
        }
    }
}

#[cfg(all(test, feature = "asset-tools"))]
mod tests;
