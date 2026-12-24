//! Running one case: limits, cancellation, CPU time and peak memory.

use std::{
    io::Read,
    process::ExitStatus,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
#[cfg(unix)]
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::{
        Arc,
        mpsc::{RecvTimeoutError, channel},
    },
};

#[cfg(not(unix))]
use super::compile::{POLL_INTERVAL, command, stop};
#[cfg(unix)]
use super::session::kill_session_group;

/// How often a running case checks for cancel / output limit / hard cap.
const WATCH_INTERVAL: Duration = Duration::from_millis(5);
/// A case printing more than this is stopped with "output limit exceeded".
pub(super) const OUTPUT_LIMIT_BYTES: usize = 64 * 1024 * 1024;
/// stderr is for debugging; anything past this is read and dropped.
const STDERR_LIMIT_BYTES: usize = 1024 * 1024;
/// A TLE case keeps running up to this multiple of the limit, so the report
/// can say how slow it really was instead of only "over the limit".
const HARD_LIMIT_FACTOR: u32 = 2;

/// What happened to one execution, before it is judged.
#[derive(Debug)]
pub(super) enum Execution {
    Exited {
        status: ExitStatus,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
        /// CPU time capped by wall time: judges count CPU, but a JVM's GC
        /// and JIT threads can burn more CPU than wall time passes.
        time: Duration,
        memory_kb: Option<u64>,
    },
    /// Still running at the hard cap and killed; `time` is wall time.
    Killed {
        time: Duration,
        stdout: Vec<u8>,
    },
    OutputLimit {
        limit: usize,
    },
    FailedToStart(String),
}

/// Read a pipe into memory up to `limit` bytes. With `overflow`, crossing
/// the limit raises the flag and stops reading (the case gets killed);
/// without it the rest is drained and dropped, so the child never blocks.
fn read_limited<R: Read>(mut reader: R, limit: usize, overflow: Option<&AtomicBool>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let room = limit.saturating_sub(out.len());
                if n > room {
                    out.extend_from_slice(&buf[..room]);
                    if let Some(flag) = overflow {
                        flag.store(true, Ordering::SeqCst);
                        break;
                    }
                } else {
                    out.extend_from_slice(&buf[..n]);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    out
}

/// Run one case. Returns `None` only when cancelled.
#[cfg(unix)]
pub(super) fn run_single(
    program: &str,
    args: &[String],
    input: &str,
    time_limit: Duration,
    output_limit: usize,
    cancel: &AtomicBool,
) -> Option<Execution> {
    use std::os::unix::process::{CommandExt, ExitStatusExt};

    if cancel.load(Ordering::SeqCst) {
        return None;
    }

    let mut stdin_bytes = input.as_bytes().to_vec();
    if !stdin_bytes.is_empty() && !stdin_bytes.ends_with(b"\n") {
        stdin_bytes.push(b'\n');
    }

    let start = Instant::now();
    // Own process group, so a kill also takes down anything it spawned.
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            return Some(Execution::FailedToStart(format!(
                "failed to start {program}: {e}"
            )));
        }
    };
    let pid = child.id() as i32;

    // A child that never reads stdin must not block us, so feed it from a
    // thread; the write fails with EPIPE once the child is gone.
    let stdin = child.stdin.take();
    let writer = thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(&stdin_bytes);
        }
    });
    let overflow = Arc::new(AtomicBool::new(false));
    let stdout = child.stdout.take();
    let stdout_overflow = overflow.clone();
    let stdout_reader = thread::spawn(move || {
        stdout
            .map(|pipe| read_limited(pipe, output_limit, Some(&stdout_overflow)))
            .unwrap_or_default()
    });
    let stderr = child.stderr.take();
    let stderr_reader = thread::spawn(move || {
        stderr
            .map(|pipe| read_limited(pipe, STDERR_LIMIT_BYTES, None))
            .unwrap_or_default()
    });

    // wait4 blocks on its own thread and reports the exact exit moment plus
    // the child's resource usage; this thread only watches the limits.
    let (wait_tx, wait_rx) = channel();
    thread::spawn(move || {
        let result = wait_with_usage(pid);
        let _ = wait_tx.send((result, Instant::now()));
    });

    let hard_limit = time_limit * HARD_LIMIT_FACTOR;
    enum Stop {
        Exited(std::io::Result<(i32, libc::rusage)>, Instant),
        Cancelled,
        OutputLimit,
        HardLimit,
    }
    let stop = loop {
        match wait_rx.recv_timeout(WATCH_INTERVAL) {
            Ok((result, at)) => break Stop::Exited(result, at),
            Err(RecvTimeoutError::Timeout) => {
                if cancel.load(Ordering::SeqCst) {
                    break Stop::Cancelled;
                }
                if overflow.load(Ordering::SeqCst) {
                    break Stop::OutputLimit;
                }
                if start.elapsed() >= hard_limit {
                    break Stop::HardLimit;
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                break Stop::Exited(
                    Err(std::io::Error::other("lost track of the process")),
                    Instant::now(),
                );
            }
        }
    };

    // Whatever the outcome, nothing from this case may outlive it: leftover
    // group members would also keep the pipes (and the readers) open.
    kill_session_group(pid);
    if !matches!(stop, Stop::Exited(..)) {
        let _ = wait_rx.recv();
    }
    let killed_at = start.elapsed();
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    let _ = writer.join();
    drop(child);

    Some(match stop {
        Stop::Cancelled => return None,
        Stop::OutputLimit => Execution::OutputLimit {
            limit: output_limit,
        },
        Stop::HardLimit => Execution::Killed {
            time: killed_at,
            stdout,
        },
        Stop::Exited(Err(error), _) => {
            Execution::FailedToStart(format!("failed to read process status: {error}"))
        }
        Stop::Exited(Ok((raw_status, usage)), exited_at) => {
            // A flood that ended before the watcher saw the flag is still OLE.
            if overflow.load(Ordering::SeqCst) {
                Execution::OutputLimit {
                    limit: output_limit,
                }
            } else {
                let wall = exited_at.duration_since(start);
                let cpu = timeval(usage.ru_utime) + timeval(usage.ru_stime);
                Execution::Exited {
                    status: ExitStatus::from_raw(raw_status),
                    stdout,
                    stderr,
                    time: cpu.min(wall),
                    memory_kb: max_rss_kb(&usage),
                }
            }
        }
    })
}

/// Blocking `wait4`: the exit status and the child's resource usage.
#[cfg(unix)]
fn wait_with_usage(pid: i32) -> std::io::Result<(i32, libc::rusage)> {
    loop {
        let mut status = 0;
        // SAFETY: both out-pointers are valid for the duration of the call.
        let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
        let result = unsafe { libc::wait4(pid, &mut status, 0, &mut usage) };
        if result == pid {
            return Ok((status, usage));
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(unix)]
fn timeval(value: libc::timeval) -> Duration {
    Duration::from_secs(value.tv_sec.max(0) as u64)
        + Duration::from_micros(value.tv_usec.max(0) as u64)
}

/// Peak resident memory. macOS reports bytes, Linux kilobytes.
#[cfg(unix)]
fn max_rss_kb(usage: &libc::rusage) -> Option<u64> {
    let raw = u64::try_from(usage.ru_maxrss)
        .ok()
        .filter(|&value| value > 0)?;
    Some(if cfg!(target_os = "macos") {
        raw / 1024
    } else {
        raw
    })
}

/// Portable fallback: wall time only, no memory reading.
#[cfg(not(unix))]
pub(super) fn run_single(
    program: &str,
    args: &[String],
    input: &str,
    time_limit: Duration,
    output_limit: usize,
    cancel: &AtomicBool,
) -> Option<Execution> {
    if cancel.load(Ordering::SeqCst) {
        return None;
    }
    let mut stdin = input.to_string();
    if !stdin.is_empty() && !stdin.ends_with('\n') {
        stdin.push('\n');
    }
    let start = Instant::now();
    let handle = match command(program, args)
        .stdin_bytes(stdin.into_bytes())
        .stdout_capture()
        .stderr_capture()
        .unchecked()
        .start()
    {
        Ok(handle) => handle,
        Err(e) => {
            return Some(Execution::FailedToStart(format!(
                "failed to start {program}: {e}"
            )));
        }
    };
    loop {
        match handle.try_wait() {
            Ok(Some(output)) => {
                if output.stdout.len() > output_limit {
                    return Some(Execution::OutputLimit {
                        limit: output_limit,
                    });
                }
                return Some(Execution::Exited {
                    status: output.status,
                    stdout: output.stdout.clone(),
                    stderr: output.stderr.clone(),
                    time: start.elapsed(),
                    memory_kb: None,
                });
            }
            Ok(None) => {
                if cancel.load(Ordering::SeqCst) {
                    stop(&handle);
                    return None;
                }
                if start.elapsed() >= time_limit * HARD_LIMIT_FACTOR {
                    stop(&handle);
                    return Some(Execution::Killed {
                        time: start.elapsed(),
                        stdout: Vec::new(),
                    });
                }
                thread::sleep(POLL_INTERVAL);
            }
            Err(e) => {
                return Some(Execution::FailedToStart(format!(
                    "failed to read process status: {e}"
                )));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::runner::test_support::exec;

    #[cfg(unix)]
    #[test]
    fn endless_output_is_stopped_at_the_limit() {
        let started = Instant::now();
        let execution = exec("yes", 10_000, 1024 * 1024);
        assert!(
            matches!(execution, Execution::OutputLimit { limit } if limit == 1024 * 1024),
            "{execution:?}"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "must not wait for the time limit"
        );
    }
}
