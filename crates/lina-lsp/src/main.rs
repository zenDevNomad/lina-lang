use std::time::Duration;

use anyhow::Result;

/// Stack for worker and blocking-pool threads. The parsers bound their
/// nesting depth, and this leaves room for the analyses on top.
const THREAD_STACK_BYTES: usize = 16 * 1024 * 1024;

fn main() -> Result<()> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!("lina-lsp {}", env!("LINA_VERSION_LINE"));
        return Ok(());
    }

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(THREAD_STACK_BYTES)
        .build()?;
    runtime.block_on(lina_lsp::serve(tokio::io::stdin(), tokio::io::stdout()));
    // After `exit`, the thread reading stdin may still be blocked in a read
    // that never returns while the client keeps the pipe open; do not wait
    // for it, or for analyses still running.
    runtime.shutdown_timeout(Duration::from_millis(200));
    Ok(())
}
