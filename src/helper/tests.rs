use super::*;
use crate::components::icons;
use crate::core::{Language, ReceivingTestCase, UserConfig, case_store::Location};
use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyEvent, KeyModifiers, MouseEvent, MouseEventKind},
    style::Modifier,
};
use std::process::{Command, Output};

pub(super) fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zcph_test_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

pub(super) fn sample_problem() -> ActiveProblem {
    ActiveProblem {
        name: "E Prime Destruction".into(),
        url: "https://codeforces.com/contest/2266/problem/E".into(),
        time_limit: 2000,
        test_cases: vec![
            ReceivingTestCase {
                input: "1 2".into(),
                expected_output: "3".into(),
            },
            ReceivingTestCase {
                input: "5".into(),
                expected_output: "10".into(),
            },
        ],
        code_file: PathBuf::new(),
        checker: None,
        original: None,
    }
}

fn ok_output(stdout: &str) -> Output {
    Output {
        status: Command::new("true").status().unwrap(),
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

/// The cases saved for a source file.
pub(super) fn saved_for(fs_ops: &FsOps, file: &Path) -> ActiveProblem {
    fs_ops
        .load_entry(&Location::of(file))
        .expect("the file has saved cases")
        .problem
}

/// A clean exit, already judged by the runner's checker.
pub(super) fn success(stdout: &str, time: u128, accepted: bool) -> Verdict {
    Verdict::Success {
        output: ok_output(stdout),
        time,
        memory_kb: None,
        accepted,
        note: None,
    }
}

pub(super) fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

pub(super) fn type_text(helper: &mut Helper, text: &str) {
    for c in text.chars() {
        helper.handle_event(key(KeyCode::Char(c)));
    }
}

pub(super) fn stream(helper: &mut Helper, results: Vec<Verdict>) {
    for (index, verdict) in results.into_iter().enumerate() {
        helper.apply_case_result(helper.run_id, index, verdict);
    }
    helper.run_finished(helper.run_id, 0);
}

#[test]
fn same_name_problems_keep_separate_state() {
    let root = temp_root("identity");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let mut helper = Helper::new(work, &fs_ops);

    let mut first = sample_problem();
    first.name = "A. Shared".into();
    first.url = "https://codeforces.com/contest/1111/problem/A".into();
    let first_path = helper.new_problem(first).unwrap();

    let mut second = sample_problem();
    second.name = "A. Shared".into();
    second.url = "https://codeforces.com/contest/2222/problem/A".into();
    second.test_cases = vec![ReceivingTestCase {
        input: "9".into(),
        expected_output: "9".into(),
    }];
    let second_path = helper.new_problem(second).unwrap();

    assert_eq!(
        first_path.file_stem().unwrap().to_string_lossy(),
        "A__Shared"
    );
    let second_stem = second_path
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .to_string();
    assert!(second_stem.starts_with("A__Shared__"), "{second_stem}");
    assert_ne!(first_path, second_path);

    let first_saved = saved_for(&fs_ops, &first_path);
    assert_eq!(first_saved.test_cases[0].input, "1 2");
    let second_saved = saved_for(&fs_ops, &second_path);
    assert_eq!(second_saved.test_cases[0].input, "9");
    assert_eq!(
        second_saved.url,
        "https://codeforces.com/contest/2222/problem/A"
    );
    assert_ne!(
        fs_ops.binary_dir.join(&first_saved.name),
        fs_ops.binary_dir.join(&second_saved.name)
    );

    // Re-receiving the same URL must reuse its suffix, not add another one.
    let mut again = sample_problem();
    again.name = "A. Shared".into();
    again.url = "https://codeforces.com/contest/2222/problem/A".into();
    assert_eq!(helper.new_problem(again).unwrap(), second_path);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn anonymous_problems_with_the_same_name_do_not_overwrite() {
    let root = temp_root("anonymous-identity");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let mut helper = Helper::new(work, &fs_ops);

    let mut first = sample_problem();
    first.name = "A. Anonymous".into();
    first.url.clear();
    let first_path = helper.new_problem(first).unwrap();

    let mut second = sample_problem();
    second.name = "A. Anonymous".into();
    second.url.clear();
    second.test_cases = vec![ReceivingTestCase {
        input: "9".into(),
        expected_output: "9".into(),
    }];
    let second_path = helper.new_problem(second).unwrap();

    assert_eq!(
        first_path.file_stem().unwrap().to_string_lossy(),
        "A__Anonymous"
    );
    assert_eq!(
        second_path.file_stem().unwrap().to_string_lossy(),
        "A__Anonymous__2"
    );
    assert_eq!(saved_for(&fs_ops, &first_path).test_cases[0].input, "1 2");
    assert_eq!(saved_for(&fs_ops, &second_path).test_cases[0].input, "9");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn renders_problem_and_results() {
    let root = temp_root("render");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work.clone(), &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let code_path = helper.new_problem(sample_problem()).unwrap();
    assert!(code_path.exists());
    let content = std::fs::read_to_string(&code_path).unwrap();
    assert!(content.starts_with("// URL: https://codeforces.com/contest/2266/problem/E"));

    let saved = saved_for(&fs_ops, &work.join("E_Prime_Destruction.cpp"));
    assert_eq!(saved.test_cases.len(), 2);
    assert_eq!(helper.tc_list.testcases.len(), 2);

    let results = [success("3\n", 4, true), success("0\n", 9, false)];
    // Results are applied one at a time, exactly as they arrive from the runner.
    helper.apply_case_result(helper.run_id, 0, results[0].clone());
    assert!(matches!(
        helper.tc_list.testcases[0].verdict,
        CaseVerdict::AC { ms: 4 }
    ));
    assert!(matches!(
        helper.tc_list.testcases[1].verdict,
        CaseVerdict::Pending
    ));

    helper.apply_case_result(helper.run_id, 1, results[1].clone());
    helper.run_finished(helper.run_id, 0);
    terminal.draw(|f| helper.draw(f)).unwrap();

    assert!(matches!(
        helper.tc_list.testcases[1].verdict,
        CaseVerdict::WA { ms: 9 }
    ));
    assert!(helper.tc_list.testcases[0].collapsed);
    assert!(!helper.running);

    let failures = vec![
        Verdict::TimeLimitExceeded {
            time: 2400,
            limit: 2000,
            killed: false,
            stdout: String::new(),
        },
        Verdict::CompilationError {
            error: "boom".into(),
        },
    ];
    stream(&mut helper, failures);
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert!(matches!(
        helper.tc_list.testcases[0].verdict,
        CaseVerdict::Tle
    ));
    assert!(matches!(
        helper.tc_list.testcases[1].verdict,
        CaseVerdict::CE
    ));

    dump_screen(&terminal);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cancelling_a_modal_does_not_echo_into_the_console() {
    let root = temp_root("cancel_quiet");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    helper.status.success("2 of 2 passed");

    helper.handle_event(key(KeyCode::Char('x')));
    assert!(matches!(helper.input_mode, InputMode::DeleteSelect));
    helper.handle_event(key(KeyCode::Esc));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert_eq!(
        console_text(&helper),
        "2 of 2 passed",
        "cancelling a delete keeps the last result"
    );

    helper.handle_event(key(KeyCode::Char('s')));
    assert!(matches!(helper.input_mode, InputMode::ConfirmSubmit));
    helper.handle_event(key(KeyCode::Backspace));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert_eq!(
        console_text(&helper),
        "2 of 2 passed",
        "cancelling a submission keeps the last result"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_new_problem_replaces_the_previous_result_with_its_own() {
    let root = temp_root("attach_console");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    helper.status.success("2 of 2 passed");

    let mut next = sample_problem();
    next.name = "Another Problem".into();
    next.url = "https://codeforces.com/contest/1/problem/A".into();
    helper.new_problem(next);
    assert_eq!(
        console_text(&helper),
        "received · 2 samples",
        "the previous problem's result must not leak into the new one"
    );
    assert_eq!(helper.status.tone(), Some(Tone::Success));

    let _ = std::fs::remove_dir_all(&root);
}

/// `ZCH_DUMP=1 cargo test renders_problem -- --nocapture` to eyeball the UI.
pub(super) fn dump_screen(terminal: &Terminal<TestBackend>) {
    if std::env::var("ZCH_DUMP").is_err() {
        return;
    }
    let buffer = terminal.backend().buffer();
    let area = buffer.area;
    for y in 0..area.height {
        let mut line = String::new();
        for x in 0..area.width {
            line.push_str(buffer[(x, y)].symbol());
        }
        println!("|{line}|");
    }
}

#[test]
fn a_drag_selects_inside_one_pane_and_copies_on_release() {
    let root = temp_root("text_select");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    stream(
        &mut helper,
        vec![success("3\n", 1, false), success("7\n", 1, false)],
    );
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    let mouse = |kind, column, row| {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let [input, _, got] = helper.tc_list.testcases[0].text_regions();

    // A click is still a click. (On another pane: two quick clicks on
    // the same one are a double-click, which opens the large viewer.)
    helper.handle_event(mouse(
        MouseEventKind::Down(MouseButton::Left),
        input.x,
        input.y,
    ));
    helper.handle_event(mouse(
        MouseEventKind::Up(MouseButton::Left),
        input.x,
        input.y,
    ));
    assert!(
        helper.text_selection.is_none(),
        "a click is not a selection"
    );

    // A drag from the got pane far past it stays inside the got pane.
    helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), got.x, got.y));
    helper.handle_event(mouse(MouseEventKind::Drag(MouseButton::Left), 99, 29));
    let selection = helper.text_selection.expect("a drag selects");
    assert_eq!(selection.bounds, got);
    assert_eq!(selected_text(&helper.screen_rows, selection), "3");

    // While held, the cells get a light wash; the input pane does not.
    terminal.draw(|f| helper.draw(f)).unwrap();
    let buffer = terminal.backend().buffer();
    // The got pane is a tinted well; the wash lightens that.
    let washed = theme::blend(theme::got_rgb(), theme::p().text, 0.3);
    assert_eq!(buffer[(got.x, got.y)].bg, washed);
    assert_ne!(buffer[(input.x, input.y)].bg, washed);

    // Releasing copies and clears the selection.
    helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), 99, 29));
    assert!(
        helper.text_selection.is_none(),
        "the selection goes on release"
    );
    assert_eq!(console_text(&helper), "copied 1 character");

    let _ = std::fs::remove_dir_all(&root);
}

/// The status line's text, without its glyph.
pub(super) fn console_text(helper: &Helper) -> String {
    helper.status.text().unwrap_or_default().to_string()
}

pub(super) fn screen_text(terminal: &Terminal<TestBackend>) -> String {
    let buffer = terminal.backend().buffer();
    let area = buffer.area;
    (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn row_text(terminal: &Terminal<TestBackend>, y: u16) -> String {
    let buffer = terminal.backend().buffer();
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

/// The row with the footer's line, `width` cells wide.
fn footer_line(width: u16) -> String {
    crate::components::ui::BOTTOM_RULE.repeat(width as usize)
}

#[test]
fn add_edit_and_persist_custom_case() {
    let root = temp_root("edit");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work.clone(), &fs_ops);
    helper.new_problem(sample_problem());

    helper.handle_event(key(KeyCode::Char('a')));
    assert!(matches!(helper.input_mode, InputMode::Editing));
    assert_eq!(helper.tc_list.testcases.len(), 3);

    type_text(&mut helper, "7 8");
    helper.handle_event(key(KeyCode::Tab));
    type_text(&mut helper, "15");
    helper.handle_event(key(KeyCode::Esc));
    assert!(matches!(helper.input_mode, InputMode::Normal));

    let saved = saved_for(&fs_ops, &work.join("E_Prime_Destruction.cpp"));
    assert_eq!(saved.test_cases.len(), 3);
    assert_eq!(saved.test_cases[2].input, "7 8");
    assert_eq!(saved.test_cases[2].expected_output, "15");

    // An added case left completely empty is dropped on save.
    helper.handle_event(key(KeyCode::Char('a')));
    helper.handle_event(key(KeyCode::Esc));
    assert_eq!(helper.tc_list.testcases.len(), 3);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn adding_a_case_keeps_tab_inside_that_case() {
    let root = temp_root("add_stay");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    helper.handle_event(key(KeyCode::Char('a')));
    let new_case = helper.tc_list.active_area;
    assert_eq!(new_case, 2);
    assert_eq!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Input
    );

    helper.handle_event(key(KeyCode::Tab));
    assert_eq!(helper.tc_list.active_area, new_case);
    assert_eq!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Expected
    );

    helper.handle_event(key(KeyCode::Tab));
    assert_eq!(helper.tc_list.active_area, new_case);
    assert_eq!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Input
    );

    helper.handle_event(Event::Key(KeyEvent::new(
        KeyCode::BackTab,
        KeyModifiers::SHIFT,
    )));
    assert_eq!(helper.tc_list.active_area, new_case);
    assert_eq!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Expected
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn edit_mode_still_walks_cases() {
    let root = temp_root("edit_walk");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    helper.handle_event(key(KeyCode::Char('e')));
    assert_eq!(helper.tc_list.active_area, 0);

    helper.handle_event(key(KeyCode::Tab));
    assert_eq!(helper.tc_list.active_area, 0);
    helper.handle_event(key(KeyCode::Tab));
    assert_eq!(helper.tc_list.active_area, 1);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn delete_selects_and_asks_for_confirmation() {
    let root = temp_root("delete");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work.clone(), &fs_ops);
    helper.new_problem(sample_problem());
    helper.running = true;

    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

    helper.tc_list.testcases[0].collapsed = true;
    helper.tc_list.testcases[1].collapsed = true;
    helper.tc_list.active_area = 0;
    helper.handle_event(key(KeyCode::Char('x')));
    assert!(matches!(helper.input_mode, InputMode::DeleteSelect));
    assert_eq!(helper.tc_list.testcases.len(), 2, "x only starts the flow");
    assert!(
        helper.tc_list.testcases.iter().all(|tc| !tc.collapsed),
        "delete selection must show every case open"
    );
    assert!(
        !helper.running,
        "an in-flight run is retired before the list shifts"
    );
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);

    // Tab picks the next case; the selection wraps in both directions.
    helper.handle_event(key(KeyCode::Tab));
    assert_eq!(helper.tc_list.active_area, 1);
    helper.handle_event(key(KeyCode::Tab));
    assert_eq!(helper.tc_list.active_area, 0, "selection wraps around");
    helper.handle_event(key(KeyCode::BackTab));
    assert_eq!(helper.tc_list.active_area, 1);

    // Enter opens the confirmation; Esc there goes back to the selection.
    helper.handle_event(key(KeyCode::Enter));
    assert!(matches!(helper.input_mode, InputMode::ConfirmDelete));
    assert_eq!(
        helper.tc_list.testcases.len(),
        2,
        "confirmation must not delete yet"
    );
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);
    helper.handle_event(key(KeyCode::Esc));
    assert!(matches!(helper.input_mode, InputMode::DeleteSelect));

    // Esc leaves the flow entirely; nothing is deleted.
    helper.handle_event(key(KeyCode::Esc));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert_eq!(helper.tc_list.testcases.len(), 2);

    // x -> Enter -> Enter deletes the selected case and persists the rest.
    helper.handle_event(key(KeyCode::Char('x')));
    helper.handle_event(key(KeyCode::Enter));
    helper.handle_event(key(KeyCode::Enter));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert_eq!(helper.tc_list.testcases.len(), 1);
    assert_eq!(helper.tc_list.active_area, 0);
    let saved = saved_for(&fs_ops, &work.join("E_Prime_Destruction.cpp"));
    assert_eq!(saved.test_cases.len(), 1);
    assert_eq!(saved.test_cases[0].input, "1 2");

    // Deleting the last case leaves an empty list without panicking.
    helper.handle_event(key(KeyCode::Char('x')));
    helper.handle_event(key(KeyCode::Enter));
    helper.handle_event(key(KeyCode::Enter));
    assert!(helper.tc_list.testcases.is_empty());
    let saved = saved_for(&fs_ops, &work.join("E_Prime_Destruction.cpp"));
    assert!(saved.test_cases.is_empty());

    // With an empty list x just reports it and stays in Normal mode.
    helper.handle_event(key(KeyCode::Char('x')));
    assert!(matches!(helper.input_mode, InputMode::Normal));

    // In Editing mode `x` is a character, not the delete command.
    helper.handle_event(key(KeyCode::Char('a')));
    helper.handle_event(key(KeyCode::Char('x')));
    assert_eq!(helper.tc_list.testcases.len(), 1);
    helper.handle_event(key(KeyCode::Esc));
    assert_eq!(helper.tc_list.testcases.len(), 1);
    assert_eq!(
        helper.tc_list.testcases[0].inp_content.lines().join("\n"),
        "x"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn config_menu_cycles_language_and_saves() {
    let root = temp_root("config");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();

    helper.handle_event(key(KeyCode::Char('c')));
    assert!(matches!(helper.input_mode, InputMode::Config));
    terminal.draw(|f| helper.draw(f)).unwrap();

    helper.handle_event(key(KeyCode::Tab));
    type_text(&mut helper, "-O2");
    helper.handle_event(key(KeyCode::Enter));
    helper.handle_event(key(KeyCode::BackTab));
    helper.handle_event(key(KeyCode::Right));
    assert_eq!(helper.config_menu.language, Language::Python);
    assert!(helper.config_menu.flags.is_empty());

    helper.handle_event(key(KeyCode::Tab));
    type_text(&mut helper, "-u");
    helper.handle_event(key(KeyCode::Enter));
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);

    helper.handle_event(key(KeyCode::Esc));
    assert!(matches!(helper.input_mode, InputMode::Normal));

    let (config, loaded) = fs_ops.load_config();
    assert!(loaded);
    assert_eq!(config.language, Language::Python);
    assert_eq!(config.extra_flags, ["-u"]);
    assert_eq!(config.flags_by_language[&Language::Cpp], ["-O2"]);
    assert_eq!(config.flags_by_language[&Language::Python], ["-u"]);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn submit_waits_for_confirmation() {
    let root = temp_root("submit");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    helper.new_problem(sample_problem());

    assert!(helper.handle_event(key(KeyCode::Char('s'))).is_none());
    assert!(matches!(helper.input_mode, InputMode::ConfirmSubmit));
    let pending = helper.pending_submit.as_ref().expect("pending submission");
    assert_eq!(pending.info.platform, "Codeforces");
    assert_eq!(pending.info.problem_code, "E");
    assert_eq!(
        pending.info.submit_url,
        "https://codeforces.com/contest/2266/submit"
    );
    assert_eq!(pending.info.language_id, Language::Cpp.cf_id(&[]));
    assert_eq!(pending.tests, LocalTests::NotRun { total: 2 });
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);
    let screen = screen_text(&terminal);
    assert!(screen.contains("Submit"), "{screen}");
    assert!(screen.contains("Codeforces · E"), "{screen}");
    assert!(screen.contains("not run yet · 2 cases"), "{screen}");
    assert!(
        screen.contains(" Cancel    Submit "),
        "the buttons say how to answer:\n{screen}"
    );

    helper.handle_event(key(KeyCode::Char('x')));
    assert!(
        helper.pending_submit.is_some(),
        "other keys must not dismiss the modal"
    );

    helper.handle_event(key(KeyCode::Backspace));
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert!(helper.pending_submit.is_none());

    helper.handle_event(key(KeyCode::Char('s')));
    let command = helper.handle_event(key(KeyCode::Enter));
    assert!(matches!(
        command,
        Some(PassingCommand::ToSubmitter(SubmitterCommand::SubmitCode {
            id: 1,
            ..
        }))
    ));
    assert_eq!(helper.submissions.len(), 1);
    assert!(!helper.submissions[0].done());
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert!(helper.pending_submit.is_none());

    helper.submit_status(1, "Running on test 4".into());
    assert_eq!(helper.submissions[0].message, "running on test 4");
    assert_eq!(helper.submissions[0].tone, Tone::Progress);
    helper.submit_status(1, "captcha".into());
    assert_eq!(helper.submissions[0].tone, Tone::Warning);
    helper.submit_finished(1, "RESULT: ACCEPTED".into());
    assert!(helper.submissions[0].done());
    assert_eq!(helper.submissions[0].tone, Tone::Success);
    assert_eq!(helper.submissions[0].message, "accepted");
    assert_eq!(
        console_text(&helper),
        "received · 2 samples",
        "the verdict shows in the submissions panel, not again in the console"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn submissions_track_their_own_status_in_parallel() {
    let root = temp_root("submit_queue");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());

    for _ in 0..2 {
        helper.handle_event(key(KeyCode::Char('s')));
        let command = helper.handle_event(key(KeyCode::Enter));
        assert!(matches!(
            command,
            Some(PassingCommand::ToSubmitter(
                SubmitterCommand::SubmitCode { .. }
            ))
        ));
    }
    assert_eq!(helper.submissions.len(), 2);
    assert_eq!(helper.submissions[0].id, 1);
    assert_eq!(helper.submissions[1].id, 2);

    helper.submit_status(2, "judging…".into());
    assert_eq!(helper.submissions[1].message, "judging…");
    assert_eq!(helper.submissions[0].message, "opening Codeforces E");

    helper.submit_finished(1, "RESULT: ACCEPTED".into());
    assert!(helper.submissions[0].done() && !helper.submissions[1].done());
    assert_eq!(helper.submissions[1].message, "judging…");

    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);

    for _ in 0..MAX_SUBMISSIONS {
        helper.handle_event(key(KeyCode::Char('s')));
        helper.handle_event(key(KeyCode::Enter));
    }
    assert_eq!(helper.submissions.len(), MAX_SUBMISSIONS);
    assert_eq!(helper.submissions.first().unwrap().id, 3);
    assert_eq!(
        helper.submissions.last().unwrap().id,
        2 + MAX_SUBMISSIONS as u64
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_case_list_reserves_a_scroll_viewport() {
    let root = temp_root("list_edge");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    for (compact, expected_y) in [(false, 6), (true, 4)] {
        helper.config_menu.compact = compact;
        terminal.draw(|f| helper.draw(f)).unwrap();

        assert_eq!(
            helper.tc_list.testcases[0].area.rect.x,
            crate::components::ui::GUTTER,
            "cases keep the screen's gutter on both sides"
        );
        assert_eq!(
            helper.tc_list.testcases[0].area.rect.y, expected_y,
            "compact={compact}: the first case sits under the header, the rule and one quiet row"
        );
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn submissions_panel_scrolls_internally() {
    let root = temp_root("submit_scroll");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

    for _ in 0..(SUBMISSION_VIEWPORT + 3) {
        helper.handle_event(key(KeyCode::Char('s')));
        helper.handle_event(key(KeyCode::Enter));
    }
    assert_eq!(helper.submissions.len(), SUBMISSION_VIEWPORT + 3);

    terminal.draw(|f| helper.draw(f)).unwrap();
    let area = helper.submissions_area;
    assert_eq!(
        area.height as usize,
        SUBMISSION_VIEWPORT + 1,
        "a title row, then at most a few submissions"
    );
    let wheel = |kind| {
        Event::Mouse(MouseEvent {
            kind,
            column: area.x + 1,
            row: area.y + 1,
            modifiers: KeyModifiers::NONE,
        })
    };

    helper.handle_event(wheel(MouseEventKind::ScrollDown));
    assert_eq!(helper.submission_scroll, 1);
    helper.handle_event(wheel(MouseEventKind::ScrollDown));
    assert_eq!(helper.submission_scroll, 2);
    helper.handle_event(wheel(MouseEventKind::ScrollUp));
    assert_eq!(helper.submission_scroll, 1);

    for _ in 0..20 {
        helper.handle_event(wheel(MouseEventKind::ScrollDown));
    }
    assert_eq!(helper.submission_scroll, 3, "scroll clamps to overflow");

    helper.submission_scroll = 0;
    terminal.draw(|f| helper.draw(f)).unwrap();
    let scrollbar = helper.submissions_scrollbar_area;
    assert!(
        scrollbar.height > 2,
        "the submissions panel must expose a scrollbar"
    );
    let mouse = |kind, column, row| {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let bottom = scrollbar.y + scrollbar.height - 1;
    helper.handle_event(mouse(
        MouseEventKind::Down(MouseButton::Left),
        scrollbar.x,
        bottom,
    ));
    assert!(
        helper.submission_scroll > 0,
        "clicking the track must seek down"
    );

    helper.handle_event(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        scrollbar.x,
        scrollbar.y + 1,
    ));
    assert_eq!(
        helper.submission_scroll, 0,
        "dragging to the top must seek back"
    );
    helper.handle_event(mouse(
        MouseEventKind::Up(MouseButton::Left),
        scrollbar.x,
        scrollbar.y + 1,
    ));
    assert!(helper.submissions_scrollbar_drag.is_none());

    helper.handle_event(key(KeyCode::Char('s')));
    helper.handle_event(key(KeyCode::Enter));
    assert_eq!(
        helper.submission_scroll, 0,
        "new submission snaps back to newest"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn successful_cases_do_not_churn_the_console() {
    let root = temp_root("console_lanes");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    assert!(helper.cmd_run().is_some());
    helper.run_phase(helper.run_id, "compiling…".to_string());
    assert_eq!(console_text(&helper), "compiling");
    helper.run_phase(helper.run_id, "compiled in 412ms".to_string());
    helper.run_phase(helper.run_id, "running case 1/2…".to_string());
    assert_eq!(console_text(&helper), "running 1/2");
    assert_eq!(helper.status.tone(), Some(Tone::Progress));
    helper.apply_case_result(helper.run_id, 0, success("3\n", 1, true));
    assert_eq!(
        console_text(&helper),
        "running 1/2",
        "a finished case does not churn the status line"
    );

    helper.run_phase(helper.run_id, "running case 2/2…".to_string());
    helper.apply_case_result(helper.run_id, 1, success("0\n", 2, false));
    assert_eq!(
        console_text(&helper),
        "running 2/2",
        "the card shows the failure; the status line keeps counting"
    );

    helper.run_finished(helper.run_id, 1240);
    assert_eq!(console_text(&helper), "1 of 2 failed · 1.24 s");
    assert_eq!(helper.status.tone(), Some(Tone::Error));
    assert_eq!(
        helper.tc_list.active_area, 1,
        "the first failure is brought into view"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn run_summary_uses_the_runner_elapsed_time() {
    let root = temp_root("run_elapsed");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    helper.running = true;
    helper.run_started = Some(Instant::now() - Duration::from_secs(5));
    helper.apply_case_result(helper.run_id, 0, success("3\n", 123, true));
    helper.apply_case_result(helper.run_id, 1, success("10\n", 456, true));
    helper.run_finished(helper.run_id, 397);

    let message = console_text(&helper);
    assert_eq!(
        message, "all 2 passed · 397 ms",
        "the runner's elapsed time is the total, not the per-case sum or the UI's clock"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn failures_explain_themselves() {
    let root = temp_root("failure_details");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut problem = sample_problem();
    problem.test_cases.push(ReceivingTestCase {
        input: "7".into(),
        expected_output: "14".into(),
    });
    helper.new_problem(problem);

    stream(
        &mut helper,
        vec![
            Verdict::TimeLimitExceeded {
                time: 4000,
                limit: 2000,
                killed: true,
                stdout: "partial".into(),
            },
            Verdict::RuntimeError {
                error: "killed by SIGSEGV — invalid memory access".into(),
                stdout: "1 2".into(),
            },
            Verdict::OutputLimitExceeded {
                limit: 64 * 1024 * 1024,
            },
        ],
    );
    let cases = &helper.tc_list.testcases;
    assert!(matches!(cases[0].verdict, CaseVerdict::Tle));
    let got = cases[0].got_content.as_deref().unwrap();
    assert!(got.starts_with("partial"), "{got}");
    assert!(got.contains("still running after 4 s"), "{got}");

    assert!(matches!(cases[1].verdict, CaseVerdict::RE));
    let got = cases[1].got_content.as_deref().unwrap();
    assert!(got.starts_with("1 2"), "partial output is kept: {got}");
    assert!(got.contains("SIGSEGV"), "{got}");

    assert!(matches!(cases[2].verdict, CaseVerdict::Ole));
    assert!(
        cases[2]
            .got_content
            .as_deref()
            .unwrap()
            .contains("more than 64 MB")
    );

    // The checker's verdict and note come from the runner.
    stream(
        &mut helper,
        vec![Verdict::Success {
            output: ok_output("3\n"),
            time: 5,
            memory_kb: Some(3 * 1024),
            accepted: false,
            note: Some("checker: wrong answer 1st numbers differ".into()),
        }],
    );
    let case = &helper.tc_list.testcases[0];
    assert!(matches!(case.verdict, CaseVerdict::WA { ms: 5 }));
    assert_eq!(case.memory_kb, Some(3 * 1024));
    assert!(
        case.got_content
            .as_deref()
            .unwrap()
            .contains("checker: wrong answer")
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn entering_edit_mode_expands_collapsed_cases() {
    let root = temp_root("edit_expand");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    stream(
        &mut helper,
        vec![success("3\n", 1, true), success("10\n", 1, true)],
    );
    assert!(
        helper.tc_list.testcases.iter().all(|tc| tc.collapsed),
        "AC cases auto-collapse"
    );

    helper.handle_event(key(KeyCode::Char('e')));
    assert!(matches!(helper.input_mode, InputMode::Editing));
    assert!(
        helper.tc_list.testcases.iter().all(|tc| !tc.collapsed),
        "every case must be visible while editing"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn shift_tab_walks_backwards_while_editing() {
    let root = temp_root("edit-back");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    helper.handle_event(key(KeyCode::Char('e')));
    assert!(matches!(helper.input_mode, InputMode::Editing));
    assert_eq!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Input
    );

    helper.handle_event(key(KeyCode::Tab));
    assert_eq!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Expected
    );
    helper.handle_event(Event::Key(KeyEvent::new(
        KeyCode::BackTab,
        KeyModifiers::SHIFT,
    )));
    assert_eq!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Input
    );
    helper.handle_event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT)));
    assert_eq!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Expected,
        "a terminal that reports Shift+Tab as Tab must still go back"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn editing_keeps_the_cursor_line_visible() {
    let root = temp_root("edit_scroll");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut problem = sample_problem();
    problem.test_cases[0].input = (0..100)
        .map(|i| format!("line-{i:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    helper.new_problem(problem);

    helper.handle_event(key(KeyCode::Char('e')));
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);

    let buffer = terminal.backend().buffer();
    let screen = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        screen.contains("line-099"),
        "the cursor line must stay on screen:\n{screen}"
    );

    // Adding more lines must not shift the list under the cursor.
    helper.handle_event(key(KeyCode::Enter));
    type_text(&mut helper, "fresh-line");
    terminal.draw(|f| helper.draw(f)).unwrap();
    let buffer = terminal.backend().buffer();
    let screen = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        screen.contains("fresh-line"),
        "new text must stay on screen:\n{screen}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn switching_to_expected_does_not_shrink_input() {
    let root = temp_root("edit_stable_panes");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut problem = sample_problem();
    problem.test_cases[0].input = (0..40)
        .map(|i| format!("line-{i:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    helper.new_problem(problem);
    helper.handle_event(key(KeyCode::Char('e')));

    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    let input_height = helper.tc_list.testcases[0].input_box.rect.height;

    helper.handle_event(key(KeyCode::Tab));
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);
    assert_eq!(
        helper.tc_list.testcases[0].input_box.rect.height, input_height,
        "focusing Expected must not shrink the Input pane"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn mouse_wheel_scrolls_the_editing_textarea() {
    let root = temp_root("edit_wheel");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut problem = sample_problem();
    problem.test_cases[0].input = (0..40)
        .map(|i| format!("line-{i:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    helper.new_problem(problem);
    helper.handle_event(key(KeyCode::Char('e')));

    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let rect = helper.tc_list.testcases[0].input_box.rect;
    let wheel = |kind| {
        Event::Mouse(MouseEvent {
            kind,
            column: rect.x + 2,
            row: rect.y + 2,
            modifiers: KeyModifiers::NONE,
        })
    };
    let before = helper.tc_list.testcases[0].inp_content.cursor().0;
    let list_before = helper.tc_list.scroll_row;
    helper.handle_event(wheel(MouseEventKind::ScrollUp));
    assert_eq!(
        helper.tc_list.testcases[0].inp_content.cursor().0,
        before - 1
    );
    assert_eq!(
        helper.tc_list.scroll_row, list_before,
        "the list must not move"
    );
    helper.handle_event(wheel(MouseEventKind::ScrollDown));
    assert!(helper.tc_list.testcases[0].inp_content.cursor().0 <= before);
    assert_eq!(
        helper.tc_list.scroll_row, list_before,
        "the list must not move"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn manual_list_scroll_survives_editing_redraws() {
    let root = temp_root("edit_list_wheel");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut problem = sample_problem();
    let body = (0..30)
        .map(|i| format!("line-{i:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    problem.test_cases = (0..4)
        .map(|_| ReceivingTestCase {
            input: body.clone(),
            expected_output: "ok".into(),
        })
        .collect();
    helper.new_problem(problem);
    helper.handle_event(key(KeyCode::Char('e')));

    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let wheel = Event::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    });
    helper.handle_event(wheel);
    let scrolled = helper.tc_list.scroll_row;
    assert!(scrolled > 0);
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert_eq!(
        helper.tc_list.scroll_row, scrolled,
        "redraw must not snap back"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn mouse_wheel_scrolls_the_delete_list() {
    let root = temp_root("delete_list_wheel");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut problem = sample_problem();
    let body = (0..30)
        .map(|i| format!("line-{i:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    problem.test_cases = (0..4)
        .map(|_| ReceivingTestCase {
            input: body.clone(),
            expected_output: "ok".into(),
        })
        .collect();
    helper.new_problem(problem);
    helper.handle_event(key(KeyCode::Char('x')));
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let wheel = Event::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 1,
        row: 1,
        modifiers: KeyModifiers::NONE,
    });
    helper.handle_event(wheel);
    let scrolled = helper.tc_list.scroll_row;
    assert!(scrolled > 0);
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert_eq!(
        helper.tc_list.scroll_row, scrolled,
        "delete mode keeps manual scroll"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn clicking_a_pane_in_edit_mode_moves_the_focus() {
    let root = temp_root("click_focus");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

    helper.handle_event(key(KeyCode::Char('e')));
    terminal.draw(|f| helper.draw(f)).unwrap();

    let click = |rect: ratatui::layout::Rect| {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(ratatui::crossterm::event::MouseButton::Left),
            column: rect.x + 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        })
    };

    let expected_rect = helper.tc_list.testcases[0].expected_box.rect;
    helper.handle_event(click(expected_rect));
    assert!(matches!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Expected
    ));
    assert_eq!(helper.tc_list.active_area, 0);

    let input_rect = helper.tc_list.testcases[0].input_box.rect;
    helper.handle_event(click(input_rect));
    assert!(matches!(
        helper.tc_list.active_box,
        crate::components::testcase::ActiveBox::Input
    ));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn double_click_opens_a_cut_pane_only() {
    let root = temp_root("pane_dialog");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    // Everything in this box is already on screen: nothing to open.
    let rect = helper.tc_list.testcases[0].input_box.rect;
    let fits = Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: rect.x + 2,
        row: rect.y,
        modifiers: KeyModifiers::NONE,
    });
    helper.handle_event(fits.clone());
    helper.handle_event(fits);
    assert!(helper.pane_dialog.is_none(), "text that fits opens nothing");

    let wide = format!("1 2 {}", "9 ".repeat(80));
    helper.tc_list.testcases[0] = TestCase::new(&wide, "3");
    terminal.draw(|f| helper.draw(f)).unwrap();

    let rect = helper.tc_list.testcases[0].input_box.rect;
    let click = || {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 2,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        })
    };

    helper.handle_event(click());
    assert!(
        helper.pane_dialog.is_none(),
        "one click must not open the dialog"
    );
    helper.handle_event(click());
    let dialog = helper
        .pane_dialog
        .as_ref()
        .expect("double click opens the dialog");
    assert!(dialog.title.starts_with("Case 1 · input"));
    assert!(
        dialog
            .visible_lines()
            .iter()
            .any(|line| line.to_string() == wide)
    );

    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);

    helper.handle_event(key(KeyCode::Esc));
    assert!(helper.pane_dialog.is_none());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn pane_dialog_pans_horizontally() {
    let root = temp_root("pane_dialog_hscroll");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut problem = sample_problem();
    problem.test_cases[0].input = format!("START{}END", "x".repeat(300));
    helper.new_problem(problem);
    helper.open_pane_dialog(0, PaneKind::Input);

    let mut terminal = Terminal::new(TestBackend::new(60, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);
    let screen = |terminal: &Terminal<TestBackend>| {
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let dialog = helper.pane_dialog.as_ref().expect("dialog opened");
    assert_eq!(dialog.h_scroll, 0);
    assert!(dialog.viewport_width < 300);
    assert!(screen(&terminal).contains("START"));

    helper.handle_event(key(KeyCode::Right));
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert_eq!(helper.pane_dialog.as_ref().unwrap().h_scroll, 1);
    assert!(!screen(&terminal).contains("START"));

    helper.handle_event(key(KeyCode::Left));
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert_eq!(helper.pane_dialog.as_ref().unwrap().h_scroll, 0);
    assert!(screen(&terminal).contains("START"));

    let area = helper.pane_dialog.as_ref().unwrap().h_scroll_area;
    assert!(area.width > 1, "the horizontal scrollbar must be hittable");
    let buffer = terminal.backend().buffer();
    let gap_row = (0..area.width)
        .map(|x| buffer[(area.x + x, area.y - 1)].symbol())
        .collect::<String>();
    assert!(
        gap_row.chars().all(|c| c == ' '),
        "the horizontal scrollbar keeps a blank row above it: {gap_row:?}"
    );
    let mouse = |kind, column, row| {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };

    helper.handle_event(mouse(
        MouseEventKind::Down(MouseButton::Left),
        area.x + area.width - 1,
        area.y,
    ));
    let dialog = helper.pane_dialog.as_ref().unwrap();
    let max = dialog
        .content
        .max_width()
        .saturating_sub(dialog.viewport_width as usize);
    assert!(max > 0);
    assert_eq!(dialog.h_scroll, max, "clicking the track seeks to the end");

    helper.handle_event(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        area.x,
        area.y,
    ));
    assert_eq!(
        helper.pane_dialog.as_ref().unwrap().h_scroll,
        0,
        "dragging the scrollbar seeks back"
    );

    helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), area.x, area.y));
    assert!(helper.pane_dialog.as_ref().unwrap().h_scroll_drag.is_none());

    helper.handle_event(mouse(MouseEventKind::ScrollRight, area.x + 1, area.y));
    assert_eq!(helper.pane_dialog.as_ref().unwrap().h_scroll, 1);
    helper.handle_event(mouse(MouseEventKind::ScrollLeft, area.x + 1, area.y));
    assert_eq!(helper.pane_dialog.as_ref().unwrap().h_scroll, 0);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn pane_dialog_vertical_scrollbar_drags() {
    let root = temp_root("pane_dialog_vscroll");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let input = (0..100)
        .map(|index| format!("line-{index:03}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut problem = sample_problem();
    problem.test_cases = vec![ReceivingTestCase {
        input,
        expected_output: String::new(),
    }];
    helper.new_problem(problem);
    helper.open_pane_dialog(0, PaneKind::Input);

    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);
    let area = helper.pane_dialog.as_ref().unwrap().v_scroll_area;
    assert!(
        area.height > 2,
        "the pane dialog must expose a vertical scrollbar"
    );
    let buffer = terminal.backend().buffer();
    for row in area.y..area.y + area.height {
        assert_eq!(
            buffer[(area.x - 1, row)].symbol(),
            " ",
            "the vertical scrollbar keeps a blank column beside it"
        );
    }

    let mouse = |kind, column, row| {
        Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };
    let bottom = area.y + area.height - 2;
    helper.handle_event(mouse(
        MouseEventKind::Down(MouseButton::Left),
        area.x,
        bottom,
    ));
    assert!(
        helper.pane_dialog.as_ref().unwrap().scroll > 0,
        "clicking the track must seek down"
    );

    helper.handle_event(mouse(
        MouseEventKind::Drag(MouseButton::Left),
        area.x,
        area.y + 1,
    ));
    assert_eq!(
        helper.pane_dialog.as_ref().unwrap().scroll,
        0,
        "dragging to the top must seek back"
    );
    helper.handle_event(mouse(
        MouseEventKind::Up(MouseButton::Left),
        area.x,
        area.y + 1,
    ));
    assert!(helper.pane_dialog.as_ref().unwrap().v_scroll_drag.is_none());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn pane_dialog_only_closes_on_esc() {
    let root = temp_root("pane_dialog_close");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    helper.open_pane_dialog(0, PaneKind::Input);

    let click = |column, row| {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    };

    helper.handle_event(click(2, 2));
    assert!(
        helper.pane_dialog.is_some(),
        "a click inside must not close the dialog"
    );
    helper.handle_event(click(90, 28));
    assert!(
        helper.pane_dialog.is_some(),
        "a click outside must not close the dialog"
    );
    helper.handle_event(key(KeyCode::Enter));
    assert!(
        helper.pane_dialog.is_some(),
        "Enter must not close the dialog"
    );
    helper.handle_event(key(KeyCode::Char('q')));
    assert!(helper.pane_dialog.is_some(), "q must not close the dialog");

    helper.handle_event(key(KeyCode::Esc));
    assert!(helper.pane_dialog.is_none());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn paged_got_dialog_keeps_the_diff_and_reads_pages() {
    let root = temp_root("got_dialog_paged");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    let output = (0..20_001)
        .map(|index| format!("line-{index:05}"))
        .collect::<Vec<_>>()
        .join("\n");
    helper.tc_list.testcases[0].set_result(CaseVerdict::WA { ms: 1 }, output);
    helper.open_pane_dialog(0, PaneKind::Got);

    let dialog = helper.pane_dialog.as_ref().expect("dialog opened");
    assert!(matches!(dialog.content, DialogContent::Paged { .. }));
    assert_eq!(
        dialog.total_lines(),
        20_002,
        "one warning row plus the output"
    );
    assert_eq!(dialog.visible_lines().len(), GOT_PAGE_LINES);
    assert!(
        dialog.visible_lines()[0]
            .spans
            .iter()
            .any(|span| span.style.fg == Some(theme::error())),
        "paged WA output still gets its diff"
    );

    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    let buffer = terminal.backend().buffer();
    let first_screen = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        first_screen.contains("paged view"),
        "the first page must explain that it is paged:\n{first_screen}"
    );
    dump_screen(&terminal);

    helper.set_pane_dialog_scroll(1_000);
    terminal.draw(|f| helper.draw(f)).unwrap();
    let dialog = helper.pane_dialog.as_ref().expect("dialog still open");
    assert_eq!(
        dialog.visible_lines()[487].to_string(),
        "line-00999",
        "the second page must start at line 512 and line up with the scroll"
    );
    dump_screen(&terminal);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn safe_wa_output_keeps_its_diff_in_the_dialog() {
    let root = temp_root("got_dialog_diff");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    // Wider than the box, so it is cut and opens.
    helper.tc_list.testcases[0].set_result(CaseVerdict::WA { ms: 1 }, "4 ".repeat(60));
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let rect = helper.tc_list.testcases[0].got_box.rect;
    let click = || {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 2,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        })
    };
    helper.handle_event(click());
    helper.handle_event(click());

    let dialog = helper
        .pane_dialog
        .as_ref()
        .expect("double click opens the Got dialog");
    assert!(dialog.title.starts_with("Case 1 · got"));
    assert!(
        dialog
            .visible_lines()
            .iter()
            .flat_map(|line| &line.spans)
            .any(|span| span.style.fg == Some(theme::error())),
        "safe WA output keeps its red diff in the dialog"
    );
    assert!(
        dialog
            .visible_lines()
            .iter()
            .all(|line| !line.to_string().contains("too large"))
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn double_click_does_not_open_a_dialog_in_delete_mode() {
    let root = temp_root("pane_dialog_delete");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    helper.handle_event(key(KeyCode::Char('x')));
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let rect = helper.tc_list.testcases[0].input_box.rect;
    let click = || {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 2,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        })
    };
    helper.handle_event(click());
    helper.handle_event(click());
    assert!(
        helper.pane_dialog.is_none(),
        "delete mode must keep its own modal"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn directory_console_changes_dir() {
    let root = temp_root("dir");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(work.join("cses")).unwrap();

    let mut helper = Helper::new(work.clone(), &fs_ops);
    helper.handle_event(key(KeyCode::Char('d')));
    assert!(matches!(helper.input_mode, InputMode::Directory));

    type_text(&mut helper, "cd cses");
    helper.handle_event(key(KeyCode::Enter));

    assert_eq!(
        helper.dir_terminal.cur_dir,
        work.join("cses").canonicalize().unwrap()
    );

    helper.handle_event(key(KeyCode::Esc));
    assert!(matches!(helper.input_mode, InputMode::Normal));

    let _ = std::fs::remove_dir_all(&root);
}

/// `ls` opens its list over the cases: the header keeps its height, the
/// command line its place and the keyboard. Every one-line answer is in the
/// console at the bottom.
#[test]
fn the_list_opens_on_a_sheet_and_the_header_stays() {
    let root = temp_root("ls_sheet");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(work.join("round912")).unwrap();
    std::fs::write(work.join("A.cpp"), "").unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
    helper.handle_event(key(KeyCode::Char('d')));
    terminal.draw(|f| helper.draw(f)).unwrap();
    let input_row = (0..30)
        .find(|y| row_text(&terminal, *y).contains("cd <path>"))
        .expect("the command line");
    let resting = helper.header_area;

    enter(&mut helper, "ls");
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);
    let screen = screen_text(&terminal);
    assert!(helper.open_sheet() == Some(view::Sheet::List));
    assert_eq!(helper.header_area, resting);
    assert!(row_text(&terminal, input_row + 1).starts_with('▁'));
    let title = row_text(&terminal, 25);
    assert!(title.contains("problems · 2 items"), "{screen}");
    assert!(title.trim_end().ends_with("  close"), "{screen}");
    let entries = row_text(&terminal, 27);
    let icon = crate::components::dir_terminal::file_icon;
    let folder = format!("{} round912/", icon(true, "").0);
    let file = format!("{} A.cpp", icon(false, "A.cpp").0);
    assert!(
        entries.starts_with(&format!("  {folder}   {file}")),
        "{screen}"
    );
    let console = row_text(&terminal, 29);
    assert!(
        console
            .trim_end()
            .ends_with(&format!(" Esc to close   {}", icons::HELP)),
        "{console}"
    );

    // Help lists the list's keys, and closes back to it.
    helper.handle_event(Event::Key(KeyEvent::new(
        KeyCode::Char('h'),
        KeyModifiers::CONTROL,
    )));
    terminal.draw(|f| helper.draw(f)).unwrap();
    let help = screen_text(&terminal);
    assert!(help.contains("PgUp/PgDn") && help.contains("close list"));
    helper.handle_event(key(KeyCode::Esc));

    // Moving in the line keeps the list, typing closes it.
    type_text(&mut helper, "p");
    assert!(helper.open_sheet().is_none(), "typing closes the list");
    helper.handle_event(key(KeyCode::Backspace));
    enter(&mut helper, "ls");
    helper.handle_event(key(KeyCode::Up));
    helper.handle_event(key(KeyCode::Left));
    assert!(helper.open_sheet().is_some());
    helper.handle_event(key(KeyCode::Backspace));
    assert!(helper.open_sheet().is_none(), "so does deleting");
    helper.handle_event(key(KeyCode::Delete));

    // Esc closes the list, then the console; its button is the same.
    for button in [false, true] {
        enter(&mut helper, "ls");
        terminal.draw(|f| helper.draw(f)).unwrap();
        if button {
            click(&mut helper, &terminal, " close ");
        } else {
            helper.handle_event(key(KeyCode::Esc));
        }
        assert!(helper.open_sheet().is_none());
        assert!(matches!(helper.input_mode, InputMode::Directory));
    }

    // A failed command stays, its reason in the console; the next one that
    // works takes both away.
    enter(&mut helper, "cd nowhere");
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert!(row_text(&terminal, input_row).contains("cd nowhere"));
    assert!(row_text(&terminal, 29).contains("no such directory — nowhere"));
    assert_eq!(helper.header_area, resting);
    for _ in 0.."nowhere".len() {
        helper.handle_event(key(KeyCode::Backspace));
    }
    enter(&mut helper, "round912");
    assert!(helper.dir_terminal.cur_dir.ends_with("round912"));
    assert_eq!(helper.status.text(), None);

    enter(&mut helper, "ls");
    assert!(helper.open_sheet().is_none(), "nothing to list");
    assert_eq!(helper.status.text(), Some("empty directory"));

    // The confirmation takes the list's place.
    enter(&mut helper, "cd ..");
    enter(&mut helper, "ls");
    enter(&mut helper, "rm -r round912");
    assert!(helper.open_sheet() == Some(view::Sheet::Remove));
    helper.handle_event(key(KeyCode::Esc));
    assert!(helper.open_sheet().is_none());

    helper.handle_event(key(KeyCode::Esc));
    assert!(matches!(helper.input_mode, InputMode::Normal));

    let _ = std::fs::remove_dir_all(&root);
}

/// Types `command` and presses Enter.
fn enter(helper: &mut Helper, command: &str) {
    type_text(helper, command);
    helper.handle_event(key(KeyCode::Enter));
}

fn command_line(helper: &Helper) -> String {
    helper.dir_terminal.input_area.lines().join("\n")
}

#[test]
fn clicking_a_listed_folder_fills_the_command_line() {
    let root = temp_root("list_click");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    for folder in ["cp/round912", "cp/round913", "My Folder"] {
        std::fs::create_dir_all(work.join(folder)).unwrap();
    }
    std::fs::write(work.join("A.cpp"), "").unwrap();
    let work = work.canonicalize().unwrap();

    for compact in [false, true] {
        let mut helper = judged_helper(work.clone(), &fs_ops);
        helper.config_menu.compact = compact;
        helper.handle_event(key(KeyCode::Char('d')));
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let mut click_on = |helper: &mut Helper, text: &str| {
            terminal.draw(|f| helper.draw(f)).unwrap();
            let sent = click(helper, &terminal, text);
            assert!(sent.is_none(), "a click only types");
            terminal.draw(|f| helper.draw(f)).unwrap();
            dump_screen(&terminal);
            assert!(
                helper.open_sheet() == Some(view::Sheet::List),
                "it stays open"
            );
        };

        enter(&mut helper, "ls");
        click_on(&mut helper, "cp/");
        assert_eq!(command_line(&helper), "cd cp/");
        assert_eq!(helper.dir_terminal.input_area.cursor(), (0, 6));
        assert_eq!(helper.dir_terminal.cur_dir, work, "nothing ran");
        click_on(&mut helper, "My Folder/");
        assert_eq!(command_line(&helper), r"cd My\ Folder/", "it replaced cp/");
        click_on(&mut helper, "A.cpp");
        assert_eq!(
            command_line(&helper),
            r"cd My\ Folder/",
            "files are not for cd"
        );
        assert_eq!(helper.dir_terminal.cur_dir, work);
        helper.handle_event(key(KeyCode::Enter));
        assert_eq!(helper.dir_terminal.cur_dir, work.join("My Folder"));
        assert!(helper.open_sheet().is_none());

        // From another folder the path works from here.
        enter(&mut helper, "cd ..");
        enter(&mut helper, "ls cp");
        click_on(&mut helper, "round913/");
        assert_eq!(command_line(&helper), "cd cp/round913/");
        helper.handle_event(key(KeyCode::Enter));
        assert_eq!(helper.dir_terminal.cur_dir, work.join("cp/round913"));

        // After Tab, the click finishes what was being typed.
        enter(&mut helper, "cd ..");
        type_text(&mut helper, "rm -r a ro");
        helper.handle_event(key(KeyCode::Tab));
        assert_eq!(command_line(&helper), "rm -r a round91");
        click_on(&mut helper, "round912/");
        assert_eq!(command_line(&helper), "rm -r a round912/");
        click_on(&mut helper, "round913/");
        assert_eq!(command_line(&helper), "rm -r a round913/");
        assert!(work.join("cp/round913").exists());
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// Letting go somewhere else is a way out, only what can be clicked lights
/// up, and nothing under a sheet can be clicked, the list included.
#[test]
fn the_list_answers_the_pointer_only_where_it_is_on_top() {
    let root = temp_root("list_pointer");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(work.join("round912")).unwrap();
    std::fs::create_dir_all(work.join("round913")).unwrap();
    std::fs::write(work.join("A.cpp"), "").unwrap();
    let mut helper = judged_helper(work, &fs_ops);
    helper.handle_event(key(KeyCode::Char('d')));
    enter(&mut helper, "ls");
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let left = MouseButton::Left;
    let first = find(&terminal, "round912/");
    let second = find(&terminal, "round913/");
    let file = find(&terminal, "A.cpp");
    helper.handle_event(mouse(MouseEventKind::Down(left), first));
    helper.handle_event(mouse(MouseEventKind::Drag(left), second));
    helper.handle_event(mouse(MouseEventKind::Up(left), second));
    assert_eq!(command_line(&helper), "");

    let mut ground = |helper: &mut Helper, at: Position| {
        helper.handle_event(mouse(MouseEventKind::Moved, at));
        terminal.draw(|f| helper.draw(f)).unwrap();
        terminal.backend().buffer()[(at.x, at.y)].bg
    };
    let hover = crate::components::ui::hover();
    assert_eq!(ground(&mut helper, first), hover);
    assert_ne!(ground(&mut helper, file), hover);
    type_text(&mut helper, "rm ");
    helper.handle_event(key(KeyCode::Tab));
    assert_eq!(ground(&mut helper, file), hover, "rm takes files");

    let covered = |helper: &mut Helper| {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| helper.draw(f)).unwrap();
        let before = command_line(helper);
        for at in [first, second, file] {
            helper.handle_event(mouse(MouseEventKind::Down(left), at));
            helper.handle_event(mouse(MouseEventKind::Up(left), at));
        }
        assert_eq!(command_line(helper), before);
    };
    helper.open_text_dialog("Message", "long");
    covered(&mut helper);
    helper.pane_dialog = None;
    helper.show_help = true;
    covered(&mut helper);

    let _ = std::fs::remove_dir_all(&root);
}

/// Wheel, pages and the `Tab` pick in a list longer than its sheet.
#[test]
fn a_long_list_scrolls_and_keeps_the_tab_pick_in_view() {
    let root = temp_root("list_long");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    let other = root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    for index in 0..90 {
        std::fs::create_dir_all(work.join(format!("round{index:03}"))).unwrap();
    }

    for compact in [false, true] {
        let smallest = (
            crate::components::splash::MIN_WIDTH,
            view::frame_layout(compact).min_height(),
        );
        for (width, height) in [smallest, (60, 30), (80, 24), (110, 35)] {
            let mut helper = judged_helper(other.clone(), &fs_ops);
            helper.dir_terminal.cur_dir = work.clone();
            helper.config_menu.compact = compact;
            helper.handle_event(key(KeyCode::Char('d')));
            enter(&mut helper, "ls");
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut draw = |helper: &mut Helper| {
                terminal.draw(|f| helper.draw(f)).unwrap();
                screen_text(&terminal)
            };
            let on_list = Position::new(5, height - 4);
            let wheel = |helper: &mut Helper, down: bool| {
                let kind = if down {
                    MouseEventKind::ScrollDown
                } else {
                    MouseEventKind::ScrollUp
                };
                helper.handle_event(mouse(kind, on_list));
            };

            let top = draw(&mut helper);
            let columns = top
                .lines()
                .find(|row| row.contains("round000/"))
                .map(|row| row.matches("round").count())
                .expect("the first row");
            let page = columns * 8;
            assert!(top.contains(&format!("1-{page} of 90 items")), "{top}");
            let cases = helper.tc_list.testcases[0].area.rect;
            wheel(&mut helper, true);
            let screen = draw(&mut helper);
            let same = helper.tc_list.testcases[0].area.rect;
            assert_eq!(same, cases, "what is under the list stays put");
            assert!(!screen.contains("round000/"), "{screen}");
            let next = format!("{}-{} of 90", columns + 1, page + columns);
            assert!(screen.contains(&next), "{screen}");
            wheel(&mut helper, false);
            assert_eq!(draw(&mut helper), top);
            helper.handle_event(key(KeyCode::PageDown));
            let screen = draw(&mut helper);
            let first = format!("round{page:03}/");
            assert!(screen.contains(&first), "{screen}");

            // A click after scrolling is on what is there now.
            terminal.draw(|f| helper.draw(f)).unwrap();
            click(&mut helper, &terminal, &first);
            assert_eq!(command_line(&helper), format!("cd {first}"));

            // Tab walks through all of them, each in view and set apart by
            // its ground and by being bold.
            helper.handle_event(key(KeyCode::Esc));
            for _ in 0..first.len() {
                helper.handle_event(key(KeyCode::Backspace));
            }
            type_text(&mut helper, "r");
            helper.handle_event(key(KeyCode::Tab));
            assert_eq!(command_line(&helper), "cd round0");
            for index in (0..90).chain([0]) {
                helper.handle_event(key(KeyCode::Tab));
                let name = format!("round{index:03}/");
                assert_eq!(command_line(&helper), format!("cd {name}"));
                terminal.draw(|f| helper.draw(f)).unwrap();
                let sheet_top = find(&terminal, " of 90 items").y;
                let at = find_from(&terminal, &name, sheet_top);
                let cell = &terminal.backend().buffer()[(at.x, at.y)];
                assert!(cell.modifier.contains(ratatui::style::Modifier::BOLD));
                assert_ne!(cell.bg, theme::surface(), "{name}");
            }
            dump_screen(&terminal);
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A helper with an accepted, a wrong-answer and a runtime-error case, and
/// one submission out.
fn judged_helper(work: PathBuf, fs_ops: &FsOps) -> Helper {
    let mut helper = Helper::new(work, fs_ops);
    let mut problem = sample_problem();
    problem.test_cases.push(ReceivingTestCase {
        input: "3\n1 2 3".into(),
        expected_output: "6".into(),
    });
    helper.new_problem(problem);
    stream(
        &mut helper,
        vec![
            success("3\n", 4, true),
            success("0\n", 9, false),
            Verdict::RuntimeError {
                error: "killed by SIGSEGV — invalid memory access".into(),
                stdout: "1".into(),
            },
        ],
    );
    helper.handle_event(key(KeyCode::Char('s')));
    helper.handle_event(key(KeyCode::Enter));
    helper
}

/// `ZCH_DUMP=1 cargo test every_area -- --nocapture` prints each size.
#[test]
fn every_area_is_in_place_at_each_size() {
    let root = temp_root("areas");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(work.join("round912")).unwrap();
    std::fs::write(work.join("A.cpp"), "").unwrap();
    let mut helper = judged_helper(work, &fs_ops);
    helper.handle_event(key(KeyCode::Char('d')));

    // The minimum for each layout, a narrow split, and a wide window.
    for compact in [false, true] {
        helper.config_menu.compact = compact;
        let minimum = (
            crate::components::splash::MIN_WIDTH,
            view::frame_layout(compact).min_height(),
        );
        for (width, height) in [minimum, (60, 30), (110, 35)] {
            helper.dir_terminal.close_list();
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|f| helper.draw(f)).unwrap();
            dump_screen(&terminal);
            let screen = screen_text(&terminal);
            assert!(!screen.contains("too small"), "{screen}");
            assert!(screen.contains("Submissions"), "{screen}");
            assert!(
                row_text(&terminal, height - 1).contains(icons::HELP),
                "{screen}"
            );
            assert_eq!(helper.tc_list.testcases[1].row_height(), 11);

            let buffer = terminal.backend().buffer();
            for tc in &helper.tc_list.testcases {
                let boxes = [tc.input_box.rect, tc.expected_box.rect, tc.got_box.rect];
                for (rect, text) in boxes.into_iter().zip(tc.text_regions()) {
                    if !rect.is_empty() {
                        assert_eq!(buffer[(rect.x, rect.y)].symbol(), "▐", "{rect:?}\n{screen}");
                    }
                    assert_eq!(text.intersection(rect), text, "text stays in its box");
                }
            }

            let header = helper.header_area;
            enter(&mut helper, "ls");
            terminal.draw(|f| helper.draw(f)).unwrap();
            dump_screen(&terminal);
            // Up from the console: its title, a blank row, then the entries.
            let screen = screen_text(&terminal);
            let title = find(&terminal, "problems · 3 items").y;
            assert_eq!(row_text(&terminal, title + 1).trim(), "", "{screen}");
            assert!(row_text(&terminal, title + 2).contains("round912/"));
            assert!(find(&terminal, " A.cpp").y < height - 2, "{screen}");
            assert_eq!(row_text(&terminal, height - 2).trim(), "", "{screen}");
            assert_eq!(helper.header_area, header, "the header keeps its height");
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// In the compact layout, the header is one row, padded by all but the edge
/// of the rows around it: the folder's parents give way first, then the
/// problem's name. `d` turns it into the console.
#[test]
fn the_header_is_one_line_that_becomes_the_console() {
    let root = temp_root("header");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems").join("round912");
    std::fs::create_dir_all(work.join("extra")).unwrap();
    let mut helper = judged_helper(work, &fs_ops);
    helper.config_menu.compact = true;

    let draw = |helper: &mut Helper, width: u16| {
        let mut terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
        terminal.draw(|f| helper.draw(f)).unwrap();
        dump_screen(&terminal);
        assert!(row_text(&terminal, 0).starts_with('▔'));
        terminal
    };
    let widths = [crate::components::splash::MIN_WIDTH, 60, 110];
    for width in widths {
        let terminal = draw(&mut helper, width);
        let row = row_text(&terminal, 1);
        assert!(row.contains("zch") && row.contains("round912"), "{row}");
        assert!(row.trim_end().ends_with("● E_Prime_Destruction"), "{row}");
        assert!(row_text(&terminal, 2).starts_with('▁'));
        assert_eq!(row_text(&terminal, 3).trim(), "");
        // The footer is one row.
        assert!(row_text(&terminal, 23).contains(icons::HELP));
    }

    helper.handle_event(key(KeyCode::Char('d')));
    type_text(&mut helper, "ls");
    let row = row_text(&draw(&mut helper, 60), 1);
    assert!(row.contains("❯ ls") && row.contains("round912"), "{row}");
    assert!(!row.contains("E_Prime"), "{row}");
    helper.handle_event(key(KeyCode::Enter));
    let terminal = draw(&mut helper, 60);
    assert!(row_text(&terminal, 1).contains("❯ "));
    assert!(row_text(&terminal, 2).starts_with('▁'));
    assert!(row_text(&terminal, 21).contains("extra/"));
    helper.handle_event(key(KeyCode::Esc));

    // A long problem name loses its end; the current folder stays whole.
    helper.handle_event(key(KeyCode::Esc));
    helper.active_problem.as_mut().unwrap().name = "Long".repeat(40);
    for width in widths {
        let row = row_text(&draw(&mut helper, width), 1);
        assert!(row.contains("zch") && row.contains("round912"), "{row}");
        assert!(row.contains("● Long") && row.contains('…'), "{row}");
    }
    // Two long names share the row.
    helper.dir_terminal.cur_dir = PathBuf::from("/").join("folder".repeat(20));
    let row = row_text(&draw(&mut helper, 60), 1);
    assert!(row.contains("folderfolder"), "{row}");
    assert!(row.contains("● Long"), "{row}");

    let _ = std::fs::remove_dir_all(&root);
}

/// Resting on the folder or the problem drops a card with that one alone,
/// in full, and clicking it copies. It closes when the pointer leaves or
/// stops, on a key, and under a sheet.
#[test]
fn the_header_card_shows_and_copies_what_is_under_the_pointer() {
    let root = temp_root("header_card");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let mut helper = judged_helper(work, &fs_ops);
    helper.config_menu.compact = true;
    let name = "H__Recover_Binary_Search_Tree_From_Its_Preorder";
    helper.active_problem.as_mut().unwrap().name = name.into();
    let path = "/cp/learncp/data-structures/binary-tree";
    helper.dir_terminal.cur_dir = PathBuf::from(path);
    let mouse = |kind, at: Position| {
        Event::Mouse(ratatui::crossterm::event::MouseEvent {
            kind,
            column: at.x,
            row: at.y,
            modifiers: KeyModifiers::NONE,
        })
    };
    let mut terminal = Terminal::new(TestBackend::new(64, 24)).unwrap();
    let mut draw = |helper: &mut Helper| {
        terminal.draw(|f| helper.draw(f)).unwrap();
        dump_screen(&terminal);
        // Below the header, which has both names itself.
        (3..24)
            .map(|y| row_text(&terminal, y))
            .collect::<Vec<_>>()
            .join("\n")
    };

    draw(&mut helper);
    let at = |helper: &Helper, item| {
        let found = helper.header_text.iter().find(|(i, _)| *i == item);
        found.unwrap().1.as_position()
    };
    let on_folder = at(&helper, HeaderItem::Folder);
    let on_name = at(&helper, HeaderItem::Problem);
    let away = Position::new(30, 15);
    helper.handle_event(mouse(MouseEventKind::Moved, on_folder));
    assert!(!draw(&mut helper).contains(" copy "), "not while passing");
    helper.handle_event(mouse(MouseEventKind::Moved, away));
    assert!(helper.header_card.is_none());

    helper.handle_event(mouse(MouseEventKind::Moved, on_folder));
    helper.header_card.as_mut().unwrap().opens_at = Instant::now();
    assert_eq!(
        helper.frame_interval(Instant::now()),
        Some(Duration::ZERO),
        "drawn as soon as it is due"
    );
    let screen = draw(&mut helper);
    assert!(screen.contains(path) && !screen.contains(name), "{screen}");
    assert_eq!(screen.matches(" copy ").count(), 1, "{screen}");

    // Straight on to the other one, which replaces it.
    helper.handle_event(mouse(MouseEventKind::Moved, on_name));
    let screen = draw(&mut helper);
    assert!(screen.contains(name) && !screen.contains(path), "{screen}");

    for (item, position, text) in [
        (HeaderItem::Problem, on_name, name),
        (HeaderItem::Folder, on_folder, path),
    ] {
        helper.handle_event(mouse(MouseEventKind::Moved, position));
        draw(&mut helper);
        // Down across the header's edge, onto the card, and a click.
        let card = helper.header_card.as_ref().unwrap().area;
        for y in [card.y - 1, card.y, card.y + 1] {
            helper.handle_event(mouse(MouseEventKind::Moved, Position::new(card.x + 3, y)));
            assert!(helper.header_card.is_some(), "still on the way");
        }
        let on_card = Position::new(card.x + 3, card.y + 1);
        helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), on_card));
        helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), on_card));
        assert!(helper.header_card.as_ref().unwrap().copied);
        assert!(draw(&mut helper).contains("copied"));
        assert_eq!(helper.header_item_text(item).as_deref(), Some(text));
    }

    // It goes by itself when the pointer has left the terminal.
    helper.header_card.as_mut().unwrap().moved_at -= Duration::from_secs(10);
    draw(&mut helper);
    assert!(helper.header_card.is_none());

    // Text too long for the screen wraps.
    helper.active_problem.as_mut().unwrap().name = "Long_".repeat(30);
    draw(&mut helper);
    // A click opens it at once; a key and a sheet close it.
    let on_name = at(&helper, HeaderItem::Problem);
    helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), on_name));
    helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), on_name));
    assert_eq!(draw(&mut helper).matches("Long_").count() / 25, 1);
    assert!(helper.header_card.as_ref().unwrap().area.height > 4);
    helper.handle_event(key(KeyCode::Char('n')));
    assert!(helper.header_card.is_none());
    draw(&mut helper);
    helper.handle_event(mouse(MouseEventKind::Moved, on_name));
    assert!(helper.header_card.is_none(), "not under a sheet");

    let _ = std::fs::remove_dir_all(&root);
}

/// A case scrolled half off screen keeps selectable text exactly where its
/// text is, down to the row at the edge of the list.
#[test]
fn text_areas_follow_a_half_scrolled_case() {
    let root = temp_root("half_scrolled");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let mut helper = judged_helper(work, &fs_ops);
    for tc in &mut helper.tc_list.testcases {
        tc.collapsed = false;
    }

    let mut terminal = Terminal::new(TestBackend::new(60, 23)).unwrap();
    for (compact, list_top) in [(false, 6u16), (true, 4u16)] {
        helper.config_menu.compact = compact;
        helper.tc_list.scroll_row = 0;
        let body_height = {
            terminal.draw(|f| helper.draw(f)).unwrap();
            helper.tc_list.available_height
        };
        let total: usize = helper
            .tc_list
            .testcases
            .iter()
            .map(TestCase::row_height)
            .sum();
        assert!(total > body_height, "the list must scroll");
        for scroll in 0..=total - body_height {
            // The wheel path, so the draw does not scroll back.
            helper.tc_list.scroll_row = scroll;
            terminal.draw(|f| helper.draw(f)).unwrap();
            let screen = screen_text(&terminal);
            let buffer = terminal.backend().buffer();
            let list_rows = list_top..list_top + body_height as u16;
            for tc in &helper.tc_list.testcases {
                for (pane, text) in [&tc.input_box, &tc.expected_box, &tc.got_box]
                    .into_iter()
                    .zip(tc.text_regions())
                {
                    if pane.rect.is_empty() {
                        continue;
                    }
                    // Every row with text on it can be selected.
                    let text_x = pane.rect.x + 3;
                    for y in pane.rect.top()..pane.rect.bottom() {
                        let edge = buffer[(pane.rect.x, y)].symbol();
                        if edge == "▐" && buffer[(text_x, y)].symbol() != " " {
                            assert!(text.contains((text_x, y).into()), "{scroll}\n{screen}");
                        }
                    }
                    assert!(
                        text.is_empty()
                            || (list_rows.contains(&text.y) && text.bottom() <= list_rows.end),
                        "{text:?} leaves the list\n{screen}"
                    );
                }
            }
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// The theme previews live while the sheet is open, is saved with it, and
/// goes back when the config cannot be written.
#[test]
fn a_theme_that_cannot_be_saved_goes_back() {
    let root = temp_root("theme_config");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let next_theme = |helper: &mut Helper| {
        helper.handle_event(key(KeyCode::Char('c')));
        for _ in 0..2 {
            helper.handle_event(key(KeyCode::Tab));
        }
        helper.handle_event(key(KeyCode::Right));
    };

    let mut helper = Helper::new(work, &fs_ops);
    next_theme(&mut helper);
    let saved = theme::active();
    assert_ne!(saved, theme::ThemeName::Prsweet, "previewed");
    // The whole sheet fits at the minimum size.
    let (width, height) = (
        crate::components::splash::MIN_WIDTH,
        view::FULL.min_height(),
    );
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);
    let screen = screen_text(&terminal);
    for text in ["theme", "editor", "submits as Codeforces"] {
        assert!(screen.contains(text), "{text} missing:\n{screen}");
    }
    helper.handle_event(key(KeyCode::Esc));
    assert_eq!(fs_ops.load_config().0.theme, saved);

    // A folder where the config file goes makes the save fail.
    next_theme(&mut helper);
    assert_ne!(theme::active(), saved);
    std::fs::remove_file(root.join("config.json")).unwrap();
    std::fs::create_dir_all(root.join("config.json/taken")).unwrap();
    helper.handle_event(key(KeyCode::Esc));
    assert_eq!(helper.status.tone(), Some(Tone::Error));
    assert_eq!(theme::active(), saved, "back to what was saved");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn compact_setting_previews_saves_and_reverts() {
    let root = temp_root("compact_config");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let base = UserConfig {
        extra_flags: vec!["-O2".to_string()],
        ..Default::default()
    };
    assert!(fs_ops.save_config(&base));
    let raw_off = std::fs::read_to_string(root.join("config.json")).unwrap();
    assert!(
        !raw_off.contains("compact"),
        "false is not written: {raw_off}"
    );

    let mut helper = Helper::new(work.clone(), &fs_ops);
    assert!(!helper.config_menu.compact, "loaded as false by default");

    // Toggle via keys: live preview changes before saving, and every field fits at 80x24.
    helper.handle_event(key(KeyCode::Char('c')));
    for _ in 0..3 {
        helper.handle_event(key(KeyCode::Tab));
    }
    helper.handle_event(key(KeyCode::Right));
    assert!(helper.config_menu.compact, "previewed live");
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    dump_screen(&terminal);
    let screen = screen_text(&terminal);
    for text in [
        "language",
        "compile flags",
        "-O2",
        "add a flag",
        "theme",
        "compact",
        "‹ on ›",
        "editor",
        "opens problems with",
        "submits as Codeforces language",
    ] {
        assert!(
            screen.contains(text),
            "{text:?} missing at 80x24:\n{screen}"
        );
    }

    helper.handle_event(key(KeyCode::Esc));
    assert!(helper.config_menu.compact, "stays at saved value");
    let raw_on = std::fs::read_to_string(root.join("config.json")).unwrap();
    assert!(raw_on.contains(r#""compact": true"#), "{raw_on}");
    assert!(fs_ops.load_config().0.compact);

    // Start-up picks up the saved value.
    let mut helper = Helper::new(work, &fs_ops);
    assert!(helper.config_menu.compact, "loaded at start-up");

    // Toggle via mouse; a folder where config.json goes makes save fail and reverts it.
    helper.handle_event(key(KeyCode::Char('c')));
    terminal.draw(|f| helper.draw(f)).unwrap();
    click(&mut helper, &terminal, "‹ on ›");
    assert!(!helper.config_menu.compact, "mouse previewed live");
    std::fs::remove_file(root.join("config.json")).unwrap();
    std::fs::create_dir_all(root.join("config.json/taken")).unwrap();
    helper.handle_event(key(KeyCode::Esc));
    assert_eq!(helper.status.tone(), Some(Tone::Error));
    assert!(helper.config_menu.compact, "reverted when save failed");

    // Restore config.json with compact: true, preview false, then import a problem.
    std::fs::remove_dir_all(root.join("config.json")).unwrap();
    assert!(fs_ops.save_config(&UserConfig {
        compact: true,
        ..base
    }));
    helper.handle_event(key(KeyCode::Char('c')));
    for _ in 0..3 {
        helper.handle_event(key(KeyCode::Tab));
    }
    helper.handle_event(key(KeyCode::Left));
    assert!(!helper.config_menu.compact, "previewed live");
    helper.new_problem(sample_problem());
    assert!(matches!(helper.input_mode, InputMode::Normal));
    assert!(
        helper.config_menu.compact,
        "reverted when an imported problem closed the sheet"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn external_command_loads_file_by_stem() {
    let root = temp_root("external");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work.clone(), &fs_ops);
    let code_path = helper.new_problem(sample_problem()).unwrap();

    let mut fresh = Helper::new(work, &fs_ops);
    let (_, reply) = fresh.external_command(Some(code_path.clone()), RunAction::Add);
    assert!(reply.is_ok());
    assert!(matches!(fresh.input_mode, InputMode::Editing));
    assert_eq!(fresh.tc_list.testcases.len(), 3);
    assert!(fresh.active_problem.is_some());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn run_without_stored_cases_starts_an_interactive_session() {
    let root = temp_root("interactive_start");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    assert!(fs_ops.save_config(&UserConfig {
        language: Language::Python,
        extra_flags: vec![],
        ..Default::default()
    }));

    let code_path = work.join("Solo.py");
    std::fs::write(&code_path, "print('hi')\n").unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let (command, reply) = helper.external_command(Some(code_path), RunAction::Run);
    assert!(reply.is_ok());
    assert!(matches!(
        command,
        Some(PassingCommand::ToRunner(RunnerCommand::Interact { .. }))
    ));
    assert!(
        helper.tc_list.testcases.is_empty(),
        "a session must not invent a smoke case"
    );
    assert!(!helper.running);
    assert!(matches!(helper.input_mode, InputMode::Session));
    let first = helper
        .session
        .as_ref()
        .expect("the session should exist immediately");
    assert!(first.alive);
    assert!(!first.stopping);
    let first_id = first.id;

    // Running again retires the first session and starts a fresh one.
    let (command, reply) = helper.external_command(None, RunAction::Run);
    assert!(reply.is_ok());
    assert!(matches!(
        command,
        Some(PassingCommand::ToRunner(RunnerCommand::Interact { .. }))
    ));
    let second = helper.session.as_ref().expect("a session should exist");
    assert_eq!(second.id, first_id + 1);
    assert!(second.alive);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn session_output_keeps_prompts_before_the_echo() {
    let (input_tx, _input_rx) = mpsc::channel();
    let mut session = InteractiveSession::new(
        1,
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicI32::new(0)),
        input_tx,
    );
    session.push_stream(TranscriptKind::Out, "n = ");
    session.push_you("5".to_string());
    session.push_stream(TranscriptKind::Out, "5\n");
    session.push_stream(TranscriptKind::Status, "exited\n");

    let rows: Vec<(TranscriptKind, &str)> = session
        .lines
        .iter()
        .map(|line| (line.kind, line.text.as_str()))
        .collect();
    assert_eq!(
        rows,
        vec![
            (TranscriptKind::Out, "n = "),
            (TranscriptKind::You, "5"),
            (TranscriptKind::Out, "5"),
            (TranscriptKind::Status, "exited"),
        ]
    );
    assert!(session.partial.is_empty());
}

#[test]
fn session_status_never_merges_into_stdout() {
    let (input_tx, _input_rx) = mpsc::channel();
    let mut session = InteractiveSession::new(
        1,
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicI32::new(0)),
        input_tx,
    );
    session.push_stream(TranscriptKind::Out, "prompt: ");
    session.push_stream(TranscriptKind::Status, "running");
    assert_eq!(session.lines.len(), 2);
    assert_eq!(session.lines[0].kind, TranscriptKind::Out);
    assert_eq!(session.lines[0].text, "prompt: ");
    assert_eq!(session.lines[1].kind, TranscriptKind::Status);
    assert_eq!(session.lines[1].text, "running");
    assert!(session.partial.is_empty());
}

#[test]
fn completing_a_partial_does_not_move_a_scrolled_transcript() {
    let (input_tx, _input_rx) = mpsc::channel();
    let mut session = InteractiveSession::new(
        1,
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicI32::new(0)),
        input_tx,
    );
    for index in 0..50 {
        session.push_stream(TranscriptKind::Out, &format!("line {index}\n"));
    }
    session.push_stream(TranscriptKind::Out, "prompt: ");
    session.scroll_back(5);
    session.push_stream(TranscriptKind::Out, "answer\n");

    assert_eq!(session.lines.len(), 51);
    assert_eq!(
        session.scroll, 5,
        "finishing the visible partial must not move the view"
    );

    // A genuinely new line is appended below the view, so the distance
    // from the tail grows and the same content stays on screen.
    session.push_stream(TranscriptKind::Out, "next\n");
    assert_eq!(session.scroll, 6);
}

#[test]
fn interactive_session_renders_the_transcript_and_input() {
    let root = temp_root("interactive_render");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    assert!(fs_ops.save_config(&UserConfig {
        language: Language::Python,
        extra_flags: vec![],
        ..Default::default()
    }));
    let code_path = work.join("Solo.py");
    std::fs::write(&code_path, "print(input())\n").unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let (command, _) = helper.external_command(Some(code_path), RunAction::Run);
    assert!(matches!(
        command,
        Some(PassingCommand::ToRunner(RunnerCommand::Interact { .. }))
    ));
    let session_id = helper.session.as_ref().expect("a session").id;
    helper.session_chunk(session_id, SessionStream::Out, "n = ".to_string());
    type_text(&mut helper, "5");
    helper.handle_event(key(KeyCode::Enter));

    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    let buffer = terminal.backend().buffer();
    let row = |y| {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
    };
    let screen = (0..buffer.area.height)
        .map(row)
        .collect::<Vec<_>>()
        .join("\n");

    assert!(screen.contains("interactive"), "{screen}");
    assert!(screen.contains("n = "), "{screen}");
    assert!(screen.contains("❯ 5"), "{screen}");
    assert!(screen.contains("SESSION"), "{screen}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ctrl_d_and_ctrl_c_are_sent_to_the_session() {
    let root = temp_root("interactive_keys");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    assert!(fs_ops.save_config(&UserConfig {
        language: Language::Python,
        extra_flags: vec![],
        ..Default::default()
    }));
    let code_path = work.join("Solo.py");
    std::fs::write(&code_path, "input()\n").unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let (command, _) = helper.external_command(Some(code_path), RunAction::Run);
    let Some(PassingCommand::ToRunner(RunnerCommand::Interact { input, .. })) = command else {
        panic!("expected an interactive command");
    };

    helper.handle_event(Event::Key(KeyEvent::new(
        KeyCode::Char('d'),
        KeyModifiers::CONTROL,
    )));
    assert_eq!(
        input.recv_timeout(Duration::from_millis(100)).unwrap(),
        SessionInput::Eof
    );
    helper.handle_event(Event::Key(KeyEvent::new(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
    )));
    assert_eq!(
        input.recv_timeout(Duration::from_millis(100)).unwrap(),
        SessionInput::Interrupt
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn external_command_reports_missing_files() {
    let root = temp_root("external_missing");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let (command, reply) = helper.external_command(Some(root.join("nope.cpp")), RunAction::Run);
    assert!(command.is_none());
    assert!(reply.unwrap_err().contains("file not found"));

    let _ = std::fs::remove_dir_all(&root);
}

/// Every main state renders cleanly at the minimum size and wide: the
/// header and console are in place and the help key is always on screen.
/// `ZCH_DUMP=1 cargo test screens_render -- --nocapture` prints them.
#[test]
fn screens_render_at_the_floor_and_wide() {
    let root = temp_root("screens");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(work.join("round912")).unwrap();
    std::fs::write(work.join("A.cpp"), "").unwrap();

    let sizes = [(crate::components::splash::MIN_WIDTH, 21u16), (100, 30)];
    let check = |helper: &mut Helper, label: &str| {
        for (width, height) in sizes {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|f| helper.draw(f)).unwrap();
            let screen = screen_text(&terminal);
            if std::env::var("ZCH_DUMP").is_ok() {
                println!("── {label} {width}x{height}\n{screen}");
            }
            if label != "help" {
                // `d` turns the header's row into the console.
                let start = if label == "directory" { "❯ " } else { "zch" };
                assert!(
                    row_text(&terminal, 1).contains(start),
                    "{label}: header\n{screen}"
                );
            }
            let console = row_text(&terminal, height - 1);
            assert!(
                console.contains(icons::HELP) || screen.contains(" close "),
                "{label} {width}x{height}: help, or the way out of it: {screen}"
            );
        }
    };

    let mut helper = Helper::new(work.clone(), &fs_ops);
    helper.config_menu.compact = true;
    check(&mut helper, "splash");

    helper.new_problem(sample_problem());
    stream(
        &mut helper,
        vec![
            success("3\n", 4, true),
            Verdict::RuntimeError {
                error: "killed by SIGSEGV — invalid memory access".into(),
                stdout: "1".into(),
            },
        ],
    );
    for _ in 0..2 {
        helper.handle_event(key(KeyCode::Char('s')));
        helper.handle_event(key(KeyCode::Enter));
    }
    helper.submit_finished(1, "RESULT: Wrong answer on test 3".into());
    check(&mut helper, "cases");

    helper.handle_event(key(KeyCode::Char('d')));
    type_text(&mut helper, "ls");
    helper.handle_event(key(KeyCode::Enter));
    check(&mut helper, "directory");
    helper.handle_event(key(KeyCode::Esc));

    helper.handle_event(Event::Key(KeyEvent::new(
        KeyCode::Char('h'),
        KeyModifiers::ALT,
    )));
    check(&mut helper, "help");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn option_h_opens_help_for_the_mode_you_are_in() {
    let root = temp_root("help_keys");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    helper.new_problem(sample_problem());
    let alt_h = Event::Key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::ALT));

    // A plain `h` is not help.
    helper.handle_event(key(KeyCode::Char('h')));
    assert!(!helper.show_help);

    // While editing, `h` is a letter and Ctrl-H is still help.
    helper.handle_event(key(KeyCode::Char('e')));
    helper.handle_event(key(KeyCode::Char('h')));
    assert!(!helper.show_help, "h types an h while editing");
    helper.handle_event(alt_h.clone());
    assert!(helper.show_help);

    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    let screen = screen_text(&terminal);
    assert!(screen.contains("Keys · edit"), "{screen}");
    assert!(
        screen.contains("Esc") && screen.contains("save"),
        "{screen}"
    );
    assert!(
        !screen.contains("submit"),
        "only this mode's keys:\n{screen}"
    );

    helper.handle_event(key(KeyCode::Esc));
    assert!(!helper.show_help);
    assert_eq!(
        helper.input_mode,
        InputMode::Editing,
        "help closes back to editing"
    );

    // Ctrl-H and the `˙` that Option-H sends without Meta work too.
    helper.handle_event(Event::Key(KeyEvent::new(
        KeyCode::Char('h'),
        KeyModifiers::CONTROL,
    )));
    assert!(helper.show_help);
    helper.handle_event(key(KeyCode::Esc));
    helper.handle_event(key(KeyCode::Char('˙')));
    assert!(helper.show_help);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_cut_error_opens_whole_on_a_double_click() {
    let root = temp_root("reveal_error");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let long = format!("could not save: {}", "the disk said no ".repeat(10));
    helper.config_menu.error = Some(long.clone());
    helper.input_mode = InputMode::Config;
    let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let screen = terminal.backend().buffer().clone();
    let (x, y) = (0..screen.area.height)
        .flat_map(|y| (0..screen.area.width).map(move |x| (x, y)))
        .find(|&(x, y)| screen[(x, y)].symbol() == "✗")
        .expect("the error is drawn");
    let click = Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x + 4,
        row: y,
        modifiers: KeyModifiers::NONE,
    });
    helper.handle_event(click.clone());
    assert!(helper.pane_dialog.is_none(), "one click opens nothing");
    helper.handle_event(click);
    let dialog = helper.pane_dialog.as_ref().expect("double click opens it");
    assert_eq!(dialog.title, "Error");
    assert_eq!(dialog.visible_lines()[0].to_string(), long);

    // The viewer closes back to the config sheet.
    helper.handle_event(key(KeyCode::Esc));
    assert!(helper.pane_dialog.is_none());
    assert_eq!(helper.input_mode, InputMode::Config);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_long_output_draws_only_the_rows_on_screen() {
    let root = temp_root("long_dialog");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let text: Vec<String> = (0..20_000).map(|n| format!("line {n}")).collect();
    helper.open_text_dialog("Output", &text.join("\n"));
    let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    let dialog = helper.pane_dialog.as_mut().unwrap();
    let rows = dialog.viewport as usize;
    let shown = dialog.visible(12_345, rows);
    assert_eq!(shown.len(), rows, "exactly one screenful");
    assert_eq!(shown[0].to_string(), "line 12345");

    // Scrolled to the end, the last line is on screen.
    helper.set_pane_dialog_scroll(usize::MAX);
    terminal.draw(|f| helper.draw(f)).unwrap();
    let screen = screen_text(&terminal);
    assert!(screen.contains("line 19999"), "{screen}");
    assert!(!screen.contains("line 0\n"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rm_of_a_folder_asks_on_a_sheet() {
    let root = temp_root("rm_sheet");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(work.join("round912/div2")).unwrap();
    std::fs::write(work.join("round912/A.cpp"), "").unwrap();

    let mut helper = Helper::new(work.clone(), &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    helper.handle_event(key(KeyCode::Char('d')));
    type_text(&mut helper, "rm -r round912");
    terminal.draw(|frame| helper.draw(frame)).unwrap();
    dump_screen(&terminal);
    helper.handle_event(key(KeyCode::Enter));

    assert!(helper.dir_terminal.removal().is_some(), "the sheet is open");
    terminal.draw(|frame| helper.draw(frame)).unwrap();
    dump_screen(&terminal);
    let screen: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(screen.contains("Remove round912/"));
    assert!(screen.contains("2 items inside"));
    assert!(work.join("round912").exists());

    helper.handle_event(key(KeyCode::Enter));
    assert!(!work.join("round912").exists());
    assert!(helper.dir_terminal.removal().is_none());
    assert!(matches!(helper.input_mode, InputMode::Directory));
    assert_eq!(helper.status.tone(), Some(Tone::Success));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn n_opens_the_changelog_and_it_scrolls() {
    let root = temp_root("changelog");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    let mut helper = Helper::new(work, &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    assert!(!helper.show_changelog, "a normal start does not open it");

    helper.handle_event(key(KeyCode::Char('n')));
    assert!(helper.show_changelog);
    terminal.draw(|frame| helper.draw(frame)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    terminal.draw(|frame| helper.draw(frame)).unwrap();
    dump_screen(&terminal);
    let shown = screen_text(&terminal);
    assert!(shown.contains("What's new"), "{shown}");
    // Between releases the notes start with the unreleased ones.
    let version = env!("CARGO_PKG_VERSION");
    assert!(
        shown.contains("Unreleased") || shown.contains(version),
        "{shown}"
    );
    assert!(shown.contains("WHAT'S NEW"), "the mode badge says so");

    let (max, page) = helper.changelog_limits;
    assert!(max > 0, "the full changelog is longer than the sheet");
    helper.handle_event(key(KeyCode::Down));
    assert_eq!(helper.changelog_scroll, 1);
    helper.handle_event(key(KeyCode::PageDown));
    assert_eq!(helper.changelog_scroll, 1 + page);
    helper.handle_event(key(KeyCode::End));
    assert_eq!(helper.changelog_scroll, max);
    helper.handle_event(key(KeyCode::Down));
    assert_eq!(helper.changelog_scroll, max, "it stops at the end");
    helper.handle_event(key(KeyCode::Home));
    assert_eq!(helper.changelog_scroll, 0);

    helper.handle_event(key(KeyCode::Esc));
    assert!(!helper.show_changelog);
    helper.handle_event(key(KeyCode::Char('n')));
    assert_eq!(
        helper.changelog_scroll, 0,
        "it reopens at the newest release"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_changelog_opens_once_after_an_upgrade_but_not_on_a_fresh_install() {
    let root = temp_root("upgrade");
    let fs_ops = FsOps::with_root(root.clone());
    assert!(
        !fs_ops.upgraded_to("3.2.0"),
        "no config yet: a fresh install"
    );
    assert!(!fs_ops.upgraded_to("3.2.0"), "and it stays quiet");
    assert!(fs_ops.upgraded_to("3.3.0"), "a newer version after that");
    assert!(!fs_ops.upgraded_to("3.3.0"), "only the first run shows it");

    let existing = temp_root("upgrade_existing");
    let fs_ops = FsOps::with_root(existing.clone());
    std::fs::write(existing.join("config.json"), "{}").unwrap();
    assert!(fs_ops.upgraded_to("3.2.0"), "a user with a config sees it");
    assert!(!fs_ops.upgraded_to("3.2.0"));

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&existing);
}

fn mouse(kind: MouseEventKind, position: Position) -> Event {
    Event::Mouse(MouseEvent {
        kind,
        column: position.x,
        row: position.y,
        modifiers: KeyModifiers::NONE,
    })
}

/// A cell of the first `text` on screen, from row `top` down.
fn find_from(terminal: &Terminal<TestBackend>, text: &str, top: u16) -> Position {
    (top..terminal.backend().buffer().area.height)
        .find_map(|y| {
            let row = row_text(terminal, y);
            let x = row[..row.find(text)?].chars().count() as u16;
            Some(Position::new(x + 1, y))
        })
        .unwrap_or_else(|| panic!("no {text}:\n{}", screen_text(terminal)))
}

fn find(terminal: &Terminal<TestBackend>, text: &str) -> Position {
    find_from(terminal, text, 0)
}

/// The middle of `icon` in the console.
fn console_icon(terminal: &Terminal<TestBackend>, icon: &str) -> Position {
    let console = terminal.backend().buffer().area.height - 1;
    let after = find_from(terminal, icon, console);
    Position::new(after.x - 1, after.y)
}

/// A cell of the last button `label` in row `y`.
fn button_in(terminal: &Terminal<TestBackend>, y: u16, label: &str) -> Position {
    let row = row_text(terminal, y);
    let at = row.rfind(&format!(" {label} "));
    let at = at.unwrap_or_else(|| panic!("no {label}: {row}"));
    Position::new(row[..at].chars().count() as u16 + 1, y)
}

/// Presses and releases the left button on the first `text` on screen.
fn click(
    helper: &mut Helper,
    terminal: &Terminal<TestBackend>,
    text: &str,
) -> Option<PassingCommand> {
    let position = find(terminal, text);
    let left = MouseButton::Left;
    helper.handle_event(mouse(MouseEventKind::Down(left), position));
    helper.handle_event(mouse(MouseEventKind::Up(left), position))
}

/// Every sheet rises from the console and leaves the header alone. One that
/// asks has its two buttons at the bottom right, any other `Esc` at the top
/// right; both answer to the mouse alone, and no other key is on screen but
/// the one for help.
/// `ZCH_DUMP=1 cargo test every_sheet -- --nocapture` prints them.
#[test]
fn every_sheet_can_be_answered_with_the_mouse() {
    let root = temp_root("sheets");
    let work = root.join("problems");
    let press = |helper: &mut Helper, keys: &[KeyCode]| {
        for code in keys {
            helper.handle_event(key(*code));
        }
    };
    let enter = KeyCode::Enter;
    // What opens it, and the buttons it asks with.
    type Sheet<'a> = (&'a str, &'a [KeyCode], Option<(&'a str, &'a str)>);
    let sheets: [Sheet; 8] = [
        ("Config", &[KeyCode::Char('c')], None),
        ("What's new", &[KeyCode::Char('n')], None),
        ("Keys · normal", &[], None),
        (
            "Delete case 2",
            &[KeyCode::Char('x'), enter],
            Some(("Cancel", "Delete")),
        ),
        ("Submit", &[KeyCode::Char('s')], Some(("Cancel", "Submit"))),
        (
            "Original samples",
            &[KeyCode::Char('o')],
            Some(("Keep mine", "Replace")),
        ),
        (
            "Quit?",
            &[KeyCode::Char('q')],
            Some(("Stay", "Quit anyway")),
        ),
        (
            "Remove round912/",
            &[KeyCode::Char('d')],
            Some(("Cancel", "Remove")),
        ),
    ];
    for (title, keys, buttons) in sheets {
        for compact in [false, true] {
            let min_height = view::frame_layout(compact).min_height();
            let min_top = if compact { 4 } else { 6 };
            let header_rule = if compact { 2 } else { 4 };
            for (width, height) in [
                (crate::components::splash::MIN_WIDTH, min_height),
                (100, 30),
            ] {
                let folder = work.join("round912");
                let open = || {
                    // From scratch: the last one may have deleted something.
                    let _ = std::fs::remove_dir_all(&root);
                    let fs_ops = FsOps::with_root(root.clone());
                    assert!(fs_ops.save_config(&UserConfig {
                        compact,
                        ..Default::default()
                    }));
                    std::fs::create_dir_all(&folder).unwrap();
                    let mut helper = judged_helper(work.clone(), &fs_ops);
                    let problem = helper.active_problem.as_mut().unwrap();
                    problem.original = Some(problem.test_cases[..1].to_vec());
                    press(&mut helper, keys);
                    match title {
                        "Remove round912/" => {
                            type_text(&mut helper, "rm -r round912");
                            press(&mut helper, &[enter]);
                        }
                        "Keys · normal" => helper.show_help = true,
                        _ => {}
                    }
                    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                    terminal.draw(|f| helper.draw(f)).unwrap();
                    (helper, terminal)
                };
                let (mut helper, terminal) = open();
                dump_screen(&terminal);
                let screen = screen_text(&terminal);
                let top = (0..height)
                    .find(|y| row_text(&terminal, *y).trim_start().starts_with(title))
                    .unwrap_or_else(|| panic!("{title} (compact={compact}):\n{screen}"));
                assert!(
                    top >= min_top,
                    "{title} (compact={compact}) covers the header:\n{screen}"
                );
                // Its own rule, or the header's when it reaches up to that.
                let (rule, line) = if top == min_top {
                    (header_rule, '▁')
                } else {
                    (top - 1, '▔')
                };
                assert!(
                    row_text(&terminal, rule).starts_with(line),
                    "{title} (compact={compact}):\n{screen}"
                );
                assert_eq!(row_text(&terminal, height - 2).trim(), "", "{screen}");
                let console = row_text(&terminal, height - 1);
                assert!(!console.contains('['), "{console}");
                let help = title != "Keys · normal";
                assert_eq!(console.contains(icons::HELP), help, "{console}");

                let title_row = row_text(&terminal, top);
                let Some((cancel, action)) = buttons else {
                    assert!(title_row.trim_end().ends_with("  close"), "{title_row}");
                    click(&mut helper, &terminal, " close ");
                    assert!(helper.open_sheet().is_none(), "{title} closes");
                    continue;
                };
                assert_eq!(title_row.trim(), title);
                let row = row_text(&terminal, height - 3);
                let wanted = format!(" {cancel}    {action}");
                assert!(row.trim_end().ends_with(&wanted), "{row}");

                let at = button_in(&terminal, height - 3, cancel);
                press_and_release(&mut helper, at, at);
                assert!(helper.open_sheet().is_none(), "{title} is cancelled");
                assert_eq!(helper.tc_list.testcases.len(), 3);
                assert!(folder.exists());

                let (mut helper, terminal) = open();
                let at = button_in(&terminal, height - 3, action);
                let sent = press_and_release(&mut helper, at, at);
                assert!(
                    helper.open_sheet().is_none() || title == "Quit?",
                    "{title} is answered"
                );
                match title {
                    "Delete case 2" => assert_eq!(helper.tc_list.testcases.len(), 2),
                    "Original samples" => assert_eq!(helper.tc_list.testcases.len(), 1),
                    "Remove round912/" => assert!(!folder.exists()),
                    "Quit?" => assert!(matches!(sent, Some(ToHelper(HelperCommand::Quit)))),
                    _ => assert!(matches!(sent, Some(ToSubmitter(_)))),
                }
            }
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// The message history that `m` opened is gone.
#[test]
fn m_does_nothing() {
    let root = temp_root("m_does_nothing");
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let fs_ops = FsOps::with_root(root.clone());
    let start = Helper::new(work.clone(), &fs_ops);
    for mut helper in [start, judged_helper(work, &fs_ops)] {
        helper.input_mode = InputMode::Normal;
        helper.status.info("saved");
        assert!(helper.handle_event(key(KeyCode::Char('m'))).is_none());
        assert!(helper.open_sheet().is_none());
        assert_eq!(helper.input_mode, InputMode::Normal);
        assert_eq!(helper.status.text(), Some("saved"));
        assert!(helper.mode_keys().iter().all(|(key, _)| *key != "m"));
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A button is pressed by letting go on it: sliding off is a way out, and
/// what lies under a sheet cannot be pressed.
#[test]
fn a_press_that_slides_off_its_button_does_nothing() {
    let root = temp_root("slide");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let mut helper = judged_helper(work, &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();

    helper.handle_event(key(KeyCode::Char('x')));
    assert!(matches!(helper.input_mode, InputMode::DeleteSelect));
    terminal.draw(|f| helper.draw(f)).unwrap();
    click(&mut helper, &terminal, " confirm ");
    assert!(matches!(helper.input_mode, InputMode::ConfirmDelete));
    terminal.draw(|f| helper.draw(f)).unwrap();

    let y = 27;
    let left = MouseButton::Left;
    let (on, off) = (button_in(&terminal, y, "Delete"), Position::new(5, 5));
    helper.handle_event(mouse(MouseEventKind::Down(left), on));
    helper.handle_event(mouse(MouseEventKind::Drag(left), off));
    helper.handle_event(mouse(MouseEventKind::Up(left), off));
    assert!(matches!(helper.input_mode, InputMode::ConfirmDelete));
    assert_eq!(helper.tc_list.testcases.len(), 3);

    let _ = std::fs::remove_dir_all(&root);
}

/// The whole config with the mouse: arrows, fields, a flag added and one
/// removed.
#[test]
fn the_config_works_with_the_mouse() {
    let root = temp_root("config-mouse");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    for compact in [false, true] {
        let min_height = view::frame_layout(compact).min_height();
        for (width, height) in [
            (crate::components::splash::MIN_WIDTH, min_height),
            (100, 30),
        ] {
            let before = UserConfig {
                extra_flags: vec!["-O2".to_string()],
                compact,
                ..Default::default()
            };
            assert!(fs_ops.save_config(&before));
            let mut helper = judged_helper(work.clone(), &fs_ops);
            helper.handle_event(key(KeyCode::Char('c')));
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut step = |helper: &mut Helper, text: &str| {
                terminal.draw(|f| helper.draw(f)).unwrap();
                click(helper, &terminal, text);
                terminal.draw(|f| helper.draw(f)).unwrap();
                dump_screen(&terminal);
                screen_text(&terminal)
            };

            step(&mut helper, "add a flag");
            type_text(&mut helper, "-Wall");
            let screen = step(&mut helper, " Add ");
            assert!(screen.contains("-Wall"), "{screen}");

            // × asks; Cancel goes back to the list, not to picking a flag. The
            // small screen shows one flag at a time, the one added last.
            let listed = |screen: &str, flag: &str| screen.contains(&format!("  {flag} "));
            let (gone, kept) = if listed(&screen, "-O2") {
                ("-O2", "-Wall")
            } else {
                ("-Wall", "-O2")
            };
            let screen = step(&mut helper, " × ");
            assert!(screen.contains(" Cancel    Remove "), "{screen}");
            assert!(!screen.contains(" close "), "one way out: {screen}");
            let screen = step(&mut helper, " Cancel ");
            assert!(listed(&screen, gone), "{screen}");
            assert!(screen.contains(" close "), "{screen}");
            step(&mut helper, " × ");
            let screen = step(&mut helper, " Remove ");
            assert!(!listed(&screen, gone), "{screen}");

            // Each language has its own flags, so there and back.
            let screen = step(&mut helper, "+ ›");
            assert!(screen.contains("‹ Python 3 ›"), "{screen}");
            assert!(!listed(&screen, kept), "{screen}");
            let screen = step(&mut helper, "‹ ");
            assert!(screen.contains("‹ C++ ›"), "{screen}");
            step(&mut helper, " close ");
            assert!(matches!(helper.input_mode, InputMode::Normal));
            let (saved, _) = fs_ops.load_config();
            assert_eq!(saved.extra_flags, [kept]);
            assert_eq!(saved.language, before.language);
            assert_eq!(saved.compact, compact);
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// The bottom has no letters: icons where one is a command, and
/// only the way out where it is text. Every key is in the help, where a click
/// on its line does the same.
#[test]
fn the_footer_names_actions_and_the_help_names_keys() {
    let root = temp_root("footer-names");
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let mut helper = judged_helper(work, &FsOps::with_root(root.clone()));
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    let normal = row_text(&terminal, 29);
    assert!(normal.trim_end().ends_with(icons::HELP), "{normal}");
    assert!(!normal.contains('['), "{normal}");

    for (open, exit) in [('e', "Esc to save"), ('d', "Esc to close")] {
        helper.handle_event(mouse(MouseEventKind::Moved, Position::new(0, 3)));
        helper.handle_event(key(KeyCode::Char(open)));
        terminal.draw(|f| helper.draw(f)).unwrap();
        let typing = row_text(&terminal, 29);
        assert!(
            typing
                .trim_end()
                .ends_with(&format!(" {exit}   {}", icons::HELP)),
            "{typing}"
        );
        assert!(!typing.contains('['), "{typing}");
        assert!(!typing.contains(icons::SUBMIT), "{typing}");
        assert!(row_text(&terminal, 28).contains("opening Codeforces E"));
        click(&mut helper, &terminal, exit);
        assert!(matches!(helper.input_mode, InputMode::Normal));
    }

    let problem = helper.active_problem.as_mut().unwrap();
    problem.original = Some(problem.test_cases[..1].to_vec());
    helper.show_help = true;
    terminal.draw(|f| helper.draw(f)).unwrap();
    let help = screen_text(&terminal);
    for (name, _) in helper.mode_keys() {
        assert!(help.contains(&format!("  {name} ")), "{name}: {help}");
    }
    assert!(help.contains("Ctrl-H"), "{help}");
    assert!(help.contains("run all"), "{help}");
    let line = find(&terminal, "originals");
    helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), line));
    helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), line));
    assert!(matches!(helper.input_mode, InputMode::ConfirmRevert));

    // What has no icon is in the help of Normal mode, whatever goes on.
    let general = ["directory", "config", "what's new", "quit"];
    let start = Helper::new(root.join("problems"), &FsOps::with_root(root.clone()));
    helper.input_mode = InputMode::Normal;
    let mut running = judged_helper(root.join("problems"), &FsOps::with_root(root.clone()));
    assert!(running.cmd_run().is_some());
    let mut live = Helper::new(root.join("problems"), &FsOps::with_root(root.clone()));
    let mut problem = sample_problem();
    problem.name = "Live".into();
    problem.url = "https://codeforces.com/contest/1/problem/L".into();
    problem.test_cases.clear();
    live.new_problem(problem);
    assert!(live.cmd_run().is_some());
    live.handle_event(key(KeyCode::Esc));
    assert!(matches!(live.input_mode, InputMode::Normal));
    let mut small =
        Terminal::new(TestBackend::new(crate::components::splash::MIN_WIDTH, 21)).unwrap();
    small.draw(|f| live.draw(f)).unwrap();
    let console = row_text(&small, 20);
    let session = format!(" type    stop    restart   {}", icons::HELP);
    assert!(console.trim_end().ends_with(&session), "{console}");
    assert!(!console.contains(icons::SUBMIT), "{console}");
    for mut helper in [start, helper, running, live] {
        for (width, height) in [(100, 30), (crate::components::splash::MIN_WIDTH, 21)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            for name in general {
                helper.show_help = true;
                terminal.draw(|f| helper.draw(f)).unwrap();
                let line = find(&terminal, &format!("   {name}"));
                helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), line));
                let sent = helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), line));
                assert!(!helper.show_help, "{name}");
                assert!(
                    helper.open_sheet().is_some()
                        || helper.input_mode == InputMode::Directory
                        || matches!(sent, Some(ToHelper(HelperCommand::Quit))),
                    "{name}"
                );
                helper.handle_event(key(KeyCode::Esc));
            }
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn both_layouts_stack_header_body_footer_and_rules() {
    let root = temp_root("both_stack");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("cp").join("round912");
    std::fs::create_dir_all(&work).unwrap();
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let min_w = crate::components::splash::MIN_WIDTH;

    for compact in [false, true] {
        let layout = view::frame_layout(compact);
        let min_h = layout.min_height();
        let header_h = layout.header_rows();
        let rule_y = header_h;
        let body_top = rule_y + 2;
        let mut helper = judged_helper(work.clone(), &fs_ops);
        helper.motion.flash = None;
        helper.config_menu.compact = compact;

        let mut case_heights = Vec::new();
        for (width, height) in [(min_w, min_h), (80, 24), (120, 35)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|f| helper.draw(f)).unwrap();
            let screen = screen_text(&terminal);
            if std::env::var("ZCH_DUMP").is_ok() {
                let name = if compact { "compact" } else { "full" };
                println!("── {name} {width}x{height} ──\n{screen}");
            }
            let buf = terminal.backend().buffer();

            // Header top edge and raised surface.
            assert_eq!(buf[(0, 0)].symbol(), "▔", "{screen}");
            assert_eq!(buf[(0, 0)].fg, theme::bg());
            assert_eq!(buf[(0, 0)].bg, theme::surface());
            assert_eq!(helper.header_area, Rect::new(0, 0, width, header_h));

            if compact {
                let row1 = row_text(&terminal, 1);
                assert!(row1.contains("zch") && row1.contains("round912"), "{row1}");
                if width >= 80 {
                    assert!(row1.contains(" › "), "{row1}");
                }
                assert!(row1.contains("● E_Prime_Destruction"), "{row1}");
                assert!(!row1.contains(&version), "{row1}");
                assert_eq!(buf[(0, 1)].bg, theme::surface());
            } else {
                let row1 = row_text(&terminal, 1);
                let row2 = row_text(&terminal, 2);
                let row3 = row_text(&terminal, 3);
                assert!(row1.contains("zch") && row1.contains(&version), "{row1}");
                assert!(row1.trim_end().ends_with("● E_Prime_Destruction"), "{row1}");
                assert_eq!(row2.trim(), "", "{screen}");
                assert_eq!(buf[(0, 2)].bg, theme::surface());
                assert!(row3.contains(" › ") && row3.contains("round912"), "{row3}");
                assert!(!row3.contains("E_Prime_Destruction"), "{row3}");
                assert_eq!(buf[(0, 3)].bg, theme::surface());
            }

            // Progress rule touches the header block with no gap.
            assert_eq!(buf[(0, rule_y)].symbol(), "▁", "{screen}");
            assert_eq!(buf[(0, rule_y)].bg, theme::surface());
            assert_eq!(buf[(0, rule_y)].fg, theme::border());

            // Blank row above the cases, and same case spacing in both layouts.
            assert_eq!(row_text(&terminal, rule_y + 1).trim(), "", "{screen}");
            assert_eq!(helper.tc_list.testcases[0].area.rect.y, body_top);
            case_heights.push(helper.tc_list.testcases[1].row_height());

            // Footer: console at bottom, submissions above.
            let console_y = height - 1;
            assert_eq!(buf[(width - 1, console_y)].bg, theme::surface());
            assert!(row_text(&terminal, console_y).contains(icons::HELP));
            let subs = helper.submissions_area;
            assert_eq!(subs.height, 2, "title + 1 submission row: {subs:?}");
            assert_eq!(subs.bottom(), console_y, "nothing between them");
            // The cases run right up to the row with the footer's line.
            assert_eq!(
                row_text(&terminal, subs.y - 1),
                footer_line(width),
                "{screen}"
            );
            assert_eq!(
                body_top as usize + helper.tc_list.available_height,
                (subs.y - 1) as usize,
                "{screen}"
            );

            // Clicking an icon where it is drawn works in both layouts.
            if width >= 120 {
                let add = console_icon(&terminal, icons::ADD);
                press_and_release(&mut helper, add, add);
                assert_eq!(helper.input_mode, InputMode::Editing);
                helper.handle_event(key(KeyCode::Esc));
                assert_eq!(helper.input_mode, InputMode::Normal);
            } else {
                let help = console_icon(&terminal, icons::HELP);
                press_and_release(&mut helper, help, help);
                assert!(helper.show_help);
                helper.handle_event(key(KeyCode::Esc));
                assert!(!helper.show_help);
            }
        }
        assert!(case_heights.iter().all(|&h| h == 11), "{case_heights:?}");

        // Without submissions the cases end a row above the console.
        helper.submissions.clear();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| helper.draw(f)).unwrap();
        assert_eq!(helper.submissions_area.height, 0);
        assert_eq!(body_top as usize + helper.tc_list.available_height + 1, 23);
    }

    // Compare body case geometry side by side at 80x24: only header/footer differ.
    let mut full = judged_helper(work.clone(), &fs_ops);
    full.config_menu.compact = false;
    let mut compact = judged_helper(work, &fs_ops);
    compact.config_menu.compact = true;
    let mut tf = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut tc = Terminal::new(TestBackend::new(80, 24)).unwrap();
    tf.draw(|f| full.draw(f)).unwrap();
    tc.draw(|f| compact.draw(f)).unwrap();
    for (a, b) in full
        .tc_list
        .testcases
        .iter()
        .zip(&compact.tc_list.testcases)
    {
        assert_eq!(a.row_height(), b.row_height());
        if !a.area.rect.is_empty() && !b.area.rect.is_empty() {
            assert_eq!(a.area.rect.width, b.area.rect.width);
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn both_layouts_support_directory_console_and_output() {
    let root = temp_root("both_dir");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems").join("round912");
    std::fs::create_dir_all(work.join("extra")).unwrap();
    let min_w = crate::components::splash::MIN_WIDTH;

    for compact in [false, true] {
        let layout = view::frame_layout(compact);
        let min_h = layout.min_height();
        let mut helper = judged_helper(work.clone(), &fs_ops);
        helper.motion.flash = None;
        helper.config_menu.compact = compact;
        helper.handle_event(key(KeyCode::Char('d')));

        for (width, height) in [(min_w, min_h), (80, 24)] {
            helper.dir_terminal.close_list();
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|f| helper.draw(f)).unwrap();
            let prompt_y = if compact { 1 } else { 3 };
            assert!(row_text(&terminal, prompt_y).contains("❯ "), "prompt");
            if compact {
                assert!(
                    !helper
                        .header_text
                        .iter()
                        .any(|(i, _)| *i == HeaderItem::Folder)
                );
                assert!(helper.header_text.is_empty());
            } else {
                assert!(row_text(&terminal, 1).contains("zch"));
                assert!(row_text(&terminal, 1).contains("● E_Prime_Destruction"));
                assert!(
                    helper
                        .header_text
                        .iter()
                        .any(|(i, _)| *i == HeaderItem::Problem)
                );
                assert!(
                    !helper
                        .header_text
                        .iter()
                        .any(|(i, _)| *i == HeaderItem::Folder)
                );
            }

            type_text(&mut helper, "ls");
            helper.handle_event(key(KeyCode::Enter));
            terminal.draw(|f| helper.draw(f)).unwrap();
            let screen = screen_text(&terminal);
            if std::env::var("ZCH_DUMP").is_ok() {
                let name = if compact { "compact" } else { "full" };
                println!("── {name} dir+ls {width}x{height} ──\n{screen}");
            }
            assert!(row_text(&terminal, prompt_y).contains("❯ "), "{screen}");
            assert!(find(&terminal, "extra/").y > prompt_y + 1, "{screen}");
            let rule_y = layout.header_rows();
            assert!(row_text(&terminal, rule_y).starts_with('▁'), "{screen}");
            assert_eq!(helper.header_area.height, rule_y);

            // Dialogs stay below the header rule and above the console.
            helper.show_help = true;
            terminal.draw(|f| helper.draw(f)).unwrap();
            let help_screen = screen_text(&terminal);
            let help_top = (0..height)
                .find(|y| row_text(&terminal, *y).trim_start().starts_with("Keys · "))
                .unwrap_or_else(|| panic!("no help sheet:\n{help_screen}"));
            assert!(help_top > rule_y, "{help_screen}");
            assert!(help_screen.contains(" close "), "{help_screen}");
            helper.show_help = false;

            // `rm -r` confirmation sheet also fits at the minimum, in place of the list.
            type_text(&mut helper, "rm -r extra");
            helper.handle_event(key(KeyCode::Enter));
            assert!(helper.dir_terminal.removal().is_some());
            terminal.draw(|f| helper.draw(f)).unwrap();
            let rm_screen = screen_text(&terminal);
            let rm_top = (0..height)
                .find(|y| {
                    row_text(&terminal, *y)
                        .trim_start()
                        .starts_with("Remove extra/")
                })
                .unwrap_or_else(|| panic!("no remove sheet:\n{rm_screen}"));
            assert!(rm_top > rule_y, "{rm_screen}");
            assert!(rm_screen.contains(" Cancel    Remove "), "{rm_screen}");
            helper.handle_event(key(KeyCode::Esc));
            assert!(helper.dir_terminal.removal().is_none());
        }

        // Closing the console restores the resting header height.
        helper.handle_event(key(KeyCode::Esc));
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| helper.draw(f)).unwrap();
        assert_eq!(helper.header_area.height, layout.header_rows());
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn both_layouts_support_header_hover_card_and_copy() {
    let root = temp_root("both_card");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let name = "H__Recover_Binary_Search_Tree_From_Its_Preorder";
    let path = "/cp/learncp/data-structures/binary-tree-round912";

    for compact in [false, true] {
        let mut helper = judged_helper(work.clone(), &fs_ops);
        helper.motion.flash = None;
        helper.config_menu.compact = compact;
        helper.active_problem.as_mut().unwrap().name = name.into();
        helper.dir_terminal.cur_dir = PathBuf::from(path);
        let layout = view::frame_layout(compact);
        let header_rule_y = layout.header_rows();
        let card_y = header_rule_y + 1;

        let mut terminal = Terminal::new(TestBackend::new(64, 24)).unwrap();
        let draw = |helper: &mut Helper, terminal: &mut Terminal<TestBackend>| {
            terminal.draw(|f| helper.draw(f)).unwrap();
            let screen = screen_text(terminal);
            if std::env::var("ZCH_DUMP").is_ok() {
                let kind = if compact { "compact" } else { "full" };
                println!("── {kind} card ──\n{screen}");
            }
            (card_y..24)
                .map(|y| row_text(terminal, y))
                .collect::<Vec<_>>()
                .join("\n")
        };

        draw(&mut helper, &mut terminal);
        let anchor_of = |helper: &Helper, item| {
            helper
                .header_text
                .iter()
                .find(|(i, _)| *i == item)
                .unwrap()
                .1
        };
        let folder_rect = anchor_of(&helper, HeaderItem::Folder);
        let problem_rect = anchor_of(&helper, HeaderItem::Problem);
        if compact {
            assert_eq!(folder_rect.y, 1);
            assert_eq!(problem_rect.y, 1);
            // Current folder stays visible even when parents give way to a long problem.
            assert!(row_text(&terminal, 1).contains("binary-tree-round912"));
        } else {
            assert_eq!(problem_rect.y, 1);
            assert_eq!(folder_rect.y, 3);
            // In full, long path and long problem do not compete for width.
            assert!(row_text(&terminal, 3).contains(" › "));
            assert!(row_text(&terminal, 3).contains("binary-tree-round912"));
            assert!(row_text(&terminal, 1).contains("H__Recover_Binary_Search_Tree"));
        }

        // Open Problem card, then move straight down to it across every row in
        // between (including the folder row in full mode!).
        let on_problem = problem_rect.as_position();
        let on_folder = folder_rect.as_position();
        helper.handle_event(mouse(MouseEventKind::Moved, on_problem));
        helper.header_card.as_mut().unwrap().opens_at = Instant::now();
        let below = draw(&mut helper, &mut terminal);
        assert!(below.contains(name) && !below.contains(path), "{below}");
        let card = helper.header_card.as_ref().unwrap().area;
        assert_eq!(card.y, card_y);
        assert_eq!(
            terminal.backend().buffer()[(card.x + 1, header_rule_y)].fg,
            theme::accent()
        );
        // Move straight down inside the card's x range from the problem row.
        let down_x = card.x + (card.width / 2);
        for y in (problem_rect.y + 1)..=card.y + 1 {
            helper.handle_event(mouse(MouseEventKind::Moved, Position::new(down_x, y)));
            assert!(
                helper.header_card.as_ref().map(|c| c.item) == Some(HeaderItem::Problem),
                "compact={compact}: kept problem card at ({down_x}, {y})"
            );
        }
        let copy_pos = Position::new(down_x, card.y + 1);
        helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), copy_pos));
        helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), copy_pos));
        assert!(helper.header_card.as_ref().unwrap().copied);
        assert_eq!(console_text(&helper), "copied the problem name");

        // In full mode, resting on the overlapped folder row still switches
        // once the dwell passes, and moving back to Problem switches at once.
        if !compact {
            let overlap_x = folder_rect.right().saturating_sub(2);
            assert!(overlap_x >= card.x && overlap_x < card.right());
            helper.handle_event(mouse(
                MouseEventKind::Moved,
                Position::new(overlap_x, folder_rect.y),
            ));
            assert_eq!(
                helper.header_card.as_ref().unwrap().item,
                HeaderItem::Problem,
                "crossing does not swap immediately"
            );
            helper
                .header_card
                .as_mut()
                .unwrap()
                .pending
                .as_mut()
                .unwrap()
                .1 = Instant::now();
            assert_eq!(helper.frame_interval(Instant::now()), Some(Duration::ZERO));
            let below = draw(&mut helper, &mut terminal);
            assert!(below.contains(path) && !below.contains(name), "{below}");

            // Moving up to Problem switches immediately.
            helper.handle_event(mouse(MouseEventKind::Moved, on_problem));
            let below = draw(&mut helper, &mut terminal);
            assert!(below.contains(name) && !below.contains(path), "{below}");
        }

        // Open Folder card directly (clicking works even without hover delay)
        // and move straight down from the folder path across the rule.
        helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), on_folder));
        helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), on_folder));
        let below = draw(&mut helper, &mut terminal);
        assert!(below.contains(path) && !below.contains(name), "{below}");
        let fcard = helper.header_card.as_ref().unwrap().area;
        assert_eq!(fcard.y, card_y);
        let folder_down_x = fcard.x + 2;
        for y in (folder_rect.y + 1)..=fcard.y {
            helper.handle_event(mouse(
                MouseEventKind::Moved,
                Position::new(folder_down_x, y),
            ));
            assert_eq!(
                helper.header_card.as_ref().map(|c| c.item),
                Some(HeaderItem::Folder),
                "compact={compact}: kept folder card at ({folder_down_x}, {y})"
            );
        }
        let copy_folder = Position::new(folder_down_x, fcard.y + 1);
        helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), copy_folder));
        helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), copy_folder));
        assert_eq!(console_text(&helper), "copied the folder path");
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn both_layouts_toggle_live_and_handle_too_small() {
    let root = temp_root("both_toggle");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems").join("round912");
    std::fs::create_dir_all(&work).unwrap();
    let min_w = crate::components::splash::MIN_WIDTH;

    // 1. Live toggle updates header_area, header_text, submissions_area,
    //    text_regions, and console icons on the very next frame.
    let mut helper = judged_helper(work.clone(), &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert_eq!(helper.header_area.height, 4);
    assert_eq!(helper.submissions_area.bottom(), 23);
    assert_eq!(
        helper
            .header_text
            .iter()
            .find(|(i, _)| *i == HeaderItem::Folder)
            .unwrap()
            .1
            .y,
        3
    );

    helper.handle_event(key(KeyCode::Char('c')));
    for _ in 0..3 {
        helper.handle_event(key(KeyCode::Tab));
    }
    // Check config sheet fields fit at 80x24 and each layout's minimum.
    for (compact, height) in [(false, 22), (false, 24), (true, 20), (true, 24)] {
        helper.config_menu.compact = compact;
        let mut t = Terminal::new(TestBackend::new(
            if height == 24 { 80 } else { min_w },
            height,
        ))
        .unwrap();
        t.draw(|f| helper.draw(f)).unwrap();
        let screen = screen_text(&t);
        for field in [
            "language",
            "compile flags",
            "add a flag",
            "theme",
            "compact",
            "editor",
            "opens problems with",
            "submits as Codeforces language",
        ] {
            assert!(
                screen.contains(field),
                "compact={compact} h={height} missing {field:?}:\n{screen}"
            );
        }
        let body_rows = (height - 1) - (view::frame_layout(compact).header_rows() + 1) - 4;
        assert!(body_rows >= 12, "compact={compact} h={height}: {body_rows}");
    }

    // Live toggle inside config sheet: full -> compact -> full.
    helper.config_menu.compact = false;
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert_eq!(helper.header_area.height, 4);
    helper.handle_event(key(KeyCode::Right));
    assert!(helper.config_menu.compact);
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert_eq!(helper.header_area.height, 2);
    assert_eq!(helper.submissions_area.bottom(), 23);
    assert_eq!(
        helper
            .header_text
            .iter()
            .find(|(i, _)| *i == HeaderItem::Folder)
            .unwrap()
            .1
            .y,
        1
    );
    assert!(
        helper
            .text_regions
            .iter()
            .any(|r| r.y == 1 && r.height == 1)
    );
    helper.handle_event(key(KeyCode::Left));
    assert!(!helper.config_menu.compact);
    terminal.draw(|f| helper.draw(f)).unwrap();
    assert_eq!(helper.header_area.height, 4);
    assert_eq!(helper.submissions_area.bottom(), 23);
    helper.handle_event(key(KeyCode::Esc));

    // 2. Too-small screen names the right minimum just below each layout's floor.
    for compact in [false, true] {
        helper.config_menu.compact = compact;
        let min_h = view::frame_layout(compact).min_height();
        let expected = format!("zch needs {min_w} × {min_h}");
        for (w, h) in [(min_w, min_h - 1), (min_w - 1, min_h)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| helper.draw(f)).unwrap();
            let screen = screen_text(&t);
            assert!(screen.contains("terminal too small"), "{screen}");
            assert!(screen.contains(&expected), "{expected} missing:\n{screen}");
            assert!(screen.contains("q quits"), "{screen}");
            assert_eq!(helper.header_area, Rect::default());
            assert!(helper.header_text.is_empty());
            assert_eq!(helper.submissions_area, Rect::default());
        }
    }

    // 3. Turning compact off in the sheet at compact's minimum (too small for
    //    full) must not trap the user: the minimum is named, arrows switch back,
    //    and Esc still saves and closes.
    assert!(fs_ops.save_config(&UserConfig {
        compact: true,
        ..Default::default()
    }));
    let mut helper = judged_helper(work, &fs_ops);
    let mut t = Terminal::new(TestBackend::new(min_w, view::COMPACT.min_height())).unwrap();
    helper.handle_event(key(KeyCode::Char('c')));
    for _ in 0..3 {
        helper.handle_event(key(KeyCode::Tab));
    }
    t.draw(|f| helper.draw(f)).unwrap();
    assert!(screen_text(&t).contains("Config"));

    helper.handle_event(key(KeyCode::Right));
    assert!(!helper.config_menu.compact);
    t.draw(|f| helper.draw(f)).unwrap();
    let small = screen_text(&t);
    assert!(small.contains("terminal too small"), "{small}");
    assert!(
        small.contains(&format!("zch needs {min_w} × {}", view::FULL.min_height())),
        "{small}"
    );
    assert!(small.contains("←→ switches · Esc closes"), "{small}");
    assert!(helper.header_text.is_empty());
    assert_eq!(helper.header_area, Rect::default());
    assert_eq!(helper.submissions_area, Rect::default());

    // Clicking invisible sheet coordinates on the too-small screen does nothing.
    helper.handle_event(mouse(
        MouseEventKind::Down(MouseButton::Left),
        Position::new(10, 10),
    ));
    assert_eq!(helper.input_mode, InputMode::Config);

    // Arrow key turns compact back on and restores the sheet immediately.
    helper.handle_event(key(KeyCode::Left));
    assert!(helper.config_menu.compact);
    t.draw(|f| helper.draw(f)).unwrap();
    assert!(screen_text(&t).contains("Config"));

    // Turning compact off again and pressing Esc closes and saves cleanly.
    helper.handle_event(key(KeyCode::Right));
    t.draw(|f| helper.draw(f)).unwrap();
    assert!(screen_text(&t).contains("terminal too small"));
    helper.handle_event(key(KeyCode::Esc));
    assert_eq!(helper.input_mode, InputMode::Normal);
    assert!(!fs_ops.load_config().0.compact);
    t.draw(|f| helper.draw(f)).unwrap();
    assert!(screen_text(&t).contains("q quits"));

    let _ = std::fs::remove_dir_all(&root);
}

/// The footer has a line like the header's: at the bottom edge of the blank
/// canvas row below the cases, so it touches the console or the submissions'
/// title bar, and plain whatever the header's line shows.
/// `ZCH_DUMP=1 cargo test the_footer_has -- --nocapture` prints each screen.
#[test]
fn the_footer_has_the_line_of_the_header() {
    use crate::components::ui;

    let root = temp_root("footer_line");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();

    for compact in [false, true] {
        let min_size = (
            crate::components::splash::MIN_WIDTH,
            view::frame_layout(compact).min_height(),
        );
        for (width, height) in [min_size, (80, 24)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut check = |helper: &mut Helper, what: &str, below: u16| {
                helper.config_menu.compact = compact;
                terminal.draw(|f| helper.draw(f)).unwrap();
                if std::env::var("ZCH_DUMP").is_ok() {
                    println!("── compact={compact} {width}x{height}: {what} ──");
                }
                dump_screen(&terminal);
                let screen = screen_text(&terminal);
                let buffer = terminal.backend().buffer();
                let line_y = height - 1 - below - 1;
                for x in 0..width {
                    let cell = &buffer[(x, line_y)];
                    assert_eq!(cell.symbol(), ui::BOTTOM_RULE, "{what}\n{screen}");
                    assert_eq!(cell.fg, theme::border(), "{what}");
                    assert_eq!(cell.bg, theme::bg(), "{what}");
                }
                // The body runs right up to it, with no second blank row.
                if helper.active_problem.is_some() {
                    let body_top = helper.header_area.bottom() + 2;
                    let body = helper.tc_list.available_height as u16;
                    assert_eq!(body_top + body, line_y, "{what}\n{screen}");
                } else if (width, height) == min_size {
                    let above = row_text(&terminal, line_y - 1);
                    assert_ne!(above.trim(), "", "{what}\n{screen}");
                }
                assert_eq!(helper.submissions_area.height, below, "{what}");
                if below > 0 {
                    assert_eq!(helper.submissions_area.y, line_y + 1, "{what}");
                    assert!(row_text(&terminal, line_y + 1).contains("Submissions"));
                }
                // No other line down to the console.
                for y in line_y + 1..height {
                    let row = row_text(&terminal, y);
                    assert!(!row.contains(ui::TOP_RULE), "{screen}");
                    assert!(!row.contains(ui::BOTTOM_RULE), "{screen}");
                }
                let rule_y = helper.header_area.bottom();
                let rule = &buffer[(0, rule_y)];
                assert_eq!(rule.symbol(), ui::BOTTOM_RULE);
                assert_eq!(rule.bg, theme::surface());
                rule.fg
            };

            let mut start = Helper::new(work.clone(), &fs_ops);
            check(&mut start, "splash", 0);

            let mut helper = judged_helper(work.clone(), &fs_ops);
            helper.motion.flash = None;
            let plain = check(&mut helper, "with a submission", 2);
            assert_eq!(plain, theme::border());
            // The flash of a result is the header's alone.
            helper.motion.flash = Some((Tone::Error, Instant::now()));
            let flash = check(&mut helper, "flash", 2);
            assert_ne!(flash, theme::border());
            helper.motion.flash = None;
            helper.submissions.clear();
            check(&mut helper, "without submissions", 0);
            // So is the progress of a run.
            helper.running = true;
            helper.run_progress.done = 1;
            helper.run_progress.total = 1;
            helper.motion.progress = 1.0;
            let progress = check(&mut helper, "running", 0);
            assert_eq!(progress, theme::accent());
            helper.running = false;

            // A dialog rises from the console and covers it.
            helper.input_mode = InputMode::ConfirmQuit;
            terminal.draw(|f| helper.draw(f)).unwrap();
            let covered = row_text(&terminal, height - 2);
            assert!(!covered.contains(ui::BOTTOM_RULE), "{covered}");
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// Below the cases there is one quiet row before the console, blank but for the
/// footer's line at its bottom edge. The last row of a case sits right on it,
/// mid-case and at the end of the list, in both layouts, like the one quiet row above the cases.
/// `ZCH_DUMP=1 cargo test one_blank_row -- --nocapture` prints each screen.
#[test]
fn one_blank_row_between_the_cases_and_the_console() {
    use crate::components::ui;

    let root = temp_root("footer_gap");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let lines = |tag: &str, count: usize| {
        (0..count)
            .map(|i| format!("{tag}-{i:03}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (width, height) = (60, 24);

    for compact in [false, true] {
        let layout = view::frame_layout(compact);
        let mut helper = Helper::new(work.clone(), &fs_ops);
        helper.config_menu.compact = compact;
        helper.new_problem(sample_problem());
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let rule_y = layout.header_rows();
        let body_top = rule_y + 2;
        let gap = height - 2;

        // Draws, then checks the gaps: the row right above the lower one is
        // the case's own last row (its rail), and both are quiet. Gives back
        // the row above the lower one.
        let draw =
            |helper: &mut Helper, terminal: &mut Terminal<TestBackend>, what: &str| -> String {
                terminal.draw(|f| helper.draw(f)).unwrap();
                if std::env::var("ZCH_DUMP").is_ok() {
                    let name = if compact { "compact" } else { "full" };
                    println!("── {name}: {what} ──");
                }
                dump_screen(terminal);
                let screen = screen_text(terminal);
                let buf = terminal.backend().buffer();
                assert_eq!(
                    row_text(terminal, gap),
                    footer_line(width),
                    "{what}\n{screen}"
                );
                assert_eq!(
                    row_text(terminal, gap + 1).contains(icons::RUN_ALL),
                    helper.input_mode == InputMode::Normal,
                    "{what}\n{screen}"
                );
                assert_eq!(
                    body_top as usize + helper.tc_list.available_height,
                    gap as usize,
                    "{what}: the body ends on the blank row\n{screen}"
                );
                assert_eq!(
                    buf[(ui::GUTTER, gap - 1)].symbol(),
                    icons::RAIL,
                    "{what}: the case runs right up to the blank row\n{screen}"
                );
                assert_eq!(
                    row_text(terminal, rule_y + 1).trim(),
                    "",
                    "{what}\n{screen}"
                );
                row_text(terminal, gap - 1)
            };

        // One case taller than the screen, scrolled to its middle.
        let mut tall = TestCase::new(&lines("in", 40), "ok");
        tall.set_result(CaseVerdict::WA { ms: 1 }, lines("got", 40));
        helper.tc_list.testcases = vec![tall];
        helper.tc_list.scroll_row = helper.tc_list.testcases[0].row_height() / 2;
        let row = draw(
            &mut helper,
            &mut terminal,
            "tall case, scrolled to its middle",
        );
        assert!(row.contains("got-") || row.contains("in-"), "{row}");

        // The same case at the end of the list: its floor is the last row,
        // and the wheel stops right there.
        helper.tc_list.scroll_row = usize::MAX;
        let row = draw(&mut helper, &mut terminal, "tall case, at the end");
        assert!(row.contains('▝'), "the output box's floor: {row}");
        let end = helper.tc_list.scroll_row;
        let card = helper.tc_list.testcases[0].card_height();
        assert_eq!(end, card - helper.tc_list.available_height);
        helper.tc_list.scroll_row = 0;
        let wheel = MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 10,
            row: body_top + 2,
            modifiers: KeyModifiers::NONE,
        };
        for _ in 0..card + 5 {
            helper.tc_list.handle_mouse(&wheel);
        }
        assert_eq!(helper.tc_list.scroll_row, end, "the wheel stops at the end");
        draw(&mut helper, &mut terminal, "tall case, wheeled to the end");

        // One case whose card is exactly the body: no scrollbar, no scroll.
        let body = helper.tc_list.available_height;
        let fits = TestCase::new(&lines("in", body - 9), "ok");
        assert_eq!(fits.card_height(), body);
        helper.tc_list.testcases = vec![fits];
        helper.tc_list.scroll_row = usize::MAX;
        let row = draw(&mut helper, &mut terminal, "one case as tall as the body");
        assert!(row.contains('▝'), "{row}");
        assert_eq!(helper.tc_list.scroll_row, 0);
        let scrollbar = terminal.backend().buffer()[(width - 1, body_top)].symbol();
        assert_ne!(scrollbar, "▐", "nothing to scroll");

        // Collapsed cases at the end of the list: the last header sits on the
        // blank row, and the gap between cases stays.
        helper.tc_list.testcases = (0..30)
            .map(|i| {
                let mut tc = TestCase::new(&i.to_string(), "");
                tc.collapsed = true;
                tc
            })
            .collect();
        helper.tc_list.scroll_row = usize::MAX;
        let row = draw(&mut helper, &mut terminal, "collapsed cases, at the end");
        assert!(row.contains("30"), "the last case's header: {row}");
        let buf = terminal.backend().buffer();
        assert_eq!(
            buf[(ui::GUTTER, gap - 2)].symbol(),
            " ",
            "gap between cases"
        );
        assert_eq!(buf[(ui::GUTTER, gap - 3)].symbol(), icons::RAIL);

        // A tall case being edited, last or in the middle, fills the body
        // exactly: from one quiet row to the other.
        for active in [2, 1] {
            // A fresh list: the wheel above left it scrolled by hand.
            helper.tc_list = crate::components::tc_list::TestCaseList::new();
            helper.tc_list.testcases = (0..3)
                .map(|i| TestCase::new(&lines("in", 40), &i.to_string()))
                .collect();
            helper.tc_list.active_area = active;
            helper.input_mode = InputMode::Editing;
            draw(
                &mut helper,
                &mut terminal,
                &format!("editing case {}", active + 1),
            );
            let tc = &helper.tc_list.testcases[active];
            assert_eq!(tc.card_height(), helper.tc_list.available_height);
            assert_eq!(tc.area.rect.y, body_top, "{active}");
            helper.input_mode = InputMode::Normal;
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// The icon of case `index` on screen.
fn icon_of(helper: &Helper, index: usize, action: CaseAction) -> Position {
    let at = CaseAction::ALL.iter().position(|a| *a == action).unwrap();
    let area = helper.tc_list.testcases[index].icon_areas[at];
    assert_eq!((area.width, area.height), (3, 1), "case {index} {action:?}");
    Position::new(area.x + 1, area.y)
}

fn press_and_release(helper: &mut Helper, down: Position, up: Position) -> Option<PassingCommand> {
    let left = MouseButton::Left;
    assert!(
        helper
            .handle_event(mouse(MouseEventKind::Down(left), down))
            .is_none(),
        "it acts on release"
    );
    helper.handle_event(mouse(MouseEventKind::Up(left), up))
}

#[test]
fn case_icons_act_on_their_own_case() {
    let root = temp_root("case_icons");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    let min_width = crate::components::splash::MIN_WIDTH;
    for width in [73, min_width] {
        std::fs::create_dir_all(work.join(width.to_string())).unwrap();
    }
    use CaseAction::{Delete, Edit, Run};

    for (width, height) in [(73, 40), (min_width, 40)] {
        // Its own folder: the last round deleted a case.
        let mut helper = judged_helper(work.join(width.to_string()), &fs_ops);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        macro_rules! draw {
            () => {
                terminal.draw(|f| helper.draw(f)).unwrap()
            };
        }
        let folds = |helper: &Helper| -> Vec<bool> {
            let cases = helper.tc_list.testcases.iter();
            cases.map(|tc| tc.collapsed).collect()
        };
        draw!();
        let folded = folds(&helper);
        assert_eq!(folded, [true, false, false]);

        // Right after the number, and filled while the pointer is on one.
        let run = icon_of(&helper, 1, Run);
        for (action, colour) in [
            (Run, theme::accent()),
            (Edit, theme::accent()),
            (Delete, theme::error()),
        ] {
            let at = icon_of(&helper, 1, action);
            helper.handle_event(mouse(MouseEventKind::Moved, Position::new(0, height - 1)));
            draw!();
            let resting = terminal.backend().buffer().clone();
            for (x, symbol) in (at.x - 1..).zip([" ", action.icon(), " "]) {
                let cell = &resting[(x, at.y)];
                assert_eq!(cell.symbol(), symbol);
                assert_eq!((cell.fg, cell.bg), (colour, theme::bg()));
            }
            let bar = Position::new(at.x - 2, at.y);
            assert_eq!(resting[bar].symbol(), " ");
            helper.handle_event(mouse(MouseEventKind::Moved, Position::new(at.x + 1, at.y)));
            draw!();
            let buffer = terminal.backend().buffer();
            // The left cell keeps a quarter of the canvas.
            for (x, symbol) in (at.x - 1..).zip(["▎", action.icon(), " ", " "]) {
                assert_eq!(buffer[(x, at.y)].symbol(), symbol);
            }
            assert!(buffer[(at.x, at.y)].modifier.contains(Modifier::BOLD));
            for x in at.x - 2..=at.x + 2 {
                let on = x.abs_diff(at.x) <= 1;
                let cell = &buffer[(x, at.y)];
                assert_eq!(cell.bg == colour, on, "exactly the 3 cells");
                assert!(!on || cell.fg == theme::bg());
                let press = crate::components::ui::press_at(Position::new(x, at.y));
                assert_eq!(press == Some(Press::Case(1, action)), on);
            }
            // A thin bar before the box, in the cell that is blank at rest.
            let cell = &buffer[bar];
            assert_eq!(cell.symbol(), "▕");
            assert_eq!((cell.fg, cell.bg), (colour, theme::bg()));

            // The bar's cell lights nothing, and a click there does nothing.
            helper.handle_event(mouse(MouseEventKind::Moved, bar));
            draw!();
            let buffer = terminal.backend().buffer();
            for x in at.x - 3..=at.x + 2 {
                assert_eq!(buffer[(x, at.y)], resting[(x, at.y)], "{x}");
            }
            assert!(press_and_release(&mut helper, bar, bar).is_none());
            assert!(!helper.running && helper.input_mode == InputMode::Normal);
            assert_eq!(folds(&helper), folded);
        }
        assert_eq!(run.x, 8, "a blank cell after the number");
        assert!(row_text(&terminal, run.y).contains(&format!(" 02  {} ", Run.icon())));

        // Sliding off is a way out, to the next icon too.
        let edit = icon_of(&helper, 1, Edit);
        assert!(press_and_release(&mut helper, run, edit).is_none());
        assert!(!helper.running && helper.input_mode == InputMode::Normal);
        // The same icon of another case is another one.
        let first = icon_of(&helper, 0, Edit);
        press_and_release(&mut helper, edit, first);
        assert_eq!(helper.input_mode, InputMode::Normal);

        // Run: only the second case is sent, and only it loses its verdict.
        let sent = press_and_release(&mut helper, run, run);
        let Some(ToRunner(RunnerCommand::RunCode { only, problem, .. })) = sent else {
            panic!("a run");
        };
        assert_eq!((only, problem.test_cases.len()), (Some(1), 3));
        assert_eq!(folds(&helper), folded, "a click on an icon folds nothing");
        let verdict = |helper: &Helper, index: usize| helper.tc_list.testcases[index].verdict;
        assert_eq!(verdict(&helper, 0), CaseVerdict::AC { ms: 4 });
        assert_eq!(verdict(&helper, 1), CaseVerdict::Pending);
        assert_eq!(verdict(&helper, 2), CaseVerdict::RE);

        // Another click now is refused, like the key.
        draw!();
        let again = icon_of(&helper, 0, Run);
        assert!(press_and_release(&mut helper, again, again).is_none());
        assert_eq!(console_text(&helper), RunRefusal::AlreadyRunning.message());
        assert_eq!(verdict(&helper, 0), CaseVerdict::AC { ms: 4 });
        helper.handle_event(key(KeyCode::Esc));
        assert!(!helper.running);

        // Edit: the cursor is in the second case's input.
        draw!();
        press_and_release(&mut helper, edit, edit);
        assert_eq!(helper.input_mode, InputMode::Editing);
        assert_eq!(helper.tc_list.active_area, 1);
        assert_eq!(helper.tc_list.active_box, ActiveBox::Input);
        type_text(&mut helper, "7");
        assert_eq!(helper.tc_list.testcases[1].pane_text(PaneKind::Input), "57");
        // The icons are gone, and so are their buttons.
        draw!();
        assert!(!screen_text(&terminal).contains(Run.icon()));
        assert_eq!(crate::components::ui::press_at(edit), None);
        helper.handle_event(key(KeyCode::Esc));
        helper.handle_event(key(KeyCode::Char('e')));
        assert_eq!(helper.tc_list.active_area, 0, "the key starts at the first");
        helper.handle_event(key(KeyCode::Esc));

        // Delete: asks right away, unfolds nothing, and leaving it goes back
        // to Normal mode.
        for (tc, folded) in helper.tc_list.testcases.iter_mut().zip(&folded) {
            tc.collapsed = *folded;
        }
        draw!();
        let delete = icon_of(&helper, 1, Delete);
        press_and_release(&mut helper, delete, delete);
        assert_eq!(helper.input_mode, InputMode::ConfirmDelete);
        assert_eq!(folds(&helper), folded);
        draw!();
        assert!(screen_text(&terminal).contains("Delete case 2"));
        helper.handle_event(key(KeyCode::Esc));
        assert_eq!(helper.input_mode, InputMode::Normal);
        assert_eq!(helper.tc_list.testcases.len(), 3);
        // `x` still goes back to picking a case.
        for (code, mode) in [
            (KeyCode::Char('x'), InputMode::DeleteSelect),
            (KeyCode::Enter, InputMode::ConfirmDelete),
            (KeyCode::Esc, InputMode::DeleteSelect),
            (KeyCode::Esc, InputMode::Normal),
        ] {
            helper.handle_event(key(code));
            assert_eq!(helper.input_mode, mode);
        }
        for (tc, folded) in helper.tc_list.testcases.iter_mut().zip(&folded) {
            tc.collapsed = *folded;
        }
        draw!();
        press_and_release(&mut helper, delete, delete);
        helper.handle_event(key(KeyCode::Enter));
        assert_eq!(helper.input_mode, InputMode::Normal);
        let inputs: Vec<String> = (helper.tc_list.testcases.iter())
            .map(|tc| tc.pane_text(PaneKind::Input))
            .collect();
        assert_eq!(inputs, ["1 2", "3\n1 2 3"]);

        // Scrolled out of view, nothing of the first case can be clicked, not
        // even while the rest of it still shows.
        helper.tc_list.testcases[0].collapsed = false;
        let mut small = Terminal::new(TestBackend::new(width, 21)).unwrap();
        for scroll in 1..14 {
            helper.tc_list.scroll_row = scroll;
            small.draw(|f| helper.draw(f)).unwrap();
            for (index, tc) in helper.tc_list.testcases.iter().enumerate() {
                let shows = !tc.collapse_toggle_area.rect.is_empty();
                assert!(tc.icon_areas.iter().all(|area| area.is_empty() != shows));
                assert!(index > 0 || !shows);
            }
            for y in 0..21 {
                for x in 0..width {
                    let press = crate::components::ui::press_at(Position::new(x, y));
                    let icon = small.backend().buffer()[(x, y)].symbol();
                    if let Some(Press::Case(index, _)) = press {
                        assert_ne!(index, 0, "scrolled by {scroll}");
                    } else {
                        assert!(CaseAction::ALL.iter().all(|a| a.icon() != icon));
                    }
                }
            }
        }

        // The card that drops from the header covers the first case's icons.
        helper.tc_list.scroll_row = 0;
        helper.handle_event(mouse(
            MouseEventKind::Down(MouseButton::Left),
            Position::new(8, 3),
        ));
        draw!();
        assert_eq!(crate::components::ui::press_at(Position::new(8, 6)), None);
        helper.header_card = None;
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// Hands `command` to a real runner and everything it says back to `helper`,
/// until the run is over.
fn run_for_real(
    helper: &mut Helper,
    runner: &Sender<RunnerCommand>,
    replies: &mpsc::Receiver<PassingCommand>,
    command: Option<PassingCommand>,
) {
    let Some(ToRunner(command)) = command else {
        panic!("a run");
    };
    runner.send(command).unwrap();
    while helper.running {
        match replies.recv_timeout(Duration::from_secs(20)).unwrap() {
            ToHelper(HelperCommand::RunPhase { run_id, message }) => {
                helper.run_phase(run_id, message)
            }
            ToHelper(HelperCommand::CaseResult {
                run_id,
                index,
                verdict,
            }) => helper.apply_case_result(run_id, index, verdict),
            ToHelper(HelperCommand::RunFinished { run_id, elapsed_ms }) => {
                helper.run_finished(run_id, elapsed_ms)
            }
            _ => panic!("not about a run"),
        }
    }
}

/// Runs single cases with Python and with C++, where it may not compile.
#[test]
fn a_single_case_run_never_counts_as_all_passed() {
    for tool in ["python3", "g++"] {
        if Command::new(tool).arg("--version").output().is_err() {
            return;
        }
    }
    let root = temp_root("single_run");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    assert!(fs_ops.save_config(&UserConfig {
        language: Language::Python,
        ..Default::default()
    }));
    let (tx, replies) = mpsc::channel();
    let runner = crate::core::runner::spawn_runner(tx, fs_ops.clone());

    let mut helper = Helper::new(work, &fs_ops);
    let file = helper.new_problem(sample_problem()).unwrap();
    // Every write is a change, however quickly it follows the last one.
    let mut writes = 0;
    let mut write = |code: &str| {
        writes += 1;
        std::fs::write(&file, code).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(writes);
        let source = std::fs::File::options().write(true).open(&file).unwrap();
        source.set_modified(later).unwrap();
    };
    let sum = "print(sum(map(int, input().split())))\n";
    write(sum);
    macro_rules! run_case {
        ($index:expr) => {{
            let command = helper.cmd_run_case($index);
            run_for_real(&mut helper, &runner, &replies, command);
        }};
    }
    macro_rules! run_all {
        () => {{
            let command = helper.cmd_run();
            run_for_real(&mut helper, &runner, &replies, command);
        }};
    }
    let verdict = |helper: &Helper, index: usize| helper.tc_list.testcases[index].verdict;
    let got = |helper: &Helper, index: usize| helper.tc_list.testcases[index].got_content.clone();

    // Before any full run: the second case has its result, the first none.
    run_case!(1);
    assert_eq!(verdict(&helper, 0), CaseVerdict::Pending);
    assert!(matches!(verdict(&helper, 1), CaseVerdict::WA { .. }));
    assert_eq!(got(&helper, 1).as_deref(), Some("5"));
    let said = console_text(&helper);
    assert!(said.starts_with("case 2 failed · "), "{said}");
    assert_eq!(helper.local_tests(), LocalTests::NotRun { total: 2 });

    // While it runs: the spinner is on that case, and no other one waits.
    helper.tc_list.testcases[1].reset_result();
    helper.tc_list.testcases[0].collapsed = true;
    let command = helper.cmd_run_case(1);
    assert_eq!(console_text(&helper), "running case 2");
    let mut terminal = Terminal::new(TestBackend::new(73, 40)).unwrap();
    for phase in ["compiling…", "running case 2/2…"] {
        helper.run_phase(helper.run_id, phase.to_string());
        terminal.draw(|f| helper.draw(f)).unwrap();
        dump_screen(&terminal);
        let screen = screen_text(&terminal);
        let row = |index: usize| {
            let area = helper.tc_list.testcases[index].area.rect;
            row_text(&terminal, area.y)
        };
        assert!(row(1).contains(" running "), "{screen}");
        assert!(!row(0).contains("running"), "{screen}");
        assert!(!screen.contains("queued"), "{screen}");
        assert!(!screen.contains("waiting for its turn"), "{screen}");
    }
    assert_eq!(console_text(&helper), "running case 2");
    assert_eq!(helper.run_progress.total, 1);
    run_for_real(&mut helper, &runner, &replies, command);
    assert_eq!(helper.run_progress.done, 1);

    // The full run fails on the second case. With an expected answer that is
    // only on screen it passes, and as the file is the same, that counts.
    run_all!();
    let failed = LocalTests::Failed {
        failed: 1,
        total: 2,
    };
    assert_eq!(helper.local_tests(), failed);
    let first = (verdict(&helper, 0), got(&helper, 0));
    assert!(first.0.is_ac());
    helper.tc_list.testcases[0].collapsed = false;
    let wrong = std::mem::replace(&mut helper.tc_list.testcases[1], TestCase::new("5", "5"));
    run_case!(1);
    assert!(verdict(&helper, 1).is_ac());
    let said = console_text(&helper);
    assert!(said.starts_with("case 2 passed · "), "{said}");
    assert_eq!((verdict(&helper, 0), got(&helper, 0)), first);
    assert!(!helper.tc_list.testcases[0].collapsed, "it stays open");
    assert_eq!(helper.local_tests(), LocalTests::Passed { total: 2 });

    // And the other way round.
    helper.tc_list.testcases[1] = wrong;
    run_case!(1);
    assert_eq!(helper.local_tests(), failed);
    helper.tc_list.testcases[1] = TestCase::new("5", "5");
    run_case!(1);
    assert_eq!(helper.local_tests(), LocalTests::Passed { total: 2 });

    // Cancelled, the case has no verdict, so not every case passed.
    assert!(helper.cmd_run_case(0).is_some());
    assert_eq!(helper.local_tests(), LocalTests::NotRun { total: 2 });
    helper.handle_event(key(KeyCode::Esc));
    assert!(!helper.running);
    assert!(verdict(&helper, 1).is_ac());
    assert_eq!(helper.local_tests(), LocalTests::NotRun { total: 1 });
    run_case!(0);
    assert_eq!(helper.local_tests(), LocalTests::Passed { total: 2 });

    // The source changes: the old verdicts of the other cases don't count,
    // however many cases run on their own.
    write("print(5)\n");
    assert_eq!(helper.local_tests(), LocalTests::Stale);
    run_case!(1);
    assert!((0..2).all(|index| verdict(&helper, index).is_ac()));
    assert_eq!(helper.local_tests(), LocalTests::Stale);
    helper.handle_event(key(KeyCode::Char('s')));
    terminal.draw(|f| helper.draw(f)).unwrap();
    let screen = screen_text(&terminal);
    assert!(
        screen.contains("the file changed since the last run"),
        "{screen}"
    );
    helper.handle_event(key(KeyCode::Esc));
    write(sum);
    run_case!(0);
    assert_eq!(helper.local_tests(), LocalTests::Stale);
    run_all!();
    assert_eq!(helper.local_tests(), LocalTests::Passed { total: 2 });

    // A compile error is on that case only.
    let cpp = file.with_extension("cpp");
    std::fs::write(&cpp, "int main() { nonsense }\n").unwrap();
    helper.active_problem.as_mut().unwrap().code_file = cpp;
    run_case!(1);
    assert_eq!(verdict(&helper, 1), CaseVerdict::CE);
    assert!(verdict(&helper, 0).is_ac());
    assert_eq!(console_text(&helper), "compile error");
    assert_eq!(helper.local_tests(), LocalTests::NotRun { total: 2 });

    let _ = std::fs::remove_dir_all(&root);
}

/// `ZCH_DUMP=1 cargo test the_action_row -- --nocapture` prints every screen.
#[test]
fn the_action_row_sits_above_the_console() {
    let root = temp_root("action_row");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let min_width = crate::components::splash::MIN_WIDTH;
    let names = [
        "D_Separate_Lily",
        "A_Very_Long_Problem_Name_That_Never_Seems_To_End",
        "C_コンテスト",
        "B_Sum",
        "F_Another_Rather_Long_Problem_Name",
        "E_No_Trace",
    ];
    let icon_row = |first: &str| {
        let (submit, add, help) = (icons::SUBMIT, icons::ADD, icons::HELP);
        format!("{first}   {submit}   {add}   {help}")
    };
    let help = icons::HELP;

    for compact in [false, true] {
        let layout = view::frame_layout(compact);
        let min_height = layout.min_height();
        for (width, height) in [
            (73, 40),
            (120, 40),
            (73, min_height),
            (min_width, min_height),
        ] {
            for count in [0, 1, 6] {
                let what = format!("compact={compact} {width}x{height}, {count} submitted");
                let mut helper = judged_helper(work.clone(), &fs_ops);
                helper.config_menu.compact = compact;
                helper.submissions = names[names.len() - count..]
                    .iter()
                    .enumerate()
                    .map(|(index, name)| Submission {
                        id: index as u64,
                        label: name.to_string(),
                        tone: Tone::Progress,
                        message: "waiting for verdict".into(),
                        started: Instant::now(),
                        finished: None,
                    })
                    .collect();
                for (id, result) in [
                    (0, "RESULT: Wrong answer on test 3"),
                    (
                        2,
                        "BLOCKED: Codeforces answered 403, so it may not have arrived",
                    ),
                    (3, "RESULT: Accepted"),
                ] {
                    if count > 1 {
                        helper.submit_finished(id, result.into());
                    }
                }

                let console_y = height - 1;
                let rows = count.min(4) as u16;
                let top = match rows {
                    0 => console_y,
                    _ => console_y - rows - 1,
                };
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                let mut check = |helper: &mut Helper, mode: &str, end: &str| {
                    terminal.draw(|f| helper.draw(f)).unwrap();
                    if std::env::var("ZCH_DUMP").is_ok() {
                        println!("── {what}, {mode} ──");
                    }
                    dump_screen(&terminal);
                    let screen = screen_text(&terminal);
                    let buffer = terminal.backend().buffer();

                    // The icons end the console, help in line with the page,
                    // and the message keeps clear of them.
                    let console = row_text(&terminal, console_y);
                    let end = format!("  {end}");
                    assert!(console.trim_end().ends_with(&end), "{what}\n{screen}");
                    let last = &buffer[(width - 3, console_y)];
                    assert_eq!(last.symbol(), icons::HELP, "{what}\n{screen}");
                    for x in [0, width - 1] {
                        assert_ne!(buffer[(x, console_y)].bg, theme::bg(), "{screen}");
                    }

                    // The submissions under their title bar, newest first.
                    let area = helper.submissions_area;
                    if rows == 0 {
                        assert!(area.is_empty() && !screen.contains("Submissions"));
                        assert!(!screen.contains("\n  ─"), "no line: {screen}");
                        assert_eq!(buffer[(0, top - 1)].bg, theme::bg());
                    } else {
                        assert_eq!(area, Rect::new(0, top, width, rows + 1), "{what}");
                        let line = row_text(&terminal, top);
                        assert!(line.starts_with("  Submissions  "), "{line}");
                        assert!(line.ends_with(" done  "), "{line}");
                        assert!(!line.contains('─'), "{line}");
                        let newest = row_text(&terminal, top + 1);
                        assert!(newest.contains(" E_No_Trace "), "{newest}");
                        assert!(newest.contains(" waiting for "), "{newest}");
                        // Each ground runs over the full width.
                        for y in top - 1..=console_y {
                            let ground = match y {
                                _ if y < top => theme::bg(),
                                _ if y == top || y == console_y => theme::surface(),
                                _ => theme::submissions(),
                            };
                            // The console starts with the mode.
                            let from = if y == console_y { width / 2 } else { 0 };
                            for x in from..width {
                                // The second cell of a wide letter is not drawn.
                                if x == 0 || buffer[(x - 1, y)].symbol().width() < 2 {
                                    assert_eq!(buffer[(x, y)].bg, ground, "{x},{y} {what}");
                                }
                            }
                        }
                        let above = row_text(&terminal, console_y - 1);
                        assert!(above.starts_with("  ") && above.contains('_'), "{screen}");
                    }
                    assert_eq!(!helper.submissions_scrollbar_area.is_empty(), count > 4);

                    // The footer's line, and the cases right above its row.
                    assert_eq!(row_text(&terminal, top - 1), footer_line(width), "{screen}");
                    let body_top = layout.header_rows() + 2;
                    let body = helper.tc_list.available_height;
                    assert_eq!(body as u16, top - 1 - body_top, "{what}\n{screen}");
                    assert!(body >= 4, "{what}\n{screen}");
                };

                check(&mut helper, "normal", &icon_row(icons::RUN_ALL));
                assert!(helper.cmd_run().is_some());
                // The cells of submit and add stay free.
                let running = format!("{}{}{help}", icons::STOP, " ".repeat(11));
                check(&mut helper, "running", &running);
                helper.handle_event(key(KeyCode::Esc));
                helper.handle_event(key(KeyCode::Char('e')));
                check(&mut helper, "editing", &format!(" Esc to save   {help}"));
                helper.handle_event(key(KeyCode::Esc));
                helper.handle_event(key(KeyCode::Char('x')));
                let deleting = format!(" confirm    cancel   {help}");
                check(&mut helper, "delete-select", &deleting);
                helper.handle_event(key(KeyCode::Esc));
                helper.tc_list.clear();
                terminal.draw(|f| helper.draw(f)).unwrap();
                let console = row_text(&terminal, console_y);
                let empty = icon_row(icons::RUN);
                assert!(console.trim_end().ends_with(&empty), "{console}");
            }
        }

        // The start screen has only help, and the line's row above the console.
        let mut helper = Helper::new(work.clone(), &fs_ops);
        helper.config_menu.compact = compact;
        let mut terminal = Terminal::new(TestBackend::new(min_width, min_height)).unwrap();
        terminal.draw(|f| helper.draw(f)).unwrap();
        dump_screen(&terminal);
        let screen = screen_text(&terminal);
        let console = row_text(&terminal, min_height - 1);
        assert!(console.trim_end().ends_with(help), "{screen}");
        for icon in [icons::RUN, icons::RUN_ALL, icons::SUBMIT, icons::ADD, "["] {
            assert!(!console.contains(icon), "{screen}");
        }
        let line = row_text(&terminal, min_height - 2);
        assert_eq!(line, footer_line(min_width), "{screen}");
        assert_ne!(row_text(&terminal, min_height - 3).trim(), "", "{screen}");
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// The fill of submit's box runs on as the background of the cell after it,
/// whose right half is covered again. That cell is blank otherwise, or holds
/// the bar of add.
#[test]
fn the_submit_box_is_wider_without_a_seam() {
    use crate::components::ui;

    let root = temp_root("submit_box");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let mut helper = judged_helper(work, &fs_ops);
    let mut terminal = Terminal::new(TestBackend::new(73, 24)).unwrap();
    let away = Position::new(0, 3);
    // Draws with the pointer there and returns the cell at `x` of the console.
    let mut cell = |pointer: Position, x: u16| {
        helper.handle_event(mouse(MouseEventKind::Moved, pointer));
        terminal.draw(|f| helper.draw(f)).unwrap();
        let drawn = &terminal.backend().buffer()[(x, 23)];
        (drawn.symbol().to_string(), drawn.fg, drawn.bg)
    };
    let mut icon_at = |icon: &str| {
        let x = (0..73).find(|&x| cell(away, x).0 == icon);
        Position::new(x.expect("the icon is shown"), 23)
    };
    let (run_all, submit) = (icon_at(icons::RUN_ALL), icon_at(icons::SUBMIT));
    let (add, help) = (icon_at(icons::ADD), icon_at(icons::HELP));
    let (ground, purple) = (theme::surface(), theme::purple());
    let after = submit.x + 2;
    assert_eq!(after, add.x - 2, "the cell is shared with the bar of add");

    let resting = cell(away, after);
    assert_eq!((resting.0.as_str(), resting.2), (" ", ground));
    for x in submit.x - 1..=submit.x + 1 {
        let on = Position::new(x, submit.y);
        assert_eq!(cell(on, after), ("▐".to_string(), ground, purple));
        // The background is the same up to there.
        assert_eq!(cell(on, submit.x + 1).2, purple);
        assert_eq!(cell(away, after), resting, "the pointer left");
    }

    let bar = ("▕".to_string(), theme::accent(), ground);
    assert_eq!(cell(add, after), bar);

    // The cell itself is not part of the icon.
    let on_cell = Position::new(after, submit.y);
    assert_eq!(cell(on_cell, after), resting);
    assert_eq!(ui::press_at(on_cell), None);

    for icon in [run_all, help] {
        let beside = cell(icon, icon.x + 2);
        assert_eq!((beside.0.as_str(), beside.2), (" ", ground));
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// Each icon of the console lights up under the pointer, says its name in
/// the message's place without touching the message, and presses its key.
#[test]
fn console_icons_say_their_name_and_press_their_key() {
    use crate::components::ui;

    let root = temp_root("console_icons");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let away = Position::new(0, 3);
    let warning = "something went wrong that takes far more room than there is";

    for width in [73, crate::components::splash::MIN_WIDTH] {
        let console_y = 23;
        let mut terminal = Terminal::new(TestBackend::new(width, console_y + 1)).unwrap();
        let new = || {
            let mut helper = judged_helper(work.clone(), &fs_ops);
            helper.status.warn(warning);
            helper.handle_event(mouse(MouseEventKind::Moved, away));
            helper
        };
        macro_rules! draw {
            ($helper:expr) => {{
                terminal.draw(|f| $helper.draw(f)).unwrap();
                row_text(&terminal, console_y)
            }};
        }

        for (icon, name, colour) in [
            (icons::RUN_ALL, "run all · r", theme::accent()),
            (icons::RUN, "run · r", theme::accent()),
            (icons::SUBMIT, "submit · s", theme::purple()),
            (icons::ADD, "add a case · a", theme::accent()),
            (icons::HELP, "help · Ctrl-H", theme::accent()),
            (icons::STOP, "cancel run · Esc", theme::error()),
        ] {
            for cell in 0..3 {
                let mut helper = new();
                if icon == icons::RUN {
                    helper.tc_list.clear();
                }
                if icon == icons::STOP {
                    assert!(helper.cmd_run().is_some());
                    helper.status.warn(warning);
                }
                let resting = draw!(helper);
                assert!(resting.contains("! something"), "{resting}");
                let at = console_icon(&terminal, icon);
                let buffer = terminal.backend().buffer();
                let bar = Position::new(at.x - 2, at.y);
                assert_eq!(buffer[bar].symbol(), " ");
                assert_eq!(buffer[(at.x + 2, at.y)].symbol(), " ");
                for (x, symbol) in (at.x - 1..).zip([" ", icon, " "]) {
                    let drawn = &buffer[(x, at.y)];
                    assert_eq!(drawn.symbol(), symbol);
                    assert_eq!((drawn.fg, drawn.bg), (colour, theme::surface()));
                }
                let on_message = Position::new(12, console_y);
                assert!(ui::reveal_at(on_message).is_some(), "it is cut");

                let pointer = Position::new(at.x - 1 + cell, at.y);
                helper.handle_event(mouse(MouseEventKind::Moved, pointer));
                let lit = draw!(helper);
                assert!(lit.contains(&format!(" {name} ")), "{lit}");
                assert!(!lit.contains("something"), "{lit}");
                assert_eq!(ui::reveal_at(on_message), None);
                let buffer = terminal.backend().buffer();
                assert_eq!(buffer[on_message].fg, theme::muted());
                for (x, symbol) in (at.x - 1..).zip(["▎", icon, " "]) {
                    assert_eq!(buffer[(x, at.y)].symbol(), symbol);
                }
                // Only the box of the wide paper plane goes on after its cells.
                let after = &buffer[(at.x + 2, at.y)];
                if icon == icons::SUBMIT {
                    assert_eq!(after.symbol(), "▐");
                    assert_eq!((after.fg, after.bg), (theme::surface(), colour));
                } else {
                    assert_eq!(after.symbol(), " ");
                }
                // A thin bar before the box, in the cell that is blank at rest.
                assert_eq!(buffer[bar].symbol(), "▕");
                assert_eq!((buffer[bar].fg, buffer[bar].bg), (colour, theme::surface()));
                // A quarter of the console's ground is left in the first cell.
                assert_eq!(buffer[(at.x - 1, at.y)].fg, theme::surface());
                assert_eq!(buffer[at].fg, theme::bg());
                assert!(buffer[at].modifier.contains(Modifier::BOLD));
                for x in at.x - 2..=at.x + 2 {
                    let on = x.abs_diff(at.x) <= 1;
                    let filled = on || (icon == icons::SUBMIT && x == at.x + 2);
                    assert_eq!(buffer[(x, at.y)].bg == colour, filled, "{x}");
                    assert_eq!(ui::press_at(Position::new(x, at.y)).is_some(), on, "{x}");
                }

                helper.handle_event(mouse(MouseEventKind::Moved, away));
                assert_eq!(draw!(helper), resting, "the message is back");
                let after = &terminal.backend().buffer()[(at.x + 2, at.y)];
                assert_eq!(after.symbol(), " ");
                // The bar's cell lights nothing, and a click there does nothing.
                let (mode, running) = (helper.input_mode, helper.running);
                helper.handle_event(mouse(MouseEventKind::Moved, bar));
                assert_eq!(draw!(helper), resting);
                let left = MouseButton::Left;
                for kind in [MouseEventKind::Down(left), MouseEventKind::Up(left)] {
                    assert!(helper.handle_event(mouse(kind, bar)).is_none());
                }
                assert_eq!((helper.input_mode, helper.running), (mode, running));
                assert!(!helper.show_help);
                assert_eq!(draw!(helper), resting);
                assert_eq!(helper.status.text(), Some(warning));

                let sent = press_and_release(&mut helper, pointer, pointer);
                match icon {
                    icons::RUN_ALL | icons::RUN => assert!(matches!(sent, Some(ToRunner(_)))),
                    icons::SUBMIT => assert_eq!(helper.input_mode, InputMode::ConfirmSubmit),
                    icons::ADD => assert_eq!(helper.input_mode, InputMode::Editing),
                    icons::HELP => assert!(helper.show_help),
                    _ => assert!(!helper.running),
                }
            }
        }

        // Where an icon is not shown, its cells do nothing.
        let mut helper = new();
        draw!(helper);
        let submit = console_icon(&terminal, icons::SUBMIT);
        let run = console_icon(&terminal, icons::RUN_ALL);
        assert!(helper.cmd_run().is_some());
        draw!(helper);
        assert_eq!(console_icon(&terminal, icons::STOP), run);
        assert_eq!(ui::press_at(submit), None, "during a run");
        for open in ['e', 'd', 'x', 'c', 'n', 's'] {
            let mut helper = new();
            helper.handle_event(key(KeyCode::Char(open)));
            let console = draw!(helper);
            assert!(console.contains(icons::HELP), "{open}: {console}");
            // Its bar has a cell of its own after words such as `Esc to save`.
            let at = console_icon(&terminal, icons::HELP);
            helper.handle_event(mouse(MouseEventKind::Moved, at));
            let lit = draw!(helper);
            let help = format!("▕▎{} ", icons::HELP);
            assert!(lit.contains(&help), "{open}: {lit}");
            assert!(console.contains(&format!("  {} ", icons::HELP)));
            for words in ["Esc to save", "Esc to close", "confirm    cancel"] {
                assert_eq!(lit.contains(words), console.contains(words), "{lit}");
            }
            for icon in [icons::RUN_ALL, icons::SUBMIT, icons::ADD] {
                assert!(!console.contains(icon), "{open}: {console}");
            }
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// A warning too long for the console at any width the tests use.
const LONG_WARNING: &str =
    "something went wrong that takes far more room than there is, however wide it may be here";

/// The last button `label` in row `y`, checked at rest, under the pointer and
/// after it left for `away`: its look, its `name` in the console, and the
/// message, which is [`LONG_WARNING`]. Returns a cell of it.
fn check_button(
    helper: &mut Helper,
    terminal: &mut Terminal<TestBackend>,
    y: u16,
    away: Position,
    (label, name): (&str, &str),
    (color, ground): (ratatui::style::Color, ratatui::style::Color),
) -> Position {
    use crate::components::ui;

    helper.status.warn(LONG_WARNING);
    let console_y = terminal.backend().buffer().area.height - 1;
    let mut draw = |helper: &mut Helper, pointer: Position| {
        helper.handle_event(mouse(MouseEventKind::Moved, pointer));
        terminal.draw(|f| helper.draw(f)).unwrap();
        dump_screen(terminal);
        terminal.clone()
    };
    let resting = draw(helper, away);
    let message = find_from(&resting, "! so", console_y);
    assert!(ui::reveal_at(message).is_some(), "{label}: it is cut");

    let at = button_in(&resting, y, label);
    let (start, end) = (at.x - 1, at.x + label.chars().count() as u16);
    let cell = |drawn: &Terminal<TestBackend>, x: u16| drawn.backend().buffer()[(x, y)].clone();
    let row = row_text(&resting, y);
    assert!(!row.contains(['[', ']']), "{row}");
    assert_eq!(cell(&resting, start - 1).symbol(), " ", "{row}");
    for x in start..=end {
        let cell = cell(&resting, x);
        assert_eq!((cell.fg, cell.bg), (color, ground), "{label} {x}");
        assert!(cell.modifier.contains(Modifier::BOLD), "{label} {x}");
    }

    for x in [start, (start + end) / 2, end] {
        let lit = draw(helper, Position::new(x, y));
        let console = row_text(&lit, console_y);
        assert!(console.contains(&format!(" {name} ")), "{console}");
        assert!(!console.contains("! so"), "{console}");
        assert_eq!(ui::reveal_at(message), None, "{label}");
        let bar = cell(&lit, start - 1);
        assert_eq!((bar.symbol(), bar.fg, bar.bg), ("▕", color, ground));
        let gap = cell(&lit, start);
        assert_eq!((gap.symbol(), gap.fg, gap.bg), ("▎", ground, color));
        for x in at.x..=end {
            let cell = cell(&lit, x);
            assert_eq!(cell.symbol(), cell_at(&resting, x, y), "{label} {x}");
            assert_eq!((cell.fg, cell.bg), (theme::bg(), color), "{label} {x}");
            assert!(cell.modifier.contains(Modifier::BOLD), "{label} {x}");
        }
        assert_eq!(cell(&lit, end + 1), cell(&resting, end + 1), "{label}");
    }

    // The cell of the bar does not light it.
    for pointer in [Position::new(start - 1, y), away] {
        let left = draw(helper, pointer);
        for x in start - 1..=end + 1 {
            assert_eq!(cell(&left, x), cell(&resting, x), "{label} {x}");
        }
        assert_eq!(
            row_text(&left, console_y),
            row_text(&resting, console_y),
            "the message is back"
        );
    }
    assert!(ui::reveal_at(message).is_some());
    assert_eq!(helper.status.text(), Some(LONG_WARNING));
    at
}

fn cell_at(terminal: &Terminal<TestBackend>, x: u16, y: u16) -> &str {
    terminal.backend().buffer()[(x, y)].symbol()
}

/// A button without a colour of its own is bold in a neutral one, between the
/// labels and the text, and fills with it under the pointer.
#[test]
fn a_quiet_button_fills_solid_under_the_pointer() {
    use ratatui::style::Color;

    let root = temp_root("quiet_button");
    let fs_ops = FsOps::with_root(root.clone());
    let work = root.join("problems");
    std::fs::create_dir_all(&work).unwrap();
    let contrast = |a: Color, b: Color| {
        let rgb = |color| match color {
            Color::Rgb(r, g, b) => theme::Rgb(r, g, b),
            other => panic!("{other:?} is not RGB"),
        };
        theme::contrast(rgb(a), rgb(b))
    };

    for theme_name in theme::ThemeName::ALL {
        for (label, name, open) in [
            ("Cancel", "cancel · Esc", 's'),
            ("close", "close · Esc", '?'),
            ("Esc to save", "save · Esc", 'e'),
        ] {
            let mut helper = judged_helper(work.clone(), &fs_ops);
            theme::set(theme_name);
            match open {
                '?' => helper.show_help = true,
                open => drop(helper.handle_event(key(KeyCode::Char(open)))),
            }
            let mut terminal = Terminal::new(TestBackend::new(73, 24)).unwrap();
            terminal.draw(|f| helper.draw(f)).unwrap();
            let y = match open {
                's' => 21,
                'e' => 23,
                _ => find(&terminal, "Keys · ").y,
            };
            check_button(
                &mut helper,
                &mut terminal,
                y,
                Position::new(0, 3),
                (label, name),
                (theme::button(), theme::surface()),
            );
        }

        let quiet = theme::button();
        assert!(contrast(quiet, theme::surface()) >= 4.5, "{theme_name:?}");
        assert!(contrast(theme::bg(), quiet) >= 4.5, "{theme_name:?}");
        let on_surface = |color| contrast(color, theme::surface());
        assert!(on_surface(quiet) > on_surface(theme::muted()) * 1.15);
        assert!(on_surface(theme::text()) > on_surface(quiet) * 1.15);
    }

    let _ = std::fs::remove_dir_all(&root);
}

/// Every button in words looks and lights up the same, has no key on it, and
/// says it in the console instead.
/// `ZCH_DUMP=1 cargo test every_button -- --nocapture` prints the screens.
#[test]
fn every_button_names_its_key_in_the_console() {
    let root = temp_root("button_names");
    let work = root.join("problems");
    let work = work.as_path();
    let (width, height) = (
        crate::components::splash::MIN_WIDTH,
        view::frame_layout(true).min_height(),
    );
    let (quiet, error, accent) = (theme::button(), theme::error(), theme::accent());
    // The label, its colour, its name, what opens it, and what a click does.
    type Case<'a> = (
        &'a str,
        ratatui::style::Color,
        &'a str,
        &'a [KeyCode],
        fn(&Helper, Option<PassingCommand>) -> bool,
    );
    let (c, e, s, x) = (
        &[KeyCode::Char('c')],
        &[KeyCode::Char('e')],
        &[KeyCode::Char('s')],
        &[KeyCode::Char('x')],
    );
    let delete = &[KeyCode::Char('x'), KeyCode::Enter];
    let normal = |helper: &Helper, _| {
        helper.input_mode == InputMode::Normal && helper.tc_list.testcases.len() == 3
    };
    let cases: [Case; 13] = [
        ("Cancel", quiet, "cancel · Esc", s, normal),
        (
            "Submit",
            theme::purple(),
            "submit · Enter",
            s,
            |_, sent| matches!(sent, Some(ToSubmitter(_))),
        ),
        ("Cancel", quiet, "cancel · Esc", delete, |helper, _| {
            helper.input_mode == InputMode::DeleteSelect
        }),
        ("Delete", error, "delete · Enter", delete, |helper, _| {
            helper.tc_list.testcases.len() == 2
        }),
        ("close", quiet, "close · Esc", c, normal),
        ("close", quiet, "close · Esc", &[], |helper, _| {
            !helper.show_help
        }),
        ("×", error, "remove this flag", c, |helper, _| {
            let hints = helper.config_menu.key_hints();
            helper.input_mode == InputMode::Config && hints.contains(&("Enter", "remove"))
        }),
        ("Esc to save", quiet, "save · Esc", e, normal),
        ("confirm", error, "confirm · Enter", x, |helper, _| {
            helper.input_mode == InputMode::ConfirmDelete
        }),
        ("cancel", quiet, "cancel · Esc", x, normal),
        ("copy", accent, "copy", &[], |helper, _| {
            helper.header_card.as_ref().unwrap().copied
                && helper.status.text() == Some("copied the problem name")
        }),
        ("stop", error, "stop · Esc", &[], |helper, _| {
            helper.session.as_ref().unwrap().stopping
        }),
        ("restart", accent, "restart · r", &[], |_, sent| {
            matches!(sent, Some(ToRunner(_)))
        }),
    ];
    for (label, color, name, open, done) in cases {
        for (width, height) in [(73, 40), (width, height)] {
            let small = height < 40;
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(work).unwrap();
            let fs_ops = FsOps::with_root(root.clone());
            assert!(fs_ops.save_config(&UserConfig {
                extra_flags: vec![format!("-I/{}", "long/".repeat(30))],
                compact: small,
                ..Default::default()
            }));
            let mut helper = if ["stop", "restart"].contains(&label) {
                let mut live = Helper::new(work.to_path_buf(), &fs_ops);
                let mut problem = sample_problem();
                problem.test_cases.clear();
                live.new_problem(problem);
                assert!(live.cmd_run().is_some());
                live.handle_event(key(KeyCode::Esc));
                live
            } else {
                judged_helper(work.to_path_buf(), &fs_ops)
            };
            for code in open {
                helper.handle_event(key(*code));
            }
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut away = Position::new(0, 3);
            let mut ground = theme::surface();
            helper.show_help = open.is_empty() && label == "close";
            if label == "copy" {
                terminal.draw(|f| helper.draw(f)).unwrap();
                let items = &helper.header_text;
                let on_name = items.iter().find(|(item, _)| *item == HeaderItem::Problem);
                let on_name = on_name.unwrap().1.as_position();
                helper.handle_event(mouse(MouseEventKind::Down(MouseButton::Left), on_name));
                helper.handle_event(mouse(MouseEventKind::Up(MouseButton::Left), on_name));
                terminal.draw(|f| helper.draw(f)).unwrap();
                // On the card, which stays open there.
                let card = helper.header_card.as_ref().unwrap().area;
                away = Position::new(card.x + 1, card.y + 1);
                ground = theme::card();
            }
            terminal.draw(|f| helper.draw(f)).unwrap();
            let y = match label {
                "Cancel" | "Submit" | "Delete" => height - 3,
                "close" if helper.show_help => find(&terminal, "Keys · ").y,
                "close" => find(&terminal, "Config").y,
                "×" => find(&terminal, " × ").y,
                "copy" => away.y,
                _ => height - 1,
            };
            // Where the words leave too little room, the key alone is shown.
            let name = match label {
                "confirm" | "cancel" | "stop" | "restart" if small => {
                    name.rsplit(' ').next().unwrap()
                }
                _ => name,
            };
            let at = check_button(
                &mut helper,
                &mut terminal,
                y,
                away,
                (label, name),
                (color, ground),
            );
            // The cell before it is no way to press it.
            let mode = helper.input_mode;
            if label != "copy" {
                let bar = Position::new(at.x - 2, y);
                press_and_release(&mut helper, bar, bar);
                assert_eq!(helper.input_mode, mode, "{label}");
                let hints = helper.config_menu.key_hints();
                assert!(!hints.contains(&("Enter", "remove")), "{label}");
            }
            let sent = press_and_release(&mut helper, at, at);
            assert!(done(&helper, sent), "{label} {width}x{height}");
        }
    }

    let _ = std::fs::remove_dir_all(&root);
}
