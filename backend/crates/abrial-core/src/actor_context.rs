//! Per-thread "current actor" context (pilot Stage 0).
//!
//! The HTTP server sets the authenticated caller's actor name for the duration of one request;
//! the rule engine reads it through the built-in `ACTOR(X)` primitive. The context is empty by
//! default (CLI, WASM, server boot replay, declarative `TEST` runs), so `ACTOR(X)` simply fails
//! there. This is an extension beyond the 2006 Abrial primitive set and is disabled in
//! `strict_v16` mode.

use std::cell::RefCell;

thread_local! {
    static CURRENT_ACTOR: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Returns the actor name of the current transaction context, if any.
pub fn current_actor() -> Option<String> {
    CURRENT_ACTOR.with(|c| c.borrow().clone())
}

/// Guard returned by [`enter_actor_scope`]; restores the previous actor when dropped.
#[must_use = "the actor scope ends as soon as the guard is dropped"]
pub struct ActorScope {
    previous: Option<String>,
}

/// Sets the current actor (or clears it with `None`) until the returned guard is dropped.
/// Scopes nest: dropping the guard restores whatever actor was active before.
pub fn enter_actor_scope(actor: Option<String>) -> ActorScope {
    let previous = CURRENT_ACTOR.with(|c| c.replace(actor));
    ActorScope { previous }
}

impl Drop for ActorScope {
    fn drop(&mut self) {
        let previous = self.previous.take();
        CURRENT_ACTOR.with(|c| {
            *c.borrow_mut() = previous;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_nest_and_restore() {
        assert_eq!(current_actor(), None);
        {
            let _outer = enter_actor_scope(Some("owner".to_string()));
            assert_eq!(current_actor().as_deref(), Some("owner"));
            {
                let _inner = enter_actor_scope(None);
                assert_eq!(current_actor(), None);
            }
            assert_eq!(current_actor().as_deref(), Some("owner"));
        }
        assert_eq!(current_actor(), None);
    }
}
