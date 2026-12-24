//! Turns what an execution did into a verdict the UI can show.

use std::{
    path::Path,
    process::{ExitStatus, Output},
    time::Duration,
};

use super::execute::Execution;
use crate::core::{Checker, Verdict, checker};

/// Turn an execution into a verdict: limits first, then the checker.
pub(super) fn judge(
    execution: Execution,
    input: &str,
    expected: &str,
    checker: &Checker,
    time_limit: Duration,
    scratch: &Path,
) -> Verdict {
    let lossy = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    match execution {
        Execution::FailedToStart(error) => Verdict::RuntimeError {
            error,
            stdout: String::new(),
        },
        Execution::OutputLimit { limit } => Verdict::OutputLimitExceeded { limit },
        Execution::Killed { time, stdout } => Verdict::TimeLimitExceeded {
            time: time.as_millis(),
            limit: time_limit.as_millis(),
            killed: true,
            stdout: lossy(&stdout),
        },
        Execution::Exited {
            status,
            stdout,
            stderr,
            time,
            memory_kb,
        } => {
            if time > time_limit {
                return Verdict::TimeLimitExceeded {
                    time: time.as_millis(),
                    limit: time_limit.as_millis(),
                    killed: false,
                    stdout: lossy(&stdout),
                };
            }
            if !status.success() {
                return Verdict::RuntimeError {
                    error: describe_failure(status, &lossy(&stderr)),
                    stdout: lossy(&stdout),
                };
            }
            let outcome = checker::check(checker, input, expected, &lossy(&stdout), scratch);
            Verdict::Success {
                output: Output {
                    status,
                    stdout,
                    stderr,
                },
                time: time.as_millis(),
                memory_kb,
                accepted: outcome.accepted,
                note: outcome.note,
            }
        }
    }
}

/// stderr plus a plain-language reading of the exit status.
fn describe_failure(status: ExitStatus, stderr: &str) -> String {
    let reason = match exit_signal(status) {
        Some(signal) => {
            let (name, hint) = signal_hint(signal);
            match hint {
                Some(hint) => format!("killed by {name} — {hint}"),
                None => format!("killed by {name}"),
            }
        }
        None => match status.code() {
            Some(code) => format!("exited with code {code}"),
            None => format!("exited with {status}"),
        },
    };
    let stderr = stderr.trim_end();
    if stderr.is_empty() {
        reason
    } else {
        format!("{stderr}\n{reason}")
    }
}

#[cfg(unix)]
fn exit_signal(status: ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}

#[cfg(not(unix))]
fn exit_signal(_status: ExitStatus) -> Option<i32> {
    None
}

#[cfg(unix)]
fn signal_hint(signal: i32) -> (String, Option<&'static str>) {
    const STACK_HINT: &str = if cfg!(target_os = "macos") {
        "invalid memory access: an out-of-bounds index, a null/dangling pointer, or a stack \
         overflow from deep recursion (macOS gives the main thread only 8 MB of stack; add \
         -Wl,-stack_size,0x10000000 to your flags for 256 MB)"
    } else {
        "invalid memory access: an out-of-bounds index, a null/dangling pointer, or a stack \
         overflow from deep recursion (try `ulimit -s unlimited`)"
    };
    let (name, hint) = match signal {
        libc::SIGSEGV => ("SIGSEGV", Some(STACK_HINT)),
        libc::SIGBUS => ("SIGBUS", Some(STACK_HINT)),
        libc::SIGFPE => (
            "SIGFPE",
            Some("arithmetic error: integer division or modulo by zero (or INT_MIN / -1)"),
        ),
        libc::SIGABRT => (
            "SIGABRT",
            Some(
                "aborted: a failed assert, an uncaught exception (bad_alloc, out_of_range \
                 from .at(), …), or a sanitizer / _GLIBCXX_DEBUG check",
            ),
        ),
        libc::SIGILL => (
            "SIGILL",
            Some(
                "illegal instruction: usually undefined behaviour, e.g. a non-void function \
                 that falls off its end without returning",
            ),
        ),
        libc::SIGKILL => (
            "SIGKILL",
            Some("killed from outside, often for running out of memory"),
        ),
        libc::SIGPIPE => ("SIGPIPE", None),
        _ => return (format!("signal {signal}"), None),
    };
    (name.to_string(), hint)
}

#[cfg(not(unix))]
fn signal_hint(signal: i32) -> (String, Option<&'static str>) {
    (format!("signal {signal}"), None)
}

#[cfg(test)]
mod tests {
    use std::{process::Command, time::Instant};

    use super::*;
    use crate::core::runner::{execute::OUTPUT_LIMIT_BYTES, test_support::exec};

    fn verdict_of(execution: Execution, expected: &str, time_limit_ms: u64) -> Verdict {
        judge(
            execution,
            "",
            expected,
            &Checker::Tokens,
            Duration::from_millis(time_limit_ms),
            &std::env::temp_dir(),
        )
    }

    #[cfg(unix)]
    #[test]
    fn slow_cases_report_how_slow_they_were() {
        // Finished, but over the limit: the real time is reported, and even a
        // correct answer is TLE.
        let finished = Execution::Exited {
            status: Command::new("true").status().unwrap(),
            stdout: b"42\n".to_vec(),
            stderr: Vec::new(),
            time: Duration::from_millis(1340),
            memory_kb: None,
        };
        match verdict_of(finished, "42", 1000) {
            Verdict::TimeLimitExceeded {
                time,
                limit,
                killed,
                ..
            } => {
                assert_eq!((time, limit, killed), (1340, 1000, false));
            }
            other => panic!("expected TLE, got {other:?}"),
        }

        // A hang is stopped at twice the limit.
        let started = Instant::now();
        match verdict_of(exec("sleep 30", 200, OUTPUT_LIMIT_BYTES), "", 200) {
            Verdict::TimeLimitExceeded { killed, time, .. } => {
                assert!(killed);
                assert!(time >= 400, "{time}");
            }
            other => panic!("expected TLE, got {other:?}"),
        }
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn crashes_name_the_signal_and_keep_partial_output() {
        match verdict_of(
            exec("echo partial; kill -SEGV $$", 2000, OUTPUT_LIMIT_BYTES),
            "",
            2000,
        ) {
            Verdict::RuntimeError { error, stdout } => {
                assert!(error.contains("SIGSEGV"), "{error}");
                assert!(error.contains("stack"), "{error}");
                assert_eq!(stdout.trim(), "partial");
            }
            other => panic!("expected RE, got {other:?}"),
        }
        match verdict_of(
            exec("echo oops >&2; exit 3", 2000, OUTPUT_LIMIT_BYTES),
            "",
            2000,
        ) {
            Verdict::RuntimeError { error, .. } => {
                assert!(error.contains("oops"), "{error}");
                assert!(error.contains("exited with code 3"), "{error}");
            }
            other => panic!("expected RE, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn successful_runs_are_judged_and_measured() {
        match verdict_of(exec("echo '1   2'", 2000, OUTPUT_LIMIT_BYTES), "1 2", 2000) {
            Verdict::Success {
                accepted,
                memory_kb,
                ..
            } => {
                assert!(accepted, "token checker ignores spacing");
                assert!(memory_kb.is_some_and(|kb| kb > 0), "{memory_kb:?}");
            }
            other => panic!("expected success, got {other:?}"),
        }
        match verdict_of(exec("echo 3", 2000, OUTPUT_LIMIT_BYTES), "4", 2000) {
            Verdict::Success { accepted, .. } => assert!(!accepted),
            other => panic!("expected success, got {other:?}"),
        }
    }
}
