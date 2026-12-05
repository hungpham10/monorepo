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

/// Boolean gate over async predicates.
#[derive(Clone)]
pub enum Gate {
    /// Constant true/false.
    Always(bool),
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
    /// Create a gate from a synchronous predicate over a concrete input type.
    ///
    /// Use this for field checks and bit tests, e.g.
    /// `Gate::test(|_, input: &Admin| Ok(input.flags & 1 != 0))`.
    pub fn test<I, F>(f: F) -> Self
    where
        I: Input + 'static,
        F: Fn(&AppState, &I) -> Result<bool, ApiError> + Send + Sync + 'static,
    {
        let test: Test = Arc::new(move |state: &AppState, input: &dyn Input| {
            let input = match crate::input::downcast::<I>(input) {
                Ok(i) => i,
                Err(e) => return Box::pin(async { Err(e) }),
            };
            let verdict = f(state, input);
            Box::pin(async move { verdict })
        });
        Gate::Test(test)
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
    pub fn eval<'a>(
        &'a self,
        state: &'a AppState,
        input: &'a dyn Input,
    ) -> Pin<Box<dyn Future<Output = Result<bool, ApiError>> + Send + 'a>> {
        let fut = async move {
            match self {
                Gate::Always(v) => Ok(*v),
                Gate::Test(t) => t(state, input).await,
                Gate::All(children) => {
                    for child in children {
                        if !child.eval(state, input).await? {
                            return Ok(false);
                        }
                    }
                    Ok(true)
                }
                Gate::Any(children) => {
                    for child in children {
                        if child.eval(state, input).await? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                Gate::Not(child) => child.eval(state, input).await.map(|v| !v),
                Gate::Xor(a, b) => {
                    let va = a.eval(state, input).await?;
                    let vb = b.eval(state, input).await?;
                    Ok(va ^ vb)
                }
            }
        };
        Box::pin(fut)
    }
}
