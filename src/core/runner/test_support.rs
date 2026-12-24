//! Helpers shared by the runner's tests.

use std::{
    sync::{atomic::AtomicBool, mpsc::Receiver},
    time::Duration,
};

use super::execute::{Execution, run_single};
use crate::core::{HelperCommand, PassingCommand, Verdict};

pub(super) fn collect_run(
    main_rx: &Receiver<PassingCommand>,
    run_id: u64,
    timeout: Duration,
) -> (Vec<String>, Vec<Verdict>) {
    let mut phases = Vec::new();
    let mut verdicts = Vec::new();
    while let Ok(message) = main_rx.recv_timeout(timeout) {
        if let PassingCommand::ToHelper(command) = message {
            match command {
                HelperCommand::RunPhase {
                    run_id: id,
                    message,
                } if id == run_id => {
                    phases.push(message);
                }
                HelperCommand::CaseResult {
                    run_id: id,
                    verdict,
                    ..
                } if id == run_id => {
                    verdicts.push(verdict);
                }
                HelperCommand::RunFinished { run_id: id, .. } if id == run_id => break,
                _ => {}
            }
        }
    }
    (phases, verdicts)
}

fn sh(script: &str) -> (String, Vec<String>) {
    ("sh".to_string(), vec!["-c".to_string(), script.to_string()])
}

pub(super) fn exec(script: &str, time_limit_ms: u64, output_limit: usize) -> Execution {
    let (program, args) = sh(script);
    run_single(
        &program,
        &args,
        "",
        Duration::from_millis(time_limit_ms),
        output_limit,
        &AtomicBool::new(false),
    )
    .expect("not cancelled")
}
