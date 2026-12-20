//! Scaling benchmark: gate routing versus hardcoded branching.
//!
//! Every case puts the gate path and its hand-written equivalent in the same bench so
//! divan prints both rows together and the ratio is readable from median/mean.
//!
//! Four sweeps:
//! - predicate count: marginal cost of one more predicate
//! - branch count: match on the last branch, so every earlier gate runs
//! - depth: nesting cost, using an `Xor` chain that never short-circuits
//! - full request: parse_data, validate, decide, serialize
//!
//! Not measured: TCP, HTTP parsing, actix framing, middleware. Those are identical on
//! both paths and would swamp the dispatch difference.
//!
//! No I/O in predicates. A gate that queries the database costs the same as the
//! hardcoded query it replaces; this measures the dispatch around it.
//!
//! Run with `cargo bench -p library-restapi --bench gate`.

use library_restapi::{ApiError, AppState, Gate, Input, Output, parse_data, to_json};
use serde::{Deserialize, Serialize};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

/// Handler type used by the hardcoded variants.
type Ctrl = Arc<dyn library_restapi::Handler>;

struct FnHandler<F>(F);
impl<F> library_restapi::Handler for FnHandler<F>
where
    F: Fn(
            &AppState,
            Box<dyn Input>,
        ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send>>
        + Send
        + Sync,
{
    fn handle(
        &self,
        state: &AppState,
        input: Box<dyn Input>,
    ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send + '_>> {
        (self.0)(state, input)
    }
}
fn make_ctrl<F>(f: F) -> Ctrl
where
    F: Fn(
            &AppState,
            Box<dyn Input>,
        ) -> Pin<Box<dyn Future<Output = Result<Box<dyn Output>, ApiError>> + Send>>
        + Send
        + Sync
        + 'static,
{
    Arc::new(FnHandler(f))
}

/// Poll a future once; panic if it yields.
///
/// Every bench future is ready on first poll, so `Pending` means the benchmark would
/// hang rather than measure anything.
fn ready<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("benchmark future must be ready on first poll"),
    }
}

/// Fixture input with several fields for predicates to read.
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

/// Body shared by every case.
fn user_body() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "name": "ada",
        "email": "ada@example.com",
        "tenant": 42,
        "flags": 0b1011,
    }))
    .expect("serialize")
}

// Gate trees, built once per bench function, outside the measured closure.

/// Flat `All` of `n` copies of `flags & 1 != 0`.
fn gate_all(n: usize) -> Gate {
    Gate::All(
        (0..n)
            .map(|_| Gate::test(|_, input: &BenchUser| Ok(input.flags & 1 != 0)))
            .collect(),
    )
}

/// `Any` of `n` predicates where only the last one can be true.
fn gate_any_last(n: usize) -> Gate {
    Gate::Any(
        (0..n)
            .map(|i| Gate::test(move |_, input: &BenchUser| Ok(i == n - 1 && input.flags & 1 != 0)))
            .collect(),
    )
}

/// `Xor` chain of `depth` predicates. No short circuit, so depth drives cost.
fn gate_xor_chain(depth: usize) -> Gate {
    (0..depth).fold(Gate::Always(true), |current, _| {
        let next = Gate::test(|_, input: &BenchUser| Ok(input.flags & 1 != 0));
        Gate::Xor(Box::new(current), Box::new(next))
    })
}

/// `Not(All(...))` over `n` predicates.
fn gate_not_all(n: usize) -> Gate {
    Gate::Not(Box::new(gate_all(n)))
}

/// Balanced binary `All` tree with 16 leaves and `depth` levels of internal nodes.
fn gate_balanced(depth: usize) -> Gate {
    fn level(remaining: usize, nodes: Vec<Gate>) -> Gate {
        if remaining == 0 {
            return nodes.into_iter().next().expect("one node");
        }
        let next: Vec<Gate> = nodes
            .chunks(2)
            .map(|chunk| Gate::All(chunk.to_vec()))
            .collect();
        level(remaining - 1, next)
    }

    let leaves: Vec<Gate> = (0..16)
        .map(|_| Gate::test(|_, input: &BenchUser| Ok(input.flags & 1 != 0)))
        .collect();
    level(depth, leaves)
}

/// Four `Any` branches, each an `All` of four predicates.
fn gate_any_of_alls() -> Gate {
    Gate::Any((0..4).map(|_| gate_all(4)).collect())
}

// Hardcoded equivalents. Each downcasts once, then compares fields directly.

fn hardcoded_all(n: usize) -> Ctrl {
    make_ctrl(move |_state, input| {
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

fn hardcoded_xor_chain(depth: usize) -> Ctrl {
    make_ctrl(move |_state, input| {
        let user = library_restapi::downcast::<BenchUser>(input.as_ref()).expect("downcast");
        let mut xor = true;
        for _ in 0..depth {
            xor ^= user.flags & 1 != 0;
        }
        Box::pin(async move {
            if xor {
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

fn hardcoded_not_all(n: usize) -> Ctrl {
    make_ctrl(move |_state, input| {
        let user = library_restapi::downcast::<BenchUser>(input.as_ref()).expect("downcast");
        let mut all = true;
        for _ in 0..n {
            if !(user.flags & 1 != 0) {
                all = false;
                break;
            }
        }
        Box::pin(async move {
            if !all {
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

fn main() {
    divan::main();
}

// Predicate count: marginal cost of one more predicate.

#[divan::bench(args = [1, 2, 4, 8, 16, 32])]
fn predicates_gate(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let gate = gate_all(n);
    let ctrl = hardcoded_all(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            let verdict = ready(gate.eval(divan::black_box(&state), input.as_ref())).expect("eval");
            assert!(verdict, "predicates_gate requires a matching gate");
            divan::black_box(ready(ctrl.handle(&state, input)).expect("handler"));
        });
}

#[divan::bench(args = [1, 2, 4, 8, 16, 32])]
fn predicates_hardcoded(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let ctrl = hardcoded_all(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            divan::black_box(ready(ctrl.handle(divan::black_box(&state), input)).expect("handler"));
        });
}

// Branch count: match on the last branch, so every earlier gate is evaluated.

#[divan::bench(args = [1, 2, 4, 8, 16, 32])]
fn branches_gate(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let gate = gate_any_last(n);
    let ctrl = hardcoded_all(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            let verdict = ready(gate.eval(divan::black_box(&state), input.as_ref())).expect("eval");
            assert!(verdict, "branches_gate requires the last branch to match");
            divan::black_box(ready(ctrl.handle(&state, input)).expect("handler"));
        });
}

#[divan::bench(args = [1, 2, 4, 8, 16, 32])]
fn branches_hardcoded(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let ctrl = hardcoded_all(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            divan::black_box(ready(ctrl.handle(divan::black_box(&state), input)).expect("handler"));
        });
}

// Depth: the xor chain has no short circuit, so every node is evaluated.

#[divan::bench(args = [1, 2, 3, 4])]
fn depth_gate(bencher: divan::Bencher, depth: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let gate = gate_xor_chain(depth);
    let ctrl = hardcoded_xor_chain(depth);

    bencher
        .counter(divan::counter::ItemsCount::new(depth))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            divan::black_box(
                ready(gate.eval(divan::black_box(&state), input.as_ref())).expect("eval"),
            );
            divan::black_box(ready(ctrl.handle(&state, input)).expect("handler"));
        });
}

#[divan::bench(args = [1, 2, 3, 4])]
fn depth_hardcoded(bencher: divan::Bencher, depth: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let ctrl = hardcoded_xor_chain(depth);

    bencher
        .counter(divan::counter::ItemsCount::new(depth))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            divan::black_box(ready(ctrl.handle(divan::black_box(&state), input)).expect("handler"));
        });
}

// Shape: equal 16-leaf counts, different wiring. Only the gate side differs; the
// hardcoded side is the same loop in every case.

#[divan::bench]
fn shape_flat_all(bencher: divan::Bencher) {
    shape(bencher, gate_all(16), hardcoded_all(16));
}

#[divan::bench]
fn shape_balanced_tree(bencher: divan::Bencher) {
    shape(bencher, gate_balanced(4), hardcoded_all(16));
}

#[divan::bench]
fn shape_any_of_alls(bencher: divan::Bencher) {
    shape(bencher, gate_any_of_alls(), hardcoded_all(16));
}

#[divan::bench]
fn shape_xor_chain(bencher: divan::Bencher) {
    shape(bencher, gate_xor_chain(16), hardcoded_xor_chain(16));
}

#[divan::bench]
fn shape_not_wrapped(bencher: divan::Bencher) {
    shape(bencher, gate_not_all(16), hardcoded_not_all(16));
}

fn shape(bencher: divan::Bencher, gate: Gate, ctrl: Ctrl) {
    let body = user_body();
    let state = AppState::stateless();

    bencher
        .counter(divan::counter::ItemsCount::new(16_u64))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            divan::black_box(
                ready(gate.eval(divan::black_box(&state), input.as_ref())).expect("eval"),
            );
            divan::black_box(ready(ctrl.handle(&state, input)).expect("handler"));
        });
}

// Shared predicate: `n` branches where every branch reuses one expensive check.
// Without a per-request memo each branch evaluates `shared`, so cost grows with `n`.
// The hardcoded side evaluates the shared check once, then loops over the distinct ones.

/// Branches `All([shared, distinct_i])`, plus the hardcoded equivalent.
///
/// Only the last branch's distinct predicate matches, so every earlier branch evaluates
/// `shared` on the way to failing. That is the shape where the memo pays off.
fn shared_predicate_case(n: usize) -> (Vec<Gate>, Ctrl) {
    let shared = Gate::test(|_, input: &BenchUser| Ok(input.tenant > 0));

    let gates = (0..n)
        .map(|i| {
            let distinct =
                Gate::test(move |_, input: &BenchUser| Ok(i == n - 1 && input.flags & 1 != 0));
            Gate::all(vec![shared.clone(), distinct])
        })
        .collect();

    let ctrl: Ctrl = make_ctrl(move |_state, input| {
        let user = library_restapi::downcast::<BenchUser>(input.as_ref()).expect("downcast");
        let shared_verdict = user.tenant > 0;
        let mut matched = false;
        for i in 0..n {
            if shared_verdict && i == n - 1 && user.flags & 1 != 0 {
                matched = true;
                break;
            }
        }
        Box::pin(async move {
            if matched {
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
    });

    (gates, ctrl)
}

#[divan::bench(args = [1, 2, 4, 8])]
fn shared_predicate_gate(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let (gates, ctrl) = shared_predicate_case(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n as u64))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            // One memo shared across branches, matching `Module::configure`.
            let mut memo = library_restapi::GateMemo::default();
            for gate in &gates {
                let matched =
                    ready(gate.eval_with(&mut memo, divan::black_box(&state), input.as_ref()))
                        .expect("eval");
                if matched {
                    break;
                }
            }
            divan::black_box(ready(ctrl.handle(&state, input)).expect("handler"));
        });
}

#[divan::bench(args = [1, 2, 4, 8])]
fn shared_predicate_gate_unmemoised(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let (gates, ctrl) = shared_predicate_case(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n as u64))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            // Fresh memo per branch: the pre-memo behaviour, kept for comparison.
            for gate in &gates {
                let matched =
                    ready(gate.eval(divan::black_box(&state), input.as_ref())).expect("eval");
                if matched {
                    break;
                }
            }
            divan::black_box(ready(ctrl.handle(&state, input)).expect("handler"));
        });
}

#[divan::bench(args = [1, 2, 4, 8])]
fn shared_predicate_hardcoded(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let (_, ctrl) = shared_predicate_case(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n as u64))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            divan::black_box(ready(ctrl.handle(divan::black_box(&state), input)).expect("handler"));
        });
}

// Full request: parse_data, validate, decide, serialize.

#[divan::bench(args = [1, 16])]
fn request_gate(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let gate = gate_all(n);
    let ctrl = hardcoded_all(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            input.check().expect("check");
            let verdict = ready(gate.eval(divan::black_box(&state), input.as_ref())).expect("eval");
            assert!(verdict, "request_gate requires a matching gate");
            let output = ready(ctrl.handle(&state, input)).expect("handler");
            to_json(output.as_ref()).expect("serialize");
        });
}

#[divan::bench(args = [1, 16])]
fn request_hardcoded(bencher: divan::Bencher, n: usize) {
    let body = user_body();
    let state = AppState::stateless();
    let ctrl = hardcoded_all(n);

    bencher
        .counter(divan::counter::ItemsCount::new(n))
        .bench(|| {
            let input = parse_data("BenchUser", &body).expect("parse_data");
            input.check().expect("check");
            let output = ready(ctrl.handle(divan::black_box(&state), input)).expect("handler");
            to_json(output.as_ref()).expect("serialize");
        });
}

// Edge cases: error / validation / mismatch paths (realtime cost).

#[divan::bench]
fn validation_fail(bencher: divan::Bencher) {
    let body = serde_json::to_vec(&serde_json::json!({
        "name": "",
        "email": "nope",
        "tenant": 1,
        "flags": 0,
    }))
    .expect("serialize");
    bencher.bench(|| {
        let input = parse_data("BenchUser", &body).expect("parse_data");
        divan::black_box(input.check().is_err());
    });
}

#[divan::bench]
fn gate_error(bencher: divan::Bencher) {
    let body = user_body();
    let state = AppState::stateless();
    let gate = Gate::test(|_state, _input: &BenchUser| Err(ApiError::internal("boom")));
    bencher.bench(|| {
        let input = parse_data("BenchUser", &body).expect("parse_data");
        divan::black_box(ready(gate.eval(divan::black_box(&state), input.as_ref())).is_err());
    });
}

#[divan::bench]
fn no_branch_match(bencher: divan::Bencher) {
    let body = user_body();
    let state = AppState::stateless();
    let gate = Gate::Always(false);
    bencher.bench(|| {
        let input = parse_data("BenchUser", &body).expect("parse_data");
        let matched = ready(gate.eval(divan::black_box(&state), input.as_ref())).expect("eval");
        assert!(!matched);
        divan::black_box(ApiError::forbidden("no branch matched"));
    });
}

#[derive(Debug, serde::Deserialize)]
struct OtherInput {
    #[allow(dead_code)]
    value: u32,
}

#[library_typetag::register]
impl Input for OtherInput {
    fn check(&self) -> Result<(), Vec<library_restapi::FieldError>> {
        Ok(())
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[divan::bench]
fn type_mismatch(bencher: divan::Bencher) {
    let body = user_body();
    let state = AppState::stateless();
    let gate = Gate::test(|_state, _input: &OtherInput| Ok(true));
    bencher.bench(|| {
        let input = parse_data("BenchUser", &body).expect("parse_data");
        divan::black_box(ready(gate.eval(divan::black_box(&state), input.as_ref())).is_err());
    });
}
