//! The runner thread: compiles solutions, runs them, and reports back.
//!
//! It never touches UI state. Commands arrive on one channel, and every
//! phase, verdict and session chunk leaves as a message for the UI. The work
//! is split by concern:
//!
//! | module        | owns                                                 |
//! |---------------|------------------------------------------------------|
//! | `compile`     | compiling, and the cache that skips it               |
//! | `execute`     | running one case under its limits, time and memory   |
//! | `judge`       | turning an execution into a verdict, crash hints     |
//! | `session`     | interactive programs on a pseudo-terminal            |
//! | `text_filter` | terminal bytes to plain text for sessions            |
//!
//! This file owns the thread itself, the state kept between runs, and
//! `run_streaming`, which takes one run through compile, execute and judge.

mod compile;
mod execute;
mod judge;
mod session;
#[cfg(test)]
mod test_support;
mod text_filter;

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

pub use session::{kill_live_session, kill_session_group};

use compile::{Compile, compile};
use execute::{OUTPUT_LIMIT_BYTES, run_single};
use judge::judge;
use session::{SessionChannels, run_interactive};

use crate::core::{
    ActiveProblem, HelperCommand, PassingCommand, RunnerCommand, Verdict, fs_ops::FsOps,
};

/// State the runner keeps between runs.
#[derive(Default)]
struct RunnerState {
    /// `<compiler> --version` output, so a compiler upgrade invalidates the
    /// cached binaries. Asked once per compiler per session.
    compiler_ids: HashMap<String, String>,
}

pub fn spawn_runner(main_tx: Sender<PassingCommand>, fs_ops: FsOps) -> Sender<RunnerCommand> {
    let (tx, rx) = channel::<RunnerCommand>();
    thread::spawn(move || {
        let mut cache = RunnerState::default();
        while let Ok(command) = rx.recv() {
            match command {
                RunnerCommand::RunCode {
                    problem,
                    only,
                    run_id,
                    cancel,
                } => run_streaming(
                    &problem, only, run_id, &fs_ops, &main_tx, &mut cache, &cancel,
                ),
                RunnerCommand::Interact {
                    problem,
                    session_id,
                    cancel,
                    input,
                    pgid,
                } => run_interactive(
                    &problem,
                    session_id,
                    &fs_ops,
                    &main_tx,
                    &mut cache,
                    SessionChannels {
                        cancel,
                        input,
                        pgid,
                    },
                ),
            }
        }
    });
    tx
}

/// Compiles once (when the source or flags changed), then streams every verdict
/// to the UI as soon as the case finishes. With `only`, the others are neither
/// run nor reported; a case keeps its own index either way.
fn run_streaming(
    problem: &ActiveProblem,
    only: Option<usize>,
    run_id: u64,
    fs_ops: &FsOps,
    tx: &Sender<PassingCommand>,
    cache: &mut RunnerState,
    cancel: &AtomicBool,
) {
    let (config, _) = fs_ops.load_config();
    let toolchain = config.toolchain_for(&problem.code_file);
    let checker = problem
        .checker
        .clone()
        .unwrap_or_else(|| config.checker.clone());
    let case_count = problem.test_cases.len().max(1);
    let wanted = |index: &usize| only.is_none_or(|only| only == *index);
    let started = Instant::now();
    let cancelled = || cancel.load(Ordering::SeqCst);
    let finish = || {
        let _ = tx.send(PassingCommand::ToHelper(HelperCommand::RunFinished {
            run_id,
            elapsed_ms: started.elapsed().as_millis(),
        }));
    };

    if cancelled() {
        finish();
        return;
    }

    let phase = |message: String| {
        let _ = tx.send(PassingCommand::ToHelper(HelperCommand::RunPhase {
            run_id,
            message,
        }));
    };

    let compiles = toolchain
        .language
        .compile_cmd(
            &problem.code_file,
            &fs_ops.binary_dir.join(&problem.name),
            &toolchain.flags,
        )
        .is_some();
    if compiles {
        phase("compiling…".to_string());
    }

    match compile(problem, &toolchain, fs_ops, cache, cancel) {
        Err(error) => {
            for index in (0..case_count).filter(wanted) {
                let sent = tx.send(PassingCommand::ToHelper(HelperCommand::CaseResult {
                    run_id,
                    index,
                    verdict: Verdict::CompilationError {
                        error: error.clone(),
                    },
                }));
                if sent.is_err() {
                    return;
                }
            }
            finish();
            return;
        }
        Ok(Compile::Cancelled) => {
            finish();
            return;
        }
        Ok(Compile::Compiled(took)) => phase(format!("compiled in {}ms", took.as_millis())),
        Ok(Compile::Skipped) => phase("sources unchanged — compile skipped".to_string()),
        Ok(Compile::NotNeeded) => {}
    }

    let binary_path = fs_ops.binary_dir.join(&problem.name);
    let (program, args) = toolchain.language.run_cmd(&problem.code_file, &binary_path);
    let time_limit = Duration::from_millis(config.time_limit_ms(problem));

    let cases = problem.test_cases.iter().enumerate();
    for (index, tc) in cases.filter(|(index, _)| wanted(index)) {
        if cancelled() {
            finish();
            return;
        }
        phase(format!("running case {}/{}…", index + 1, case_count));
        let Some(execution) = run_single(
            &program,
            &args,
            &tc.input,
            time_limit,
            OUTPUT_LIMIT_BYTES,
            cancel,
        ) else {
            finish();
            return;
        };
        let verdict = judge(
            execution,
            &tc.input,
            &tc.expected_output,
            &checker,
            time_limit,
            &fs_ops.binary_dir,
        );
        let sent = tx.send(PassingCommand::ToHelper(HelperCommand::CaseResult {
            run_id,
            index,
            verdict,
        }));
        if sent.is_err() {
            return;
        }
    }

    finish();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{test_support::collect_run, *};
    use crate::core::{Language, ReceivingTestCase, UserConfig};

    #[test]
    fn streams_results_before_the_run_finishes() {
        let root = std::env::temp_dir().join(format!("zcph_runner_stream_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Python,
            extra_flags: vec![],
            ..Default::default()
        }));

        let code_file = root.join("Slow.py");
        std::fs::write(
            &code_file,
            "import time\nx = int(input())\nif x == 2:\n    time.sleep(0.8)\nprint(x)\n",
        )
        .unwrap();

        let problem = ActiveProblem {
            name: "Slow".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: vec![
                ReceivingTestCase {
                    input: "1".into(),
                    expected_output: "1".into(),
                },
                ReceivingTestCase {
                    input: "2".into(),
                    expected_output: "2".into(),
                },
            ],
            code_file,
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);
        runner_tx
            .send(RunnerCommand::RunCode {
                problem,
                only: None,
                run_id: 7,
                cancel: Arc::new(AtomicBool::new(false)),
            })
            .unwrap();

        let start = Instant::now();
        let mut first_case_at = None;
        let mut finished_at = None;
        while let Ok(message) = main_rx.recv_timeout(Duration::from_secs(5)) {
            if let PassingCommand::ToHelper(command) = message {
                match command {
                    HelperCommand::CaseResult {
                        run_id: 7,
                        index: 0,
                        ..
                    } => {
                        first_case_at = Some(start.elapsed());
                    }
                    HelperCommand::RunFinished { run_id: 7, .. } => {
                        finished_at = Some(start.elapsed());
                        break;
                    }
                    _ => {}
                }
            }
        }

        let first = first_case_at.expect("first case should stream");
        let finished = finished_at.expect("run should finish");
        assert!(
            first < Duration::from_millis(500),
            "first result took {first:?}"
        );
        assert!(
            finished > Duration::from_millis(700),
            "run finished too early: {finished:?}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cancellation_kills_a_hung_case() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }

        let root = std::env::temp_dir().join(format!("zcph_runner_cancel_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Python,
            extra_flags: vec![],
            ..Default::default()
        }));

        let code_file = root.join("Hang.py");
        std::fs::write(&code_file, "while True:\n    pass\n").unwrap();
        let problem = ActiveProblem {
            name: "Hang".into(),
            url: String::new(),
            time_limit: 10_000,
            test_cases: vec![ReceivingTestCase {
                input: String::new(),
                expected_output: String::new(),
            }],
            code_file,
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);
        let cancel = Arc::new(AtomicBool::new(false));
        runner_tx
            .send(RunnerCommand::RunCode {
                problem,
                only: None,
                run_id: 9,
                cancel: cancel.clone(),
            })
            .unwrap();

        thread::sleep(Duration::from_millis(150));
        let stopped_at = Instant::now();
        cancel.store(true, Ordering::SeqCst);

        let mut finished = false;
        while let Ok(message) = main_rx.recv_timeout(Duration::from_secs(2)) {
            if let PassingCommand::ToHelper(HelperCommand::RunFinished { run_id: 9, .. }) = message
            {
                finished = true;
                break;
            }
        }
        assert!(finished, "the runner should acknowledge cancellation");
        assert!(
            stopped_at.elapsed() < Duration::from_secs(1),
            "cancellation took {:?}",
            stopped_at.elapsed()
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn python_files_run_as_python_whatever_is_selected() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("zcph_runner_ext_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        // C++ is selected, but the file is Python.
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Cpp,
            extra_flags: vec!["-O2".into()],
            ..Default::default()
        }));
        let code_file = root.join("Echo.py");
        std::fs::write(&code_file, "print(int(input()) * 2)\n").unwrap();
        let problem = ActiveProblem {
            name: "Echo".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: vec![ReceivingTestCase {
                input: "21".into(),
                expected_output: "42".into(),
            }],
            code_file,
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);
        runner_tx
            .send(RunnerCommand::RunCode {
                problem,
                only: None,
                run_id: 1,
                cancel: Arc::new(AtomicBool::new(false)),
            })
            .unwrap();
        let (phases, verdicts) = collect_run(&main_rx, 1, Duration::from_secs(20));
        assert!(
            !phases.iter().any(|p| p.contains("compil")),
            "Python must not be compiled: {phases:?}"
        );
        assert!(
            matches!(
                verdicts.first(),
                Some(Verdict::Success { accepted: true, .. })
            ),
            "{verdicts:?}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
