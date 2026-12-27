use std::{
    env,
    io::stdout,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::channel,
    time::{Duration, Instant},
};

use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{self, DisableMouseCapture, EnableMouseCapture},
        execute,
    },
};

use crate::{
    core::{
        HelperCommand,
        PassingCommand::{self, ToHelper, ToRunner, ToSubmitter},
        UserConfig,
        fs_ops::FsOps,
        receiver::{listen_port, spawn_server},
        runner::{kill_live_session, spawn_runner},
        submitter::spawn_submitter,
        sync::sync,
    },
    helper::Helper,
};

mod components;
mod core;
mod error;
mod helper;

fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;

    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("send") => {
            let action = args.get(1).map(String::as_str).unwrap_or_default();
            let file = args.get(2).map(String::as_str);
            if !matches!(action, "r" | "a" | "e" | "s") {
                if !action.is_empty() {
                    eprintln!("invalid action: {action}\n");
                }
                print_help();
                std::process::exit(2);
            }
            return send_command(action, file);
        }
        Some("sync") => return sync_command(&args[1..]),
        Some("-h" | "--help" | "help") => {
            print_help();
            return Ok(());
        }
        Some(other) => {
            eprintln!("unknown argument: {other}\n");
            print_help();
            std::process::exit(2);
        }
        None => {}
    }

    run_tui()
}

fn print_help() {
    println!(
        "zch — competitive programming helper\n\n\
         USAGE:\n\
         \x20 zch                          start the TUI (listens on 127.0.0.1:10043,\n\
         \x20                              saves received problems to the cwd)\n\
         \x20 zch send <action> [file]     talk to a running instance\n\
         \x20                              actions: r=run · e=edit · a=add · s=submit\n\
         \x20                              (submissions are confirmed and tracked in the TUI)\n\
         \x20 zch sync [folder]            link files with their saved cases after a\n\
         \x20                              folder was moved (default: this folder)\n\n\
         ENV:\n\
         \x20 ZCH_PORT   override the listener port (default 10043)\n"
    );
}

/// `zch sync [folder]`: works on the saved cases only, without the TUI.
fn sync_command(args: &[String]) -> color_eyre::Result<()> {
    let folder = match args {
        [] => env::current_dir()?,
        [flag] if matches!(flag.as_str(), "-h" | "--help") => {
            print_help();
            return Ok(());
        }
        [folder] => PathBuf::from(folder),
        _ => {
            eprintln!("zch sync takes one folder");
            std::process::exit(2);
        }
    };
    match sync(&FsOps::new(), &folder) {
        Ok(report) => println!("{report}"),
        Err(e) => {
            eprintln!("cannot sync {}: {e}", folder.display());
            std::process::exit(2);
        }
    }
    Ok(())
}

/// Client mode: used by Zed tasks to drive a running TUI, e.g.
/// `zch send r "${ZED_FILE}"`.
fn send_command(action: &str, file: Option<&str>) -> color_eyre::Result<()> {
    use std::io::{Read, Write};

    let port = listen_port();
    let mut path = format!("/command?action={}", core::receiver::url_encode(action));
    if let Some(file) = file
        && !file.is_empty()
    {
        path.push_str(&format!("&file={}", core::receiver::url_encode(file)));
    }

    let address = format!("127.0.0.1:{port}");
    let mut stream = std::net::TcpStream::connect(&address).map_err(|e| {
        color_eyre::eyre::eyre!("listener not running on {address} ({e}) — start zch first")
    })?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.write_all(format!("GET {path} HTTP/1.0\r\nHost: {address}\r\n\r\n").as_bytes())?;

    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);

    let (head, body) = response
        .split_once("\r\n\r\n")
        .unwrap_or((response.as_str(), ""));
    let status = head.lines().next().unwrap_or_default();
    let body = body.trim();
    if status.contains(" 200 ") {
        if !body.is_empty() {
            println!("{body}");
        }
        Ok(())
    } else if body.is_empty() {
        color_eyre::eyre::bail!("listener rejected the command ({status})")
    } else {
        color_eyre::eyre::bail!("{body}")
    }
}

fn run_tui() -> color_eyre::Result<()> {
    let fs_ops = FsOps::new();
    fs_ops.prune_binaries();
    let initial_dir = env::current_dir().unwrap_or_default();

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        kill_live_session();
        let _ = execute!(stdout(), DisableMouseCapture);
        ratatui::restore();
        default_hook(info);
    }));

    let mut terminal = ratatui::init();
    let mut helper = Helper::new(initial_dir, &fs_ops);
    helper.show_whats_new_after_upgrade();

    let _ = execute!(stdout(), EnableMouseCapture);
    let result = run_app(&mut terminal, &mut helper);
    // The runner thread cannot be joined here, but the process group can be
    // killed synchronously so quitting never leaves an interactive child
    // running in the background.
    kill_live_session();
    let _ = execute!(stdout(), DisableMouseCapture);

    ratatui::restore();
    result
}

/*
 * Threads:
 *   main     — UI + event loop (owns all state)
 *   listener — Competitive Companion HTTP server (:10043)
 *   runner   — compiles + runs test cases
 *   submitter— Safari submission automation (Codeforces)
 *
 * Workers never talk to each other; everything flows through `main_tx`.
 */
fn run_app(terminal: &mut DefaultTerminal, helper: &mut Helper) -> color_eyre::Result<()> {
    let (main_tx, main_rx) = channel::<PassingCommand>();
    let runner_tx = spawn_runner(main_tx.clone(), helper.fs_ops.clone());
    let submitter_tx = spawn_submitter(main_tx.clone());
    spawn_server(main_tx.clone());

    let mut last_tick = Instant::now();
    loop {
        let mut dirty = helper.dirty;
        helper.dirty = false;

        while let Ok(message) = main_rx.try_recv() {
            dirty = true;
            match message {
                ToRunner(command) => {
                    let _ = runner_tx.send(command);
                }
                ToSubmitter(command) => {
                    let _ = submitter_tx.send(command);
                }
                ToHelper(command) => match command {
                    HelperCommand::New(problem) => {
                        if let Some(path) = helper.new_problem(problem) {
                            // Read now, so a change in the config sheet applies
                            // to the very next problem.
                            let (config, _) = helper.fs_ops.load_config();
                            if let Err(program) = open_in_editor(&config, &path) {
                                helper.status.error(format!(
                                    "cannot run `{program}` — install the editor's command line tool, or set \"editor\" in the config"
                                ));
                            }
                        }
                    }
                    HelperCommand::Command {
                        file,
                        action,
                        reply,
                    } => {
                        let (command, outcome) = helper.external_command(file, action);
                        let _ = reply.send(outcome);
                        if let Some(command) = command {
                            let _ = main_tx.send(command);
                        }
                    }
                    HelperCommand::RunPhase { run_id, message } => {
                        helper.run_phase(run_id, message)
                    }
                    HelperCommand::CaseResult {
                        run_id,
                        index,
                        verdict,
                    } => helper.apply_case_result(run_id, index, verdict),
                    HelperCommand::RunFinished { run_id, elapsed_ms } => {
                        helper.run_finished(run_id, elapsed_ms)
                    }
                    HelperCommand::SessionChunk {
                        session_id,
                        stream,
                        text,
                    } => helper.session_chunk(session_id, stream, text),
                    HelperCommand::SessionEnded {
                        session_id,
                        message,
                    } => helper.session_ended(session_id, message),
                    HelperCommand::SubmitStatus { id, message } => {
                        helper.submit_status(id, message)
                    }
                    HelperCommand::SubmitFinished { id, result } => {
                        helper.submit_finished(id, result)
                    }
                    HelperCommand::Error(error) => helper.set_error(error),
                    HelperCommand::ListenerDown(reason) => helper.listener_down(reason),
                    HelperCommand::Quit => return Ok(()),
                },
            }
        }

        // Redraw on a timer only while something on screen is moving.
        let now = Instant::now();
        if let Some(interval) = helper.frame_interval(now)
            && now.saturating_duration_since(last_tick) >= interval
        {
            last_tick = now;
            dirty = true;
        }

        if event::poll(Duration::from_millis(16))? {
            while event::poll(Duration::from_millis(0))? {
                let event = event::read()?;
                if let Some(reply) = helper.handle_event(event) {
                    if matches!(reply, ToHelper(HelperCommand::Quit)) {
                        return Ok(());
                    }
                    let _ = main_tx.send(reply);
                }
                dirty = true;
            }
        }

        if dirty {
            terminal.draw(|frame| helper.draw(frame))?;
        }
    }
}

/// Opens `path` with the configured editor command; on failure, returns the
/// program that could not be run.
fn open_in_editor(config: &UserConfig, path: &Path) -> Result<(), String> {
    let (program, args) = config.editor_command();
    Command::new(&program)
        .args(args)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|_| program)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

    fn config_with(editor: &str) -> UserConfig {
        serde_json::from_value(serde_json::json!({ "editor": editor })).unwrap()
    }

    #[test]
    fn zed_is_run_with_add_to_window_then_the_file() {
        let dir = std::env::temp_dir().join(format!("zch_editor_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let record = dir.join("record");
        let script = dir.join("zed");
        fs::write(
            &script,
            format!("#!/bin/sh\necho \"$@\" > '{}'\n", record.display()),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let config = config_with(&script.display().to_string());
        open_in_editor(&config, Path::new("/tmp/A.cpp")).unwrap();
        for _ in 0..100 {
            // The shell creates the file before `echo` fills it.
            if fs::read_to_string(&record).is_ok_and(|text| text.ends_with('\n')) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read_to_string(&record).unwrap().trim(), "-a /tmp/A.cpp");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_editor_names_the_program_that_failed() {
        let config = config_with("no-such-editor-zch");
        assert_eq!(
            open_in_editor(&config, Path::new("/tmp/A.cpp")),
            Err("no-such-editor-zch".to_string())
        );
    }
}
