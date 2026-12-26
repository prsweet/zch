//! Adding, editing and deleting test cases, and saving them.

use super::*;
use crate::core::{ReceivingTestCase, case_store::same_cases};

impl Helper {
    pub fn cmd_add(&mut self) -> bool {
        if self.active_problem.is_none() {
            self.status.warn(RunRefusal::NoProblem.message());
            return false;
        }
        // Editing mutates cases the runner may still be writing to — retire the run.
        self.cancel_run();
        self.stop_session();
        self.input_mode = InputMode::Editing;
        self.adding_case = true;
        self.tc_list.add_tc();
        self.expand_all_cases();
        self.sync_problem_tests();
        true
    }

    pub fn cmd_edit(&mut self) -> bool {
        self.edit_case(0)
    }

    /// Starts editing in the input box of case `index`.
    pub(super) fn edit_case(&mut self, index: usize) -> bool {
        if self.active_problem.is_none() {
            self.status.warn(RunRefusal::NoProblem.message());
            return false;
        }
        if self.tc_list.testcases.is_empty() {
            self.status
                .warn("no test cases to edit — press a to add one");
            return false;
        }
        self.cancel_run();
        self.input_mode = InputMode::Editing;
        self.adding_case = false;
        self.tc_list.focus_case(index);
        self.expand_all_cases();
        true
    }

    /// `x` enters delete mode: the focused case is highlighted, `Tab` picks
    /// another one, `Enter` asks for confirmation, and only that deletes.
    pub fn cmd_delete(&mut self) {
        if self.tc_list.testcases.is_empty() {
            self.status.warn("no test cases to delete");
            return;
        }
        // A stale run must not write verdicts into a list that is about to shift.
        self.cancel_run();
        self.expand_all_cases();
        self.tc_list.active_area = self
            .tc_list
            .active_area
            .min(self.tc_list.testcases.len() - 1);
        self.tc_list.update_scroll();
        self.input_mode = InputMode::DeleteSelect;
    }

    /// Asks about case `index` right away, without picking one first.
    pub(super) fn ask_delete_case(&mut self, index: usize) {
        self.cancel_run();
        self.tc_list.active_area = index;
        self.delete_asked_from = InputMode::Normal;
        self.input_mode = InputMode::ConfirmDelete;
    }

    /// Moves the delete selection by one case, wrapping around.
    pub(super) fn cycle_delete_selection(&mut self, backwards: bool) {
        let total = self.tc_list.testcases.len();
        if total == 0 {
            return;
        }
        self.tc_list.active_area = step_wrapped(self.tc_list.active_area, total, backwards);
        self.tc_list.update_scroll();
    }

    /// The confirmed half of the delete flow.
    pub(super) fn delete_selected_case(&mut self) {
        let total = self.tc_list.testcases.len();
        if total == 0 {
            self.input_mode = InputMode::Normal;
            return;
        }
        let index = self.tc_list.active_area.min(total - 1);
        self.tc_list.testcases.remove(index);
        self.tc_list.active_area = self
            .tc_list
            .active_area
            .min(self.tc_list.testcases.len().saturating_sub(1));
        self.tc_list.active_box = ActiveBox::Input;
        self.tc_list.update_scroll();
        self.input_mode = InputMode::Normal;
        if self.sync_problem_tests() {
            let left = self.tc_list.testcases.len();
            self.status
                .info(format!("deleted case {} · {left} left", index + 1));
        }
    }

    /// The received samples, when they are known and are not what the cases
    /// are now: the only time going back to them does something.
    pub(super) fn originals_to_restore(&self) -> Option<&[ReceivingTestCase]> {
        let problem = self.active_problem.as_ref()?;
        let original = problem.original.as_deref()?;
        (!same_cases(original, &problem.test_cases)).then_some(original)
    }

    /// `o` asks before the original samples replace the user's cases.
    pub fn cmd_revert(&mut self) {
        let Some(problem) = &self.active_problem else {
            self.status.warn(RunRefusal::NoProblem.message());
            return;
        };
        if problem.original.is_none() {
            self.status
                .warn("no originals saved yet — import the problem again");
        } else if self.originals_to_restore().is_none() {
            self.status.info("these are already the original samples");
        } else {
            self.input_mode = InputMode::ConfirmRevert;
        }
    }

    /// The confirmed half of going back to the originals.
    pub(super) fn revert_to_originals(&mut self) {
        self.input_mode = InputMode::Normal;
        let Some(original) = self.originals_to_restore().map(<[_]>::to_vec) else {
            return;
        };
        // The runner must not write verdicts into cases it did not run.
        self.cancel_run();
        self.stop_session();
        self.session = None;
        self.last_run = None;
        self.show_cases(&original);
        if self.sync_problem_tests() {
            let count = original.len();
            self.status.success(match count {
                0 => "back to no samples".to_string(),
                1 => "back to the 1 original sample".to_string(),
                n => format!("back to the {n} original samples"),
            });
        }
    }

    /// Replace the case list, without any verdicts.
    pub(super) fn show_cases(&mut self, cases: &[ReceivingTestCase]) {
        self.tc_list.clear();
        for case in cases {
            self.tc_list
                .testcases
                .push(TestCase::new(&case.input, &case.expected_output));
        }
    }

    /// Nothing may stay hidden behind a collapsed card while editing — the
    /// user has to be able to see every case they are editing.
    pub(super) fn expand_all_cases(&mut self) {
        for tc in self.tc_list.testcases.iter_mut() {
            tc.collapsed = false;
        }
        self.tc_list.update_scroll();
    }

    pub(super) fn finish_editing(&mut self) {
        self.input_mode = InputMode::Normal;
        self.adding_case = false;

        // Drop a trailing case that was added but left completely empty.
        if self.tc_list.testcases.len() > 1
            && let Some(last) = self.tc_list.testcases.last()
            && last.inp_content.lines().join("").trim().is_empty()
            && last.exp_content.lines().join("").trim().is_empty()
        {
            self.tc_list.remove_last();
        }

        if self.sync_problem_tests() {
            let count = self.tc_list.testcases.len();
            self.status.success(format!(
                "saved {count} case{}",
                if count == 1 { "" } else { "s" }
            ));
        }
    }

    pub(super) fn current_test_cases(&self) -> Vec<ReceivingTestCase> {
        self.tc_list
            .testcases
            .iter()
            .map(|tc| ReceivingTestCase {
                input: tc.inp_content.lines().join("\n"),
                expected_output: tc.exp_content.lines().join("\n"),
            })
            .collect()
    }

    pub(super) fn sync_problem_tests(&mut self) -> bool {
        let test_cases = self.current_test_cases();
        let Some(problem) = &mut self.active_problem else {
            return false;
        };
        problem.test_cases = test_cases;
        let snapshot = problem.clone();
        if let Err(e) = self.fs_ops.save_cases(&snapshot) {
            self.status.error(format!("cannot save the cases — {e}"));
            return false;
        }
        true
    }
}
