//! MCP-safe bounded subprocess runner (`ffmpeg`, `ffprobe`, `blender`).
//!
//! Guarantees three load-bearing invariants across every child process spawned by
//! `imaginarium-core`:
//! 1. **Never inherit parent `stdin` (FD 0):** `.stdin(Stdio::null())` (plus automatic
//!    `"-nostdin"` on `ffmpeg`) so child processes can never steal bytes off `imaginarium-mcp`'s
//!    NDJSON JSON-RPC stdio pipe (`D4`).
//! 2. **Concurrent pipe draining:** `stdout` and `stderr` are drained concurrently on dedicated
//!    reader threads with explicit byte caps so >64 KB child outputs never deadlock Linux pipes.
//! 3. **Bounded wall-clock timeout + RAII kill-on-drop:** hung processes are terminated (`SIGKILL`)
//!    and reaped cleanly on timeout, early `?` error, or panic unwind.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};

/// Default stdout cap for metadata/encode commands (64 MiB).
pub const DEFAULT_MAX_STDOUT_BYTES: u64 = 64 * 1024 * 1024;
/// Large stdout cap for raw PCM/WAV audio decode pipes (512 MiB).
pub const PCM_MAX_STDOUT_BYTES: u64 = 512 * 1024 * 1024;
/// Default stderr cap for diagnostic capture (4 MiB).
pub const DEFAULT_MAX_STDERR_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug)]
pub struct BoundedCommandOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

struct ChildKillGuard(Option<Child>);

impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Spawn `program` with `Stdio::null()` stdin, drain `stdout` and `stderr` concurrently up to
/// `max_stdout_bytes` / `max_stderr_bytes`, and kill + reap if `timeout` elapses.
pub fn run_command_bounded<I, S>(
    program: &str,
    args: I,
    timeout: Duration,
    max_stdout_bytes: u64,
    max_stderr_bytes: u64,
) -> Result<BoundedCommandOutput>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::other(format!("spawn {program}: {e}")))?;

    let mut guard = ChildKillGuard(Some(child));
    let child_ref = guard.0.as_mut().expect("child present");

    let out_handle = child_ref.stdout.take().map(|out_pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out_pipe.take(max_stdout_bytes).read_to_end(&mut buf);
            buf
        })
    });
    let err_handle = child_ref.stderr.take().map(|err_pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err_pipe.take(max_stderr_bytes).read_to_end(&mut buf);
            buf
        })
    });

    let start = Instant::now();
    let status = loop {
        match guard.0.as_mut().expect("child present").try_wait() {
            Ok(Some(st)) => {
                // Child already exited; disarm kill-on-drop.
                let _ = guard.0.take();
                break st;
            }
            Ok(None) if start.elapsed() >= timeout => {
                if let Some(mut c) = guard.0.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                return Err(Error::other(format!(
                    "{program} timed out after {}s",
                    timeout.as_secs()
                )));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(Error::other(format!("wait {program}: {e}"))),
        }
    };

    let stdout = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();

    Ok(BoundedCommandOutput {
        status,
        stdout,
        stderr,
    })
}

/// Run `ffmpeg` with `-nostdin` + `Stdio::null()` guaranteed and a wall-clock `timeout`.
pub fn run_ffmpeg_bounded<I, S>(
    args: I,
    timeout: Duration,
    max_stdout_bytes: u64,
) -> Result<BoundedCommandOutput>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let raw: Vec<OsString> = args
        .into_iter()
        .map(|s| s.as_ref().to_os_string())
        .collect();
    let needs_nostdin = !matches!(
        raw.first().and_then(|a| a.to_str()),
        Some("-nostdin" | "-version")
    );
    let mut final_args = Vec::with_capacity(raw.len() + usize::from(needs_nostdin));
    if needs_nostdin {
        final_args.push(OsString::from("-nostdin"));
    }
    final_args.extend(raw);
    run_command_bounded(
        "ffmpeg",
        final_args,
        timeout,
        max_stdout_bytes,
        DEFAULT_MAX_STDERR_BYTES,
    )
}

/// Run `ffprobe` with `Stdio::null()` guaranteed and a wall-clock `timeout`.
pub fn run_ffprobe_bounded<I, S>(args: I, timeout: Duration) -> Result<BoundedCommandOutput>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_command_bounded(
        "ffprobe",
        args,
        timeout,
        DEFAULT_MAX_STDOUT_BYTES,
        DEFAULT_MAX_STDERR_BYTES,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_runner_kills_command_exceeding_timeout() {
        let res = run_command_bounded("sleep", ["5"], Duration::from_millis(120), 1024, 1024);
        let err = res
            .expect_err("sleep 5 must time out after 120ms")
            .to_string();
        assert!(err.contains("timed out"), "unexpected error: {err}");
    }
}
