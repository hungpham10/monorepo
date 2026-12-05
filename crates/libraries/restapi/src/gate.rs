use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::{ApiError, AppState, Input};

/// Boxed future returned by async predicates.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Async predicate: `Fn(&AppState, &dyn Input) -> Result<bool, ApiError>`
pub type Test = Arc<
    dyn for<'a> Fn(&'a AppState, &'a dyn Input) -> BoxFuture<'a, Result<bool, ApiError>>
        + Send
        + Sync,
>;

/// Synchronous predicate: `Fn(&AppState, &dyn Input) -> Result<bool, ApiError>`
pub type SyncTest =
    Arc<dyn for<'a> Fn(&'a AppState, &'a dyn Input) -> Result<bool, ApiError> + Send + Sync>;

/// Predicate results computed during one request.
///
/// A `Gate::test_async` predicate shared by two branches of a `Route` runs once.
/// `Test` holds its predicate in an `Arc`, so cloning a gate to reuse it in another
/// branch keeps the same allocation and therefore the same key here.
///
/// A tree made only of synchronous predicates never consults the memo: a field check
/// costs less than the lookup that would deduplicate it.
#[derive(Default)]
pub struct GateMemo {
    tests: HashMap<usize, bool>,
}

impl GateMemo {
    /// Identity of a predicate, used as its cache key.
    fn key<T: ?Sized>(test: &Arc<T>) -> usize {
        Arc::as_ptr(test) as *const () as usize
    }

    /// Verdict for `test`, evaluating it when this is the first visit.
    fn verdict<'a>(
        &'a mut self,
        state: &'a AppState,
        input: &'a dyn Input,
        test: &'a Test,
    ) -> BoxFuture<'a, Result<bool, ApiError>> {
        let key = Self::key(test);
        if let Some(&verdict) = self.tests.get(&key) {
            return Box::pin(async move { Ok(verdict) });
        }

        Box::pin(async move {
            let verdict = test(state, input).await?;
            self.tests.insert(key, verdict);
            Ok(verdict)
        })
    }
}

/// Boolean gate over async predicates.
///
/// A gate is a tree. `Gate::All` is a conjunction (AND), `Gate::Any` is a disjunction
/// (OR), `Gate::Not` negates, and `Gate::Xor` is exclusive or. `All` and `Any` take a
/// `Vec` so a flat list of children stays one node instead of a chain of nested ones.
///
/// Nesting `if/else` is expressed by composing gates across sibling branches of a
/// `Route`, since each branch runs its own controller:
///
/// ```ignore
/// if abc { if xyz { do_a() } else { do_b() } } else { do_c() }
/// ```
///
/// becomes three branches, most-specific first:
///
/// ```ignore
/// .branch(Gate::all([abc.clone(), xyz.clone()]), do_a())
/// .branch(Gate::all([abc.clone(), Gate::not(xyz.clone())]), do_b())
/// .branch(Gate::not(abc), do_c())
/// ```
///
/// Truth table: `abc = false` falls through to `do_c`; `abc = true, xyz = true` runs
/// `do_a`; `abc = true, xyz = false` runs `do_b`.
///
/// Each branch's gate is evaluated independently, so a predicate shared by two branches
/// (`abc` above) runs twice. That costs little for a field check but is a duplicate
/// database query for `Gate::test_async`, which the [`GateMemo`] avoids.
#[derive(Clone)]
pub enum Gate {
    /// Constant true/false.
    Always(bool),
    /// Single synchronous predicate. Evaluated without allocating a future.
    Sync(SyncTest),
    /// Single async predicate.
    Test(Test),
    /// AND over children; short-circuits on first `false`.
    All(Vec<Gate>),
    /// OR over children; short-circuits on first `true`.
    Any(Vec<Gate>),
    /// NOT of a single child.
    Not(Box<Gate>),
    /// XOR of two children; evaluates both.
    Xor(Box<Gate>, Box<Gate>),
}

impl Gate {
    /// Conjunction of `children`; `true` when every child is `true`.
    pub fn all(children: Vec<Gate>) -> Self {
        Gate::All(children)
    }

    /// Disjunction of `children`; `true` when any child is `true`.
    pub fn any(children: Vec<Gate>) -> Self {
        Gate::Any(children)
    }

    /// Negation of `child`.
    #[allow(clippy::should_implement_trait)]
    pub fn not(child: Gate) -> Self {
        Gate::Not(Box::new(child))
    }

    /// Exclusive or of `a` and `b`.
    pub fn xor(a: Gate, b: Gate) -> Self {
        Gate::Xor(Box::new(a), Box::new(b))
    }

    /// Create a gate from a synchronous predicate over a concrete input type.
    ///
    /// Use this for field checks and bit tests, e.g.
    /// `Gate::test(|_, input: &Admin| Ok(input.flags & 1 != 0))`.
    ///
    /// A tree made only of these predicates is walked without allocating a future.
    /// Occurrences are evaluated as written: a predicate shared between two branches
    /// runs once per branch. That is cheaper than deduplicating a field check.
    pub fn test<I, F>(f: F) -> Self
    where
        I: Input + 'static,
        F: Fn(&AppState, &I) -> Result<bool, ApiError> + Send + Sync + 'static,
    {
        let test: SyncTest = Arc::new(move |state: &AppState, input: &dyn Input| {
            let input = crate::input::downcast::<I>(input)?;
            f(state, input)
        });
        Gate::Sync(test)
    }

    /// Create a gate from an asynchronous predicate, for checks that query the
    /// database, cache or stream.
    ///
    /// Call sites box the returned future so it can borrow the input:
    /// ```ignore
    /// Gate::test_async(|state, input: &Admin| Box::pin(async move {
    ///     let allowed = is_root(state, input.id).await?;
    ///     Ok(allowed)
    /// }))
    /// ```
    pub fn test_async<I, F>(f: F) -> Self
    where
        I: Input + 'static,
        F: for<'a> Fn(&'a AppState, &'a I) -> BoxFuture<'a, Result<bool, ApiError>>
            + Send
            + Sync
            + 'static,
    {
        let test: Test = Arc::new(move |state: &AppState, input: &dyn Input| {
            let input = match crate::input::downcast::<I>(input) {
                Ok(i) => i,
                Err(e) => return Box::pin(async { Err(e) }),
            };
            f(state, input)
        });
        Gate::Test(test)
    }

    /// Evaluate the gate against state and input.
    ///
    /// A tree of synchronous predicates is walked without allocating a future. A tree
    /// containing async predicates uses the boxed walk with a fresh [`GateMemo`] scoped
    /// to this call, so a shared async predicate evaluates once. Callers that evaluate
    /// several gates over the same input, such as a route's branch list, should call
    /// [`Gate::eval_with`] with a shared memo instead.
    pub async fn eval(&self, state: &AppState, input: &dyn Input) -> Result<bool, ApiError> {
        if let Some(verdict) = self.eval_sync(state, input) {
            return verdict;
        }

        let mut memo = GateMemo::default();
        self.async_walk(&mut memo, state, input).await
    }

    /// Evaluate the gate, reusing async verdicts already recorded in `memo`.
    ///
    /// A tree of synchronous predicates is walked without allocating; the memo is not
    /// consulted, because a field check costs less than a memo lookup.
    pub fn eval_with<'a>(
        &'a self,
        memo: &'a mut GateMemo,
        state: &'a AppState,
        input: &'a dyn Input,
    ) -> BoxFuture<'a, Result<bool, ApiError>> {
        if let Some(verdict) = self.eval_sync(state, input) {
            return Box::pin(async move { verdict });
        }

        self.async_walk(memo, state, input)
    }

    /// Walk a tree of synchronous predicates. Never allocates a future.
    ///
    /// `None` means an async predicate is reachable, so the caller must use
    /// [`Gate::async_walk`] instead.
    fn eval_sync(&self, state: &AppState, input: &dyn Input) -> Option<Result<bool, ApiError>> {
        Some(match self {
            Gate::Always(v) => Ok(*v),
            Gate::Sync(test) => test(state, input),
            Gate::All(children) => {
                for child in children {
                    let verdict = match child.eval_sync(state, input)? {
                        Ok(verdict) => verdict,
                        Err(e) => return Some(Err(e)),
                    };
                    if !verdict {
                        return Some(Ok(false));
                    }
                }
                Ok(true)
            }
            Gate::Any(children) => {
                for child in children {
                    let verdict = match child.eval_sync(state, input)? {
                        Ok(verdict) => verdict,
                        Err(e) => return Some(Err(e)),
                    };
                    if verdict {
                        return Some(Ok(true));
                    }
                }
                Ok(false)
            }
            Gate::Not(child) => match child.eval_sync(state, input)? {
                Ok(verdict) => Ok(!verdict),
                Err(e) => Err(e),
            },
            Gate::Xor(a, b) => {
                let va = match a.eval_sync(state, input)? {
                    Ok(verdict) => verdict,
                    Err(e) => return Some(Err(e)),
                };
                let vb = match b.eval_sync(state, input)? {
                    Ok(verdict) => verdict,
                    Err(e) => return Some(Err(e)),
                };
                Ok(va ^ vb)
            }
            Gate::Test(_) => return None,
        })
    }

    /// Boxed walk, used when an async predicate can be reached.
    fn async_walk<'a>(
        &'a self,
        memo: &'a mut GateMemo,
        state: &'a AppState,
        input: &'a dyn Input,
    ) -> BoxFuture<'a, Result<bool, ApiError>> {
        let fut = async move {
            match self {
                Gate::Always(v) => Ok(*v),
                Gate::Sync(test) => test(state, input),
                Gate::Test(test) => memo.verdict(state, input, test).await,
                Gate::All(children) => {
                    for child in children {
                        if !child.async_walk(memo, state, input).await? {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                }
                Gate::Any(children) => {
                    for child in children {
                        if child.async_walk(memo, state, input).await? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                Gate::Not(child) => child
                    .async_walk(memo, state, input)
                    .await
                    .map(|verdict| !verdict),
                Gate::Xor(a, b) => {
                    let va = a.async_walk(memo, state, input).await?;
                    let vb = b.async_walk(memo, state, input).await?;
                    Ok(va ^ vb)
                }
            }
        };
        Box::pin(fut)
    }
}
