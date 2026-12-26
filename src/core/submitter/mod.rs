//! Submitting a solution to Codeforces through the user's own Safari session.
//!
//! - [`platform`]: which judge a problem URL belongs to and its submit pages
//! - [`scripts`]: the JavaScript injected into the page (`fill.js`,
//!   `baseline.js`, `result.js`)
//! - [`applescript`]: runs `submit.applescript`, which drives the Safari tab
//! - [`outcome`]: what the script's progress lines and final answer mean

mod applescript;
mod outcome;
mod platform;
mod scripts;

use std::{
    fs,
    sync::mpsc::{Sender, channel},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    core::{
        HelperCommand,
        PassingCommand::{self, ToHelper},
        SubmitConfig, SubmitterCommand,
        fs_ops::url_from_header,
    },
    error::AppError,
};
use applescript::{APP_NAME, run_applescript, safari_installed};
use platform::{Platform, detect_platform};
use scripts::Scripts;

pub use outcome::{Outcome, classify};

pub fn spawn_submitter(main_tx: Sender<PassingCommand>) -> Sender<SubmitterCommand> {
    let (tx, rx) = channel::<SubmitterCommand>();
    thread::spawn(move || {
        while let Ok(SubmitterCommand::SubmitCode { id, config }) = rx.recv() {
            // Each submission runs on its own thread: they progress in parallel
            // instead of waiting behind each other in a queue.
            let main_tx = main_tx.clone();
            thread::spawn(move || {
                let tx = main_tx.clone();
                let result = match submit(&config, move |msg| {
                    let _ = tx.send(ToHelper(HelperCommand::SubmitStatus { id, message: msg }));
                }) {
                    Ok(result) if result.is_empty() => {
                        "ERROR: no response from Safari (tab closed or browser crashed)".to_string()
                    }
                    Ok(result) => result,
                    Err(e) => format!("ERROR: {e}"),
                };
                let _ = main_tx.send(ToHelper(HelperCommand::SubmitFinished { id, result }));
            });
        }
    });
    tx
}

/// Submission details, shown when the TUI asks for confirmation.
#[derive(Debug, Clone)]
pub struct SubmissionInfo {
    pub platform: &'static str,
    pub submit_url: String,
    pub problem_code: String,
    pub language: &'static str,
    pub language_id: String,
    pub file_name: String,
    pub browser: &'static str,
    pub safari_available: bool,
}

pub fn describe(config: &SubmitConfig) -> Result<SubmissionInfo, AppError> {
    plan(config).map(|(info, _)| info)
}

fn plan(config: &SubmitConfig) -> Result<(SubmissionInfo, Platform), AppError> {
    let code = fs::read_to_string(&config.file_path)
        .map_err(|e| AppError::Io(format!("cannot read {}: {e}", config.file_path.display())))?;

    let url = if config.url.is_empty() {
        url_from_header(&code).ok_or_else(|| {
            AppError::ParseError(
                "no problem URL found (receive the problem with Competitive Companion first)"
                    .to_string(),
            )
        })?
    } else {
        config.url.clone()
    };

    let platform = detect_platform(&url).ok_or(AppError::UnsupportedPlatform(url))?;
    let language = config.language;

    let info = SubmissionInfo {
        platform: "Codeforces",
        submit_url: platform.submit_url.clone(),
        problem_code: platform.problem_code.clone(),
        language: language.label(),
        language_id: config.language_id.clone(),
        file_name: config
            .file_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        browser: APP_NAME,
        safari_available: safari_installed(),
    };

    Ok((info, platform))
}

/// Run a full submission, calling `notify` with human-readable progress lines.
/// Used by the TUI submitter worker.
fn submit(
    config: &SubmitConfig,
    notify: impl Fn(String) + Send + Clone + 'static,
) -> Result<String, AppError> {
    let (info, platform) = plan(config)?;

    if !info.safari_available {
        return Err(AppError::Io(
            "Safari not found — silent submissions require Safari".to_string(),
        ));
    }

    let code = fs::read_to_string(&config.file_path)
        .map_err(|e| AppError::Io(format!("cannot read {}: {e}", config.file_path.display())))?;

    let file_stem = config
        .file_path
        .file_stem()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let scripts = Scripts::new(&platform, &code, &config.language_id, &file_stem);

    notify(format!(
        "submitting {} as {}",
        info.file_name, info.language
    ));

    let tag = format!(
        "zch{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    run_applescript(&platform, &scripts, &tag, notify)
}
