//! Test-only barrier after genuine native construction and before result delivery.
use std::sync::{Arc, Condvar, Mutex};
#[derive(Default)]
struct State {
    entered: bool,
    released: bool,
    success: bool,
}
#[derive(Clone, Default)]
pub(super) struct Hold(Arc<(Mutex<State>, Condvar)>);
pub(crate) struct CompletionGate(Hold);
impl Hold {
    pub(super) fn wait(&self, success: bool) {
        let mut state = self.0.0.lock().unwrap();
        state.entered = true;
        state.success = success;
        self.0.1.notify_all();
        while !state.released {
            state = self.0.1.wait(state).unwrap();
        }
    }
}
pub(super) fn create() -> (CompletionGate, Hold) {
    let hold = Hold::default();
    (CompletionGate(hold.clone()), hold)
}
impl CompletionGate {
    pub(crate) fn ready(&self) -> Option<bool> {
        let state = self.0.0.0.lock().unwrap();
        state.entered.then_some(state.success)
    }
    pub(crate) fn release(&self) {
        let mut state = self.0.0.0.lock().unwrap_or_else(|error| error.into_inner());
        state.released = true;
        self.0.0.1.notify_all();
    }
}
impl Drop for CompletionGate {
    fn drop(&mut self) {
        self.release();
    }
}
