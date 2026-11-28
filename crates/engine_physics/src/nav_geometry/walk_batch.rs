//! Bounded parallel evaluation of independent directed links against an immutable snapshot.
use super::*;
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering},
};

const MIN_LINKS_PER_LANE: usize = 64;
// A link checks two endpoint capsules, establishes support, then performs at
// most MAX_WALK_TICKS + WALK_SETTLE_TICKS movement queries.
const MAX_LINK_WORK: u64 = (MAX_WALK_TICKS + WALK_SETTLE_TICKS + 3) as u64;
static HELPERS_IN_USE: AtomicUsize = AtomicUsize::new(0);
static MAX_HELPERS: OnceLock<usize> = OnceLock::new();

struct HelperSlots(usize);
impl HelperSlots {
    fn claim(wanted: usize) -> Self {
        let max = *MAX_HELPERS.get_or_init(|| {
            std::thread::available_parallelism().map_or(0, |n| n.get().saturating_sub(1).min(3))
        });
        let mut used = HELPERS_IN_USE.load(Ordering::Relaxed);
        loop {
            let count = wanted.min(max.saturating_sub(used));
            if count == 0 {
                return Self(0);
            }
            match HELPERS_IN_USE.compare_exchange_weak(
                used,
                used + count,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Self(count),
                Err(now) => used = now,
            }
        }
    }
}
impl Drop for HelperSlots {
    fn drop(&mut self) {
        HELPERS_IN_USE.fetch_sub(self.0, Ordering::Relaxed);
    }
}

impl NavQueryWorld {
    pub const MAX_WALK_BATCH: usize = 1024;

    /// Resolve up to 1024 links in input order using the ordinary fixed-step controller.
    /// The caller's work limit and cancellation token cover the entire batch.
    pub fn walk_connections(
        &self,
        links: &[([f32; 3], [f32; 3])],
        config: CharacterConfig,
        margin: f32,
        budget: &mut NavWorkBudget,
    ) -> Result<Vec<bool>, NavGeometryError> {
        if links.len() > Self::MAX_WALK_BATCH {
            return Err(NavGeometryError::Limit("walking batch size"));
        }
        let evaluate = |slice: &[([f32; 3], [f32; 3])], local: &mut NavWorkBudget| {
            slice
                .iter()
                .map(|&(start, end)| self.walk_connection(start, end, config, margin, local))
                .collect::<Result<Vec<_>, _>>()
        };
        // Near the budget limit preserve exact serial exhaustion even when
        // links take very different numbers of movement steps.
        if budget.limit - budget.stats.used < links.len() as u64 * MAX_LINK_WORK {
            return evaluate(links, budget);
        }
        let slots = HelperSlots::claim((links.len() / MIN_LINKS_PER_LANE).saturating_sub(1));
        if slots.0 == 0 {
            return evaluate(links, budget);
        }
        let width = links.len().div_ceil(slots.0 + 1);
        let run = |slice: &[([f32; 3], [f32; 3])]| {
            let mut local = NavWorkBudget {
                limit: slice.len() as u64 * MAX_LINK_WORK,
                stats: NavWorkStats::default(),
                cancellation: budget.cancellation.clone(),
            };
            let result = evaluate(slice, &mut local);
            (result, local.stats)
        };
        let parts = std::thread::scope(|scope| {
            let mut chunks = links.chunks(width);
            let first = chunks.next().expect("parallel batch has work");
            let helpers: Vec<_> = chunks
                .map(|chunk| {
                    let task = &run;
                    (
                        chunk,
                        std::thread::Builder::new()
                            .spawn_scoped(scope, move || task(chunk))
                            .ok(),
                    )
                })
                .collect();
            let mut parts = vec![run(first)];
            for (chunk, helper) in helpers {
                parts.push(match helper {
                    Some(worker) => worker
                        .join()
                        .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                    None => run(chunk),
                });
            }
            parts
        });
        let mut answers = Ok(Vec::with_capacity(links.len()));
        for (result, stats) in parts {
            budget.stats.used += stats.used;
            budget.stats.collider_visits += stats.collider_visits;
            budget.stats.shape_queries += stats.shape_queries;
            budget.stats.triangle_samples += stats.triangle_samples;
            budget.stats.surface_comparisons += stats.surface_comparisons;
            budget.stats.client_operations += stats.client_operations;
            answers = answers.and_then(|mut accepted| {
                accepted.extend(result?);
                Ok(accepted)
            });
        }
        answers
    }
}
