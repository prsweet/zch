//! Whose cases are on screen: re-imports, `zch send`, and going back to the
//! original samples.

use ratatui::{Terminal, backend::TestBackend};

use super::{tests::*, *};
use crate::core::{
    ReceivingTestCase,
    case_store::{Entry, Location},
};

fn case(input: &str, output: &str) -> ReceivingTestCase {
    ReceivingTestCase {
        input: input.into(),
        expected_output: output.into(),
    }
}

/// A helper in a fresh root, with its problems folder.
fn setup(tag: &str) -> (PathBuf, PathBuf, Helper) {
    let root = temp_root(tag);
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let helper = Helper::new(work.clone(), &fs_ops);
    (root, work, helper)
}

fn entry(helper: &Helper, file: &Path) -> Entry {
    helper.fs_ops.load_entry(&Location::of(file)).unwrap()
}

/// Add a case through the keyboard and save it.
fn add_case(helper: &mut Helper, input: &str, output: &str) {
    helper.handle_event(key(KeyCode::Char('a')));
    type_text(helper, input);
    helper.handle_event(key(KeyCode::Tab));
    type_text(helper, output);
    helper.handle_event(key(KeyCode::Esc));
}

#[test]
fn custom_cases_survive_a_reimport() {
    let (root, _, mut helper) = setup("reimport_keeps");
    let file = helper.new_problem(sample_problem()).unwrap();
    add_case(&mut helper, "7 8", "15");
    let json = entry(&helper, &file).path;
    let before = (
        std::fs::read(&json).unwrap(),
        std::fs::metadata(&json).unwrap().modified().unwrap(),
    );

    // Another problem in between, so the re-import has to read the file.
    let mut other = sample_problem();
    other.name = "Other".into();
    other.url = "https://codeforces.com/contest/1/problem/A".into();
    helper.new_problem(other);
    assert_eq!(helper.new_problem(sample_problem()).unwrap(), file);

    assert_eq!(helper.tc_list.testcases.len(), 3);
    assert_eq!(
        console_text(&helper),
        "already here · opened E_Prime_Destruction.cpp · 3 cases"
    );
    let after = (
        std::fs::read(&json).unwrap(),
        std::fs::metadata(&json).unwrap().modified().unwrap(),
    );
    assert_eq!(before, after, "the saved file was not even rewritten");

    // New samples on the site are mentioned, not taken.
    let mut changed = sample_problem();
    changed.test_cases = vec![case("100", "200")];
    helper.new_problem(changed);
    assert_eq!(helper.tc_list.testcases.len(), 3);
    assert_eq!(
        console_text(&helper),
        "the site's samples changed · kept your 3 cases"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn reimporting_the_problem_on_screen_keeps_unsaved_edits_and_verdicts() {
    let (root, _, mut helper) = setup("reimport_active");
    helper.new_problem(sample_problem());
    stream(
        &mut helper,
        vec![success("3", 1, true), success("10", 1, true)],
    );
    helper.handle_event(key(KeyCode::Char('e')));
    type_text(&mut helper, "9");
    let typed = helper.current_test_cases()[0].input.clone();

    helper.new_problem(sample_problem());
    assert!(matches!(helper.input_mode, InputMode::Editing));
    assert_eq!(helper.current_test_cases()[0].input, typed);
    assert!(helper.tc_list.testcases[1].verdict.is_ac());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn send_r_on_the_active_file_runs_what_is_on_screen() {
    let (root, _, mut helper) = setup("send_active");
    let file = helper.new_problem(sample_problem()).unwrap();
    helper.handle_event(key(KeyCode::Char('e')));
    type_text(&mut helper, "9");
    let typed = helper.current_test_cases()[0].input.clone();
    assert_ne!(typed, "1 2");

    let (command, reply) = helper.external_command(Some(file.clone()), RunAction::Run);
    assert!(reply.is_ok());
    let Some(ToRunner(RunnerCommand::RunCode { problem, .. })) = command else {
        panic!("expected a run");
    };
    assert_eq!(problem.test_cases[0].input, typed);
    assert_eq!(helper.current_test_cases()[0].input, typed);
    assert!(matches!(helper.input_mode, InputMode::Editing));

    // Sent again while it runs, it starts over instead of being refused.
    let first_run = helper.run_id;
    let (command, reply) = helper.external_command(Some(file.clone()), RunAction::Run);
    assert!(reply.is_ok(), "{reply:?}");
    assert!(command.is_some());
    assert_ne!(helper.run_id, first_run);

    // Submitting the file afterwards still knows how the run went.
    stream(
        &mut helper,
        vec![success("3", 1, true), success("10", 1, true)],
    );
    let (_, reply) = helper.external_command(Some(file), RunAction::Submit);
    assert!(reply.is_ok());
    assert_eq!(
        helper.pending_submit.as_ref().unwrap().tests,
        LocalTests::Passed { total: 2 }
    );
    assert!(helper.tc_list.testcases[0].verdict.is_ac());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_active_file_is_recognised_through_a_symlinked_folder() {
    let (root, work, mut helper) = setup("send_symlink");
    helper.new_problem(sample_problem());
    let link = root.join("link");
    std::os::unix::fs::symlink(&work, &link).unwrap();
    helper.handle_event(key(KeyCode::Char('e')));
    type_text(&mut helper, "9");
    let typed = helper.current_test_cases()[0].input.clone();

    let through_link = link.join("E_Prime_Destruction.cpp");
    let (_, reply) = helper.external_command(Some(through_link), RunAction::Run);
    assert!(reply.is_ok());
    assert_eq!(helper.current_test_cases()[0].input, typed);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_checker_set_in_the_saved_file_applies_to_the_active_problem() {
    let (root, _, mut helper) = setup("active_checker");
    let file = helper.new_problem(sample_problem()).unwrap();
    let mut entry = entry(&helper, &file);
    entry.problem.checker = Some(crate::core::Checker::Lines);
    std::fs::write(&entry.path, serde_json::to_string(&entry.problem).unwrap()).unwrap();

    helper
        .external_command(Some(file.clone()), RunAction::Edit)
        .1
        .unwrap();
    helper.handle_event(key(KeyCode::Esc));
    assert_eq!(
        saved_for(&helper.fs_ops, &file).checker,
        Some(crate::core::Checker::Lines),
        "saving the cases keeps it"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn o_goes_back_to_the_original_samples_after_asking() {
    let (root, _, mut helper) = setup("revert");
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    let file = helper.new_problem(sample_problem()).unwrap();
    let offered = |helper: &Helper| helper.mode_keys().contains(&("o", "originals"));

    assert!(!offered(&helper), "nothing to go back from");
    helper.handle_event(key(KeyCode::Char('o')));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert_eq!(
        console_text(&helper),
        "these are already the original samples"
    );

    for n in ["7", "8", "9"] {
        add_case(&mut helper, n, n);
    }
    assert!(offered(&helper));
    helper.handle_event(key(KeyCode::Char('r')));
    assert!(helper.running);
    let run = helper.run_id;

    helper.handle_event(key(KeyCode::Char('o')));
    assert!(matches!(helper.input_mode, InputMode::ConfirmRevert));
    terminal.draw(|frame| helper.draw(frame)).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    terminal.draw(|frame| helper.draw(frame)).unwrap();
    dump_screen(&terminal);
    let screen = screen_text(&terminal);
    assert!(
        screen.contains("2 original samples replace your 5 cases"),
        "{screen}"
    );
    assert!(row_text(&terminal, 23).contains("[Enter] replace  [Esc] keep"));

    // Esc keeps everything, the run included.
    helper.handle_event(key(KeyCode::Esc));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert_eq!(helper.tc_list.testcases.len(), 5);
    assert!(helper.running);

    helper.handle_event(key(KeyCode::Char('o')));
    helper.handle_event(key(KeyCode::Enter));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert!(!helper.running, "the run was cancelled");
    helper.apply_case_result(run, 0, success("3", 1, true));
    assert!(matches!(
        helper.tc_list.testcases[0].verdict,
        CaseVerdict::Pending
    ));
    assert_eq!(helper.tc_list.testcases.len(), 2);
    let stored = saved_for(&helper.fs_ops, &file);
    assert_eq!(stored.test_cases.len(), 2);
    assert_eq!(stored.test_cases[0].input, "1 2");
    assert_eq!(console_text(&helper), "back to the 2 original samples");
    assert!(!offered(&helper));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn o_says_when_the_originals_are_unknown() {
    let (root, work, mut helper) = setup("revert_unknown");
    helper.handle_event(key(KeyCode::Char('o')));
    assert_eq!(console_text(&helper), RunRefusal::NoProblem.message());

    let file = work.join("Mine.cpp");
    std::fs::write(&file, "int main() {}\n").unwrap();
    helper
        .external_command(Some(file), RunAction::Add)
        .1
        .unwrap();
    type_text(&mut helper, "1");
    helper.handle_event(key(KeyCode::Esc));
    helper.handle_event(key(KeyCode::Char('o')));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert_eq!(
        console_text(&helper),
        "no originals saved yet — import the problem again"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn opening_another_file_closes_the_revert_sheet() {
    let (root, work, mut helper) = setup("revert_other_file");
    helper.new_problem(sample_problem());
    add_case(&mut helper, "7", "7");
    helper.handle_event(key(KeyCode::Char('o')));
    assert!(matches!(helper.input_mode, InputMode::ConfirmRevert));

    let other = work.join("Other.cpp");
    std::fs::write(&other, "").unwrap();
    helper.set_active_from_file(&other).unwrap();
    assert!(matches!(helper.input_mode, InputMode::Normal));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn edits_are_kept_when_another_problem_takes_over() {
    let (root, _, mut helper) = setup("edits_kept");
    let file = helper.new_problem(sample_problem()).unwrap();
    helper.handle_event(key(KeyCode::Char('a')));
    type_text(&mut helper, "7 8");

    let mut other = sample_problem();
    other.name = "Other".into();
    other.url = "https://codeforces.com/contest/1/problem/A".into();
    helper.new_problem(other);

    let cases = entry(&helper, &file).problem.test_cases;
    assert_eq!(cases.len(), 3);
    assert_eq!(cases[2].input, "7 8");
    assert!(matches!(helper.input_mode, InputMode::Normal));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_problem_arriving_over_the_config_sheet_undoes_its_preview() {
    let (root, _, mut helper) = setup("preview_undone");
    helper.handle_event(key(KeyCode::Char('c')));
    for _ in 0..2 {
        helper.handle_event(key(KeyCode::Tab));
    }
    helper.handle_event(key(KeyCode::Right));
    assert_ne!(theme::active(), theme::ThemeName::Prsweet, "previewed");

    helper.new_problem(sample_problem());
    assert_eq!(theme::active(), theme::ThemeName::Prsweet, "never saved");
    let _ = std::fs::remove_dir_all(root);
}
