//! Allocation-counting test for gate routing.
//!
//! Installs a counting global allocator and prints allocations per request for gate
//! vs hardcoded paths. Runs single-threaded with `--nocapture` so the table is visible.
//!
//! Scope limit: the counter is a single global atomic, so the measurement runs
//! single-threaded and records the exact allocation count, not a rate. The test asserts
//! that the sync gate count is flat in predicate count (a pure sync tree allocates one
//! root future, not one per node) and prints the table; it does not assert exact
//! per-call numbers, which would be brittle across rustc versions.

use library_restapi::{ApiError, AppState, Gate, Input, Output, parse_data};
use serde::{Deserialize, Serialize};
use std::alloc::{GlobalAlloc, Layout, System};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};

/// Controller type used by the hardcoded path.
type Ctrl = Arc<
    dyn Fn(
            &AppState,
            Box<dyn Input>,
        ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send>>
        + Send
        + Sync,
>;

/// Counting global allocator
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static A: Counting = Counting;

/// Fixture input
#[derive(Debug, Deserialize, Serialize)]
struct BenchUser {
    name: String,
    email: String,
    tenant: i64,
    flags: u32,
}

#[library_typetag::register]
impl Input for BenchUser {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        if self.name.trim().is_empty() {
            return Err(vec![library_restapi::FieldError {
                field: "name",
                message: "required",
            }]);
        }
        if !self.email.contains('@') {
            return Err(vec![library_restapi::FieldError {
                field: "email",
                message: "invalid",
            }]);
        }
        Ok(())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[derive(Debug, Serialize)]
struct UserResponse {
    id: u64,
    name: String,
}
impl Output for UserResponse {}

#[derive(Debug, Serialize)]
struct AdminResponse {
    id: u64,
    role: String,
}
impl Output for AdminResponse {}

fn user_body() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "name": "ada",
        "email": "ada@example.com",
        "tenant": 42,
        "flags": 0b1011,
    }))
    .expect("serialize")
}

fn state() -> AppState {
    AppState::stateless()
}

/// Poll a future once; panic if it yields.
fn ready<F: std::future::Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("benchmark future must be ready on first poll"),
    }
}

/// Build a flat All gate with `n` predicates.
fn gate_all(n: usize) -> Gate {
    let mut children = Vec::with_capacity(n);
    for _ in 0..n {
        children.push(Gate::test(|_, input: &BenchUser| Ok(input.flags & 1 != 0)));
    }
    Gate::All(children)
}

/// Hardcoded equivalent: single downcast, then `n` tests.
fn hardcoded_all(n: usize) -> Ctrl {
    Arc::new(move |_state, input| {
        let user = library_restapi::downcast::<BenchUser>(input.as_ref()).expect("downcast");
        let mut ok = true;
        for _ in 0..n {
            if !(user.flags & 1 != 0) {
                ok = false;
                break;
            }
        }
        Box::pin(async move {
            if ok {
                Ok(Box::new(AdminResponse {
                    id: 1,
                    role: "admin".into(),
                }) as Box<dyn Output>)
            } else {
                Ok(Box::new(UserResponse {
                    id: 2,
                    name: "user".into(),
                }) as Box<dyn Output>)
            }
        })
    })
}

fn count_allocs<F: FnOnce()>(f: F) -> usize {
    let before = ALLOC_COUNT.load(Ordering::Relaxed);
    f();
    let after = ALLOC_COUNT.load(Ordering::Relaxed);
    after - before
}

#[test]
fn gate_allocations_scaling() {
    let body = user_body();
    let st = state();

    println!("\n=== Gate allocation scaling ===");
    println!("predicates | gate_allocs | hardcoded_allocs | ratio");
    println!("-----------|-------------|------------------|------");

    let mut prev_gate = None;
    let mut prev_hard = 0;

    for n in [1, 2, 4, 8, 16] {
        let gate = gate_all(n);
        let ctrl = hardcoded_all(n);

        // Warm-up
        for _ in 0..3 {
            let input = parse_data("BenchUser", &body).unwrap();
            let _ = ready(gate.eval(&st, input.as_ref()));
            let input = parse_data("BenchUser", &body).unwrap();
            let _ = ready(ctrl(&st, input));
        }

        let gate_allocs = count_allocs(|| {
            let input = parse_data("BenchUser", &body).unwrap();
            let _ = ready(gate.eval(&st, input.as_ref()));
        });

        let hard_allocs = count_allocs(|| {
            let input = parse_data("BenchUser", &body).unwrap();
            let _ = ready(ctrl(&st, input));
        });

        let ratio = if hard_allocs > 0 {
            gate_allocs as f64 / hard_allocs as f64
        } else {
            0.0
        };

        println!(
            "{:>10} | {:>11} | {:>16} | {:.2}x",
            n, gate_allocs, hard_allocs, ratio
        );

        // A tree of synchronous predicates walks without allocating per node, so the
        // count is flat in predicate count (the root future plus `parse_data`).
        if let Some(prev) = prev_gate {
            assert_eq!(
                gate_allocs, prev,
                "sync gate allocs must not grow with predicate count"
            );
        }
        assert!(hard_allocs >= prev_hard, "hardcoded allocs must not shrink");

        prev_gate = Some(gate_allocs);
        prev_hard = hard_allocs;
    }

    println!();
}
