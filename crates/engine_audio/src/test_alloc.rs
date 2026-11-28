// Test-binary-only allocation probe shared by native callback and runtime owner diagnostics.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};
#[derive(Clone, Copy, Default)]
pub(crate) struct Counts {
    pub(crate) allocations: u64,
    pub(crate) bytes: u64,
    pub(crate) reallocations: u64,
    pub(crate) deallocations: u64,
}
thread_local! { static TRACKING: Cell<(bool,Counts)> = const { Cell::new((false,Counts{allocations:0,bytes:0,reallocations:0,deallocations:0})) }; }
fn record(bytes: usize, reallocation: bool, deallocation: bool) {
    let _ = TRACKING.try_with(|s| {
        let (enabled, mut c) = s.get();
        if enabled {
            if deallocation {
                c.deallocations += 1;
            } else {
                c.allocations += 1;
                c.bytes += bytes as u64;
                c.reallocations += u64::from(reallocation);
            }
            s.set((true, c));
        }
    });
}
struct ObservedSystem;
// SAFETY: every request is forwarded unchanged to the system allocator; TLS counters
// neither allocate nor touch the returned memory. Tracking is per caller thread.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size(), false, false);
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size(), false, false);
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record(0, false, true);
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size, true, false);
        unsafe { System.realloc(ptr, layout, size) }
    }
}
#[global_allocator]
static ALLOCATOR: ObservedSystem = ObservedSystem;
pub(crate) fn tracked<T>(op: impl FnOnce() -> T) -> (T, Counts) {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            TRACKING.with(|s| {
                let (_, c) = s.get();
                s.set((false, c));
            });
        }
    }
    TRACKING.with(|s| s.set((true, Counts::default())));
    let guard = Guard;
    let result = op();
    drop(guard);
    (result, TRACKING.with(|s| s.get().1))
}

#[test]
fn allocation_probe_counts_heap_operations_instead_of_reporting_a_false_zero() {
    let (_, counts) = tracked(|| {
        let layout = Layout::from_size_align(64, 8).unwrap();
        // Matched layouts and one owned allocation; black_box keeps the storage observable.
        unsafe {
            let first = ALLOCATOR.alloc(layout);
            assert!(!first.is_null());
            let grown = ALLOCATOR.realloc(first, layout, 128);
            assert!(!grown.is_null());
            std::hint::black_box(grown).write(7);
            ALLOCATOR.dealloc(grown, Layout::from_size_align(128, 8).unwrap());
        }
    });
    assert_eq!(counts.allocations, 2);
    assert_eq!(counts.reallocations, 1);
    assert_eq!(counts.bytes, 192);
    assert_eq!(counts.deallocations, 1);
}
