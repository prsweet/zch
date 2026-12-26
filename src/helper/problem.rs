//! Which problem is loaded: received from Competitive Companion, opened
//! by `zch send`, and the replies `zch send` prints.

use super::*;
use crate::core::case_store::{ImportKind, Location};

impl Helper {
    /// Handle an externally triggered command (HTTP / Zed task). The result is
    /// reported back to the caller so `zch send` can print a real reason.
    pub fn external_command(
        &mut self,
        file: Option<PathBuf>,
        action: RunAction,
    ) -> (Option<PassingCommand>, Result<String, String>) {
        if let Some(file) = file {
            // Asking again for the file that is running means "start over":
            // its code has probably just been fixed.
            if self.running && action == RunAction::Run && self.is_active(&file) {
                self.cancel_run();
            }
            if let Err(error) = self.set_active_from_file(&file) {
                return (None, Err(error));
            }
        }
        match action {
            RunAction::Run => match self.begin_run(None) {
                Ok(command) => {
                    let message = if matches!(
                        command,
                        PassingCommand::ToRunner(RunnerCommand::Interact { .. })
                    ) {
                        "interactive session started".to_string()
                    } else {
                        let cases = self.tc_list.testcases.len();
                        format!("running {cases} case{}", if cases == 1 { "" } else { "s" })
                    };
                    (Some(command), Ok(message))
                }
                Err(refusal) => {
                    self.status.warn(refusal.message());
                    (None, Err(refusal.message().to_string()))
                }
            },
            // `zch send` prints the same words the status line shows.
            RunAction::Add => {
                if self.cmd_add() {
                    (None, Ok("added a case — fill it in zch".to_string()))
                } else {
                    (None, Err(self.status_text()))
                }
            }
            RunAction::Edit => {
                if self.cmd_edit() {
                    (None, Ok("editing cases in zch".to_string()))
                } else {
                    (None, Err(self.status_text()))
                }
            }
            RunAction::Submit => {
                self.cmd_submit();
                if self.pending_submit.is_some() {
                    (None, Ok("confirm the submission in zch".to_string()))
                } else {
                    (None, Err(self.status_text()))
                }
            }
        }
    }

    pub(super) fn status_text(&self) -> String {
        self.status.text().unwrap_or("refused").to_string()
    }

    // ------------------------------------------------------------------
    // Problem lifecycle
    // ------------------------------------------------------------------

    /// Wire in a freshly received Competitive Companion problem. Returns the
    /// source file's path so the caller can open it in the editor.
    pub fn new_problem(&mut self, received: ActiveProblem) -> Option<PathBuf> {
        let folder = self.dir_terminal.cur_dir.clone();
        let import = match self.fs_ops.import_problem(received, &folder) {
            Ok(import) => import,
            Err(e) => {
                self.status
                    .error(format!("cannot create the source file — {e}"));
                return None;
            }
        };
        let problem = import.problem;
        let code_path = problem.code_file.clone();
        let count = problem.test_cases.len();
        let already_here = matches!(import.kind, ImportKind::AlreadyHere { .. });

        if already_here && self.is_active(&code_path) {
            // It is on screen already: keep the verdicts and any edit that is
            // not saved yet, and only take over what the import filled in.
            if let Some(active) = &mut self.active_problem {
                active.original = problem.original;
                active.url = problem.url;
                active.time_limit = problem.time_limit;
            }
        } else {
            // The config sheet closes without saving, so its preview goes too.
            if matches!(self.input_mode, InputMode::Config) {
                self.config_menu.revert_preview();
            }
            self.attach_problem(problem);
            self.input_mode = InputMode::Normal;
        }

        let cases = format!("{count} case{}", if count == 1 { "" } else { "s" });
        match (import.save_error, import.kind) {
            // The header already names the problem.
            (Some(e), _) => self.status.error(format!("cases not saved — {e}")),
            (None, _) if import.name_was_taken => self.status.info(format!(
                "another problem has this name · saved as {}",
                file_name(&code_path)
            )),
            (None, ImportKind::Received) => self.status.success(match count {
                0 => "received · no samples, r runs it live".to_string(),
                1 => "received · 1 sample".to_string(),
                n => format!("received · {n} samples"),
            }),
            (None, ImportKind::KeptOld) => {
                self.status.success(format!("received · kept your {cases}"));
            }
            (
                None,
                ImportKind::AlreadyHere {
                    samples_changed: true,
                },
            ) => self
                .status
                .info(format!("the site's samples changed · kept your {cases}")),
            (None, ImportKind::AlreadyHere { .. }) => {
                self.status.success(format!(
                    "already here · opened {} · {cases}",
                    file_name(&code_path)
                ));
            }
        }
        Some(code_path)
    }

    /// Whether `file` is the source file of the loaded problem, whatever path
    /// it was reached by.
    fn is_active(&self, file: &Path) -> bool {
        self.active_problem.as_ref().is_some_and(|problem| {
            problem.code_file.file_name() == file.file_name()
                && Location::of(&problem.code_file) == Location::of(file)
        })
    }

    pub(super) fn set_active_from_file(&mut self, file: &Path) -> Result<(), String> {
        if !file.exists() {
            let message = format!("file not found — {}", file.display());
            self.status.error(message.clone());
            return Err(message);
        }

        if self.is_active(file) {
            // What is on screen is newer than what is saved, so it stays. The
            // checker can only be set in the saved file, so it is read again.
            if let Some(entry) = self.fs_ops.load_entry(&Location::of(file))
                && let Some(active) = &mut self.active_problem
            {
                active.checker = entry.problem.checker;
            }
            return Ok(());
        }

        let (problem, save_error) = self.fs_ops.open_cases(file);
        self.attach_problem(problem);
        if let Some(e) = save_error {
            self.status.error(format!("cases not saved — {e}"));
        }
        Ok(())
    }

    /// Make `problem` current, replacing the previous cases and retiring any
    /// in-flight run. Shared by receiver payloads and `zch send`.
    pub(super) fn attach_problem(&mut self, problem: ActiveProblem) {
        // Edits to the problem being replaced are kept, not dropped.
        if matches!(self.input_mode, InputMode::Editing) {
            self.finish_editing();
        }
        self.stop_session();
        self.session = None;
        // The revert sheet was about the previous problem's cases.
        if matches!(
            self.input_mode,
            InputMode::Session | InputMode::ConfirmRevert
        ) {
            self.input_mode = InputMode::Normal;
        }
        self.show_cases(&problem.test_cases);
        self.active_problem = Some(problem);
        self.adding_case = false;
        self.cancel_run();
        // A new problem starts on a clean status line; the previous run's
        // result no longer describes what is on screen.
        self.status.clear();
        self.motion.problem_changed();
        self.dirty = true;
    }

    /// An error from a background worker (the listener, a payload).
    pub fn set_error(&mut self, message: String) {
        self.status.error(message);
    }

    /// The problem listener could not start; the splash says so.
    pub fn listener_down(&mut self, reason: String) {
        self.listener = Listener::Down(reason.clone());
        self.status.error(reason);
    }
}

fn file_name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name().unwrap_or_default().to_string_lossy()
}
