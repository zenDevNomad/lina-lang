//! Stopping analyses whose answer nobody waits for any more.
//!
//! Each analysis runs on the blocking pool with a token. The token is
//! raised when the request's future is dropped, which tower-lsp does when
//! the client sends `$/cancelRequest`, and when a newer edit replaces the
//! document a diagnostics run was started for. The analysis polls the token
//! at its phase boundaries ([`checkpoint`]) and on every module it imports
//! (the engines it builds ask [`Cancelled`] first), and gives up there.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Raised when the analysis should stop.
#[derive(Clone, Debug, Default)]
pub(crate) struct Token(Arc<AtomicBool>);

impl Token {
    pub(crate) fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Raises the token when dropped: held by the request's future.
pub(crate) struct CancelOnDrop(pub(crate) Token);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Token>> = const { RefCell::new(None) };
}

/// Runs `work` with `token` as the current thread's token.
pub(crate) fn with_token<T>(token: Token, work: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            CURRENT.with(|current| current.borrow_mut().take());
        }
    }
    CURRENT.with(|current| *current.borrow_mut() = Some(token));
    let _reset = Reset;
    work()
}

/// Whether the current analysis was cancelled.
pub(crate) fn checkpoint() -> bool {
    CURRENT.with(|current| current.borrow().as_ref().is_some_and(Token::is_cancelled))
}

/// A module resolver that fails every import once the analysis is
/// cancelled, so a compile stops at its next import instead of loading and
/// checking the rest of the module graph. It never resolves anything.
pub(crate) struct Cancelled;

/// The message of a compile stopped by [`Cancelled`].
pub(crate) const CANCELLED: &str = "the analysis was cancelled";

impl lina::ModuleResolver for Cancelled {
    fn resolve(&self, _path: &str) -> Result<Option<lina::ResolvedModule>, String> {
        if checkpoint() {
            Err(CANCELLED.to_owned())
        } else {
            Ok(None)
        }
    }
}

/// An engine over `roots` that stops importing once the analysis is
/// cancelled.
pub(crate) fn engine(roots: Vec<std::path::PathBuf>) -> lina::Engine {
    lina::Engine::with_module_roots(roots).with_resolver(Arc::new(Cancelled))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_compile_stops_at_its_next_import() {
        let engine = engine(Vec::new());
        let source = "%lina 0.1\nimport * from acme::Fees\n---\n1";
        let running = Token::default();
        let error = with_token(running.clone(), || engine.compile(source).err()).unwrap();
        assert!(!error.message.contains(CANCELLED), "{error:?}");
        running.cancel();
        let error = with_token(running, || engine.compile(source).err()).unwrap();
        assert!(error.message.contains(CANCELLED), "{error:?}");
        // Outside an analysis nothing is cancelled.
        assert!(!checkpoint());
    }
}
