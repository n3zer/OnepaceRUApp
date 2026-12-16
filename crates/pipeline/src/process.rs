use std::{
    future::Future,
    io,
    process::{ExitStatus, Stdio},
    time::Duration,
};

use thiserror::Error;
use tokio::{
    io::AsyncReadExt,
    process::{ChildStderr, Command},
    time,
};

const TAIL_BYTES: usize = 16 * 1024;

#[derive(Debug)]
pub struct ProcessOutput {
    pub status: ExitStatus,
    pub stderr_tail: String,
}

#[derive(Debug, Error)]
pub enum ProcessError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("process timed out after {timeout:?}; stderr tail: {stderr_tail}")]
    Timeout {
        timeout: Duration,
        stderr_tail: String,
    },
    #[error("process cancelled; stderr tail: {stderr_tail}")]
    Cancelled { stderr_tail: String },
    #[error("process exited with {status}; stderr tail: {stderr_tail}")]
    Exit {
        status: ExitStatus,
        stderr_tail: String,
    },
}

/// Run a command in an isolated process group or Windows job object. Stdin is
/// closed, stdout is discarded, and stderr is drained into a bounded tail.
/// Resolving `cancel` terminates the tree and reaps the child before returning.
pub async fn run_process_with_watchdog(
    mut command: Command,
    timeout: Duration,
    cancel: impl Future<Output = ()>,
) -> Result<ProcessOutput, ProcessError> {
    command.stdin(Stdio::null()).stdout(Stdio::null());
    run_process_streaming(command, timeout, cancel, |_| {}).await
}

/// Run with the same process-tree watchdog while forwarding each stderr chunk.
/// The caller controls stdin and stdout for machine-readable media data.
pub async fn run_process_streaming(
    mut command: Command,
    timeout: Duration,
    cancel: impl Future<Output = ()>,
    mut on_stderr: impl FnMut(&[u8]),
) -> Result<ProcessOutput, ProcessError> {
    command.stderr(Stdio::piped()).kill_on_drop(true);
    let mut tree = platform::ProcessTree::prepare(&mut command)?;
    let mut child = command.spawn()?;
    if let Err(error) = tree.attach(&child) {
        let _ = child.kill().await;
        return Err(error.into());
    }
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let mut tail = std::collections::VecDeque::with_capacity(TAIL_BYTES);
    let completed =
        async { tokio::try_join!(child.wait(), drain(&mut stderr, &mut tail, &mut on_stderr)) };
    let outcome = tokio::select! {
        biased;
        result = completed => Some(result),
        _ = cancel => None,
        _ = time::sleep(timeout) => {
            stop(&mut tree, &mut child, &mut stderr, &mut tail, &mut on_stderr).await?;
            return Err(ProcessError::Timeout { timeout, stderr_tail: render(tail) });
        }
    };
    match outcome {
        Some(Ok((status, ()))) => {
            tree.exited();
            let stderr_tail = render(tail);
            if status.success() {
                Ok(ProcessOutput {
                    status,
                    stderr_tail,
                })
            } else {
                Err(ProcessError::Exit {
                    status,
                    stderr_tail,
                })
            }
        }
        Some(Err(error)) => {
            stop(
                &mut tree,
                &mut child,
                &mut stderr,
                &mut tail,
                &mut on_stderr,
            )
            .await?;
            Err(error.into())
        }
        None => {
            stop(
                &mut tree,
                &mut child,
                &mut stderr,
                &mut tail,
                &mut on_stderr,
            )
            .await?;
            Err(ProcessError::Cancelled {
                stderr_tail: render(tail),
            })
        }
    }
}

async fn stop(
    tree: &mut platform::ProcessTree,
    child: &mut tokio::process::Child,
    stderr: &mut ChildStderr,
    tail: &mut std::collections::VecDeque<u8>,
    on_stderr: &mut impl FnMut(&[u8]),
) -> io::Result<()> {
    let killed = tree.terminate();
    if killed.is_err() {
        let _ = child.start_kill();
    }
    child.wait().await?;
    // A descendant can hold the pipe briefly while the OS tears down the group.
    let _ = time::timeout(Duration::from_secs(1), drain(stderr, tail, on_stderr)).await;
    killed
}

async fn drain(
    stderr: &mut ChildStderr,
    tail: &mut std::collections::VecDeque<u8>,
    on_stderr: &mut impl FnMut(&[u8]),
) -> io::Result<()> {
    let mut chunk = [0; 4096];
    loop {
        let n = stderr.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        let excess = (tail.len() + n).saturating_sub(TAIL_BYTES);
        tail.drain(..excess);
        tail.extend(&chunk[..n]);
        on_stderr(&chunk[..n]);
    }
}

fn render(mut tail: std::collections::VecDeque<u8>) -> String {
    String::from_utf8_lossy(tail.make_contiguous()).into_owned()
}

#[cfg(unix)]
#[path = "process/unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "process/windows.rs"]
mod platform;

#[cfg(test)]
#[path = "process/tests.rs"]
mod tests;
