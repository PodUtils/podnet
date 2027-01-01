//! One test in this binary so that the allocator counts only this flow.
mod test_host;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use pod_core::Target;
use podnet::dialers::Direct;
use podnet::router::carry::{carrier, Ledger};
use tokio::time::Instant;

struct Counting;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counting = Counting;

// SAFETY: all requests go to System unchanged. The counter allocates nothing.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the caller supplied a valid nonempty layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the block came from System with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[tokio::test]
async fn a_direct_flow_to_an_address_does_not_rebuild_the_resolvers() {
    test_host::need_loopback!();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let target = Target::Addr(listener.local_addr().unwrap());
    let ledger = Arc::new(Ledger::default());
    let dial = ledger.owned(carrier("out", Arc::new(Direct)));
    let flow = async || {
        let deadline = Instant::now() + Duration::from_secs(5);
        drop(dial.dial(&target, deadline).await.unwrap());
    };

    flow().await;
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    flow().await;
    let count = ALLOCATIONS.load(Ordering::Relaxed) - before;
    assert!(count <= 48, "{count} allocations for one warm flow");
    assert_eq!(ledger.used()["out"].tcp, 2);
}
