//! Immutable CPU revision leases for bounded worker reads, without model clones.
use super::*;
use std::ops::Deref;

pub(super) struct ReadPin {
    pub(super) payload: Arc<AssetPayload>,
}

/// A retained ready CPU revision, safe to read on a worker. This contains no GPU
/// handle. Reload may publish a newer revision while this revision remains valid.
/// Its declared CPU bytes remain counted even after replacement or server clear.
pub struct AssetReadSnapshot<T> {
    pin: Arc<ReadPin>,
    lease: Handle<T>,
}
impl<T> Clone for AssetReadSnapshot<T> {
    fn clone(&self) -> Self {
        Self {
            pin: self.pin.clone(),
            lease: self.lease.clone(),
        }
    }
}
impl<T: Send + Sync + 'static> Deref for AssetReadSnapshot<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.pin
            .payload
            .downcast_ref()
            .expect("typed read snapshot was validated at admission")
    }
}
impl<T> AssetReadSnapshot<T> {
    pub fn key(&self) -> AssetKey {
        self.lease.key()
    }
    pub fn same_revision(&self, other: &Self) -> bool {
        self.key() == other.key() && Arc::ptr_eq(&self.pin.payload, &other.pin.payload)
    }
    pub fn declared_cpu_bytes(&self) -> usize {
        self.pin.payload.cpu_bytes
    }
}
impl AssetServer {
    pub(super) fn read_snapshot_pins(&self) -> Vec<Arc<ReadPin>> {
        let mut pins = self.cpu_snapshots.borrow_mut();
        // A worker may drop its last snapshot between owner-thread stats calls.
        // Recompute while any registry record exists, including its final prune.
        if !pins.is_empty() {
            self.cpu_bytes_cache.set(None);
        }
        pins.retain(|pin| pin.strong_count() != 0);
        pins.iter().filter_map(Weak::upgrade).collect()
    }
    /// Clone immutable revision ownership, never the decoded model buffers.
    /// None means not Ready. Distinct pinned revisions share a bounded declared
    /// byte budget (max_decoded_bytes) and at most4096 revision records. Clones
    /// and repeated requests for the same payload do not spend this budget again.
    pub fn ready_snapshot<T: Send + Sync + 'static>(
        &self,
        handle: &Handle<T>,
    ) -> Result<Option<AssetReadSnapshot<T>>, String> {
        let Some(entry) = self.entries.get(&handle.key()) else {
            return Ok(None);
        };
        if entry.state != AssetState::Ready {
            return Ok(None);
        }
        let Some(payload) = entry
            .payload
            .as_ref()
            .filter(|p| p.downcast_ref::<T>().is_some())
        else {
            return Ok(None);
        };
        let pins = self.read_snapshot_pins();
        let pin = if let Some(pin) = pins.iter().find(|p| Arc::ptr_eq(&p.payload, payload)) {
            pin.clone()
        } else {
            let used = pins
                .iter()
                .fold(0usize, |n, p| n.saturating_add(p.payload.cpu_bytes));
            if pins.len() >= 4096
                || payload.cpu_bytes > self.config.max_decoded_bytes.saturating_sub(used)
            {
                return Err("ready CPU snapshot retained-revision budget exceeded".into());
            }
            let pin = Arc::new(ReadPin {
                payload: payload.clone(),
            });
            self.cpu_snapshots.borrow_mut().push(Arc::downgrade(&pin));
            pin
        };
        Ok(Some(AssetReadSnapshot {
            pin,
            lease: handle.clone(),
        }))
    }
}
pub(super) fn account(
    payload: &AssetPayload,
    bytes: &mut usize,
    shared: &mut HashMap<(TypeId, usize), usize>,
) {
    let referenced = payload.shared_cpu.iter().map(|a| a.bytes).sum::<usize>();
    *bytes = bytes.saturating_add(payload.cpu_bytes.saturating_sub(referenced));
    for a in &payload.shared_cpu {
        shared
            .entry((a.ty, a.pointer))
            .and_modify(|b| *b = (*b).max(a.bytes))
            .or_insert(a.bytes);
    }
}

#[cfg(test)]
mod tests;
