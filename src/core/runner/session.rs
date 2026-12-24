//! Interactive sessions: the program on a pseudo-terminal, talking to the UI
//! until it exits or is stopped.

use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc::{Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use portable_pty::{Child as PtyChild, CommandBuilder, MasterPty, PtySize, native_pty_system};

use super::{
    RunnerState,
    compile::{Compile, compile},
    text_filter::{ControlFilter, Utf8Decoder},
};
use crate::core::{
    ActiveProblem, HelperCommand, PassingCommand, SessionInput, SessionStream, fs_ops::FsOps,
};

const SESSION_POLL_INTERVAL: Duration = Duration::from_millis(15);
const SESSION_DRAIN_TIMEOUT: Duration = Duration::from_millis(750);

/// The process group of the live interactive child, if any. This lets the UI
/// kill the child synchronously on quit or panic instead of hoping the runner
/// thread wakes up before the process exits.
static ACTIVE_SESSION_PGID: AtomicI32 = AtomicI32::new(0);

/// Kill the process group of the live interactive session, if one is running.
/// Safe to call from any thread and from the panic hook.
pub fn kill_live_session() {
    let pgid = ACTIVE_SESSION_PGID.swap(0, Ordering::SeqCst);
    if pgid > 0 {
        #[cfg(unix)]
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
    }
}

/// Everything the UI and the runner share for one interactive session.
pub(super) struct SessionChannels {
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) input: Receiver<SessionInput>,
    pub(super) pgid: Arc<AtomicI32>,
}

/// Compile with the shared cache, then leave the program running on a
/// pseudo-terminal. A PTY is what makes the feature actually interactive:
/// the child sees a terminal, so libc/Python do not silently block-buffer
/// prompts, stdout and stderr share one ordered stream, and the line
/// discipline handles Ctrl-C/Ctrl-D for us.
pub(super) fn run_interactive(
    problem: &ActiveProblem,
    session_id: u64,
    fs_ops: &FsOps,
    tx: &Sender<PassingCommand>,
    cache: &mut RunnerState,
    channels: SessionChannels,
) {
    let SessionChannels {
        cancel,
        input,
        pgid,
    } = channels;
    let cancel = &cancel;
    let (config, _) = fs_ops.load_config();
    let send_end = |message: String| {
        let _ = tx.send(PassingCommand::ToHelper(HelperCommand::SessionEnded {
            session_id,
            message,
        }));
    };
    let send_chunk = |stream: SessionStream, text: String| {
        let _ = tx.send(PassingCommand::ToHelper(HelperCommand::SessionChunk {
            session_id,
            stream,
            text,
        }));
    };

    if cancel.load(Ordering::SeqCst) {
        send_end("stopped".to_string());
        return;
    }

    let toolchain = config.toolchain_for(&problem.code_file);
    let binary_path = fs_ops.binary_dir.join(&problem.name);
    let compiles = toolchain
        .language
        .compile_cmd(&problem.code_file, &binary_path, &toolchain.flags)
        .is_some();
    if compiles {
        send_chunk(SessionStream::Status, "compiling…\n".to_string());
    }
    match compile(problem, &toolchain, fs_ops, cache, cancel) {
        Err(error) => {
            if !error.is_empty() {
                send_chunk(SessionStream::Err, format!("{error}\n"));
            }
            send_end("compile failed".to_string());
            return;
        }
        Ok(Compile::Cancelled) => {
            send_end("stopped".to_string());
            return;
        }
        Ok(Compile::Compiled(took)) => {
            send_chunk(
                SessionStream::Status,
                format!("compiled in {}ms\n", took.as_millis()),
            );
        }
        Ok(Compile::Skipped) => {
            send_chunk(
                SessionStream::Status,
                "sources unchanged — compile skipped\n".to_string(),
            );
        }
        Ok(Compile::NotNeeded) => {}
    }

    if cancel.load(Ordering::SeqCst) {
        send_end("stopped".to_string());
        return;
    }

    let (program, args) = toolchain.language.run_cmd(&problem.code_file, &binary_path);
    let PtySession {
        mut child,
        reader,
        writer,
        pid,
    } = match spawn_session(&program, &args) {
        Ok(session) => session,
        Err(error) => {
            send_chunk(SessionStream::Err, format!("{error}\n"));
            send_end("failed to start".to_string());
            return;
        }
    };
    if let Some(pid) = pid {
        pgid.store(pid as i32, Ordering::SeqCst);
        ACTIVE_SESSION_PGID.store(pid as i32, Ordering::SeqCst);
    }

    let reader_tx = tx.clone();
    let reader_thread = thread::spawn(move || pump_session(reader, session_id, reader_tx));
    // Input gets its own thread so a child that stops reading can never wedge
    // the runner: cancelling kills the group, which unblocks the write.
    thread::spawn(move || pump_input(writer, input));
    send_chunk(SessionStream::Status, "running\n".to_string());

    let status = loop {
        if cancel.load(Ordering::SeqCst) {
            stop_session_child(&mut child);
            break None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => thread::sleep(SESSION_POLL_INTERVAL),
            Err(error) => {
                send_chunk(
                    SessionStream::Err,
                    format!("failed to read process status: {error}\n"),
                );
                stop_session_child(&mut child);
                break None;
            }
        }
    };

    if let Some(pid) = pid {
        let _ = pgid.compare_exchange(pid as i32, 0, Ordering::SeqCst, Ordering::SeqCst);
        let _ =
            ACTIVE_SESSION_PGID.compare_exchange(pid as i32, 0, Ordering::SeqCst, Ordering::SeqCst);
    }

    // Give the reader a moment to deliver the last bytes. A grandchild that
    // inherited the PTY must not be allowed to hang the runner forever.
    drain_reader(reader_thread, SESSION_DRAIN_TIMEOUT);

    let message = match status {
        None => "stopped".to_string(),
        Some(status) if status.success() => "exited".to_string(),
        Some(status) => match status.signal() {
            Some(signal) => format!("terminated by {signal}"),
            None => format!("exited with code {}", status.exit_code()),
        },
    };
    send_end(message);
}

struct PtySession {
    child: Box<dyn PtyChild + Send + Sync>,
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    pid: Option<u32>,
}

fn spawn_session(program: &str, args: &[String]) -> Result<PtySession, String> {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|error| format!("failed to allocate a pseudo-terminal: {error}"))?;
    configure_pty(pair.master.as_ref())?;

    let mut builder = CommandBuilder::new(program);
    builder.args(args);
    builder.env("TERM", "dumb");
    builder.env("NO_COLOR", "1");
    // Harmless for other languages, and belt-and-braces for Python even on
    // platforms where the PTY does not force line buffering.
    builder.env("PYTHONUNBUFFERED", "1");

    let child = pair
        .slave
        .spawn_command(builder)
        .map_err(|error| format!("failed to start {program}: {error}"))?;
    let pid = child.process_id();
    let reader = pair
        .master
        .try_clone_reader()
        .map_err(|error| format!("failed to read from {program}: {error}"))?;
    let writer = pair
        .master
        .take_writer()
        .map_err(|error| format!("failed to write to {program}: {error}"))?;
    drop(pair.slave);
    Ok(PtySession {
        child,
        reader,
        writer,
        pid,
    })
}

#[cfg(unix)]
fn configure_pty(master: &dyn MasterPty) -> Result<(), String> {
    let Some(fd) = master.as_raw_fd() else {
        return Ok(());
    };
    unsafe {
        let mut term: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut term) != 0 {
            return Err(format!(
                "failed to inspect the pseudo-terminal: {}",
                std::io::Error::last_os_error()
            ));
        }
        // We echo the user's line ourselves, in the transcript, so the line
        // discipline must not echo it a second time (and must not echo ^C).
        term.c_lflag &= !(libc::ECHO | libc::ECHOE | libc::ECHOK | libc::ECHONL);
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "freebsd"))]
        {
            term.c_lflag &= !libc::ECHOCTL;
        }
        if libc::tcsetattr(fd, libc::TCSANOW, &term) != 0 {
            return Err(format!(
                "failed to configure the pseudo-terminal: {}",
                std::io::Error::last_os_error()
            ));
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn configure_pty(_master: &dyn MasterPty) -> Result<(), String> {
    Ok(())
}

fn pump_input(mut writer: Box<dyn Write + Send>, input: Receiver<SessionInput>) {
    for item in input {
        let result = match item {
            SessionInput::Line(line) => writer
                .write_all(line.as_bytes())
                .and_then(|_| writer.write_all(b"\n")),
            SessionInput::Eof => writer.write_all(&[0x04]),
            SessionInput::Interrupt => writer.write_all(&[0x03]),
        };
        if result.and_then(|_| writer.flush()).is_err() {
            break;
        }
    }
}

fn pump_session(mut reader: Box<dyn Read + Send>, session_id: u64, tx: Sender<PassingCommand>) {
    let mut filter = ControlFilter::default();
    let mut decoder = Utf8Decoder::default();
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let filtered = filter.push(&buf[..n]);
                let text = decoder.push(&filtered);
                if !text.is_empty()
                    && tx
                        .send(PassingCommand::ToHelper(HelperCommand::SessionChunk {
                            session_id,
                            stream: SessionStream::Out,
                            text,
                        }))
                        .is_err()
                {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let tail = decoder.finish();
    if !tail.is_empty() {
        let _ = tx.send(PassingCommand::ToHelper(HelperCommand::SessionChunk {
            session_id,
            stream: SessionStream::Out,
            text: tail,
        }));
    }
}

fn stop_session_child(child: &mut Box<dyn PtyChild + Send + Sync>) {
    if let Some(pid) = child.process_id() {
        kill_session_group(pid as i32);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Kill a whole process group. Public so the UI can tear a session down
/// synchronously instead of waiting for the runner's next poll.
pub fn kill_session_group(pid: i32) {
    if pid <= 0 {
        return;
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
    }
    #[cfg(not(unix))]
    let _ = pid;
}

fn drain_reader(handle: thread::JoinHandle<()>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while !handle.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard, mpsc::channel};

    use super::*;
    use crate::core::{Language, RunnerCommand, UserConfig, runner::spawn_runner};

    /// The live-session process group is process-global, so interactive tests
    /// must not run at the same time as each other.
    static SESSION_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn session_test_lock() -> MutexGuard<'static, ()> {
        SESSION_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn collect_session(
        main_rx: &Receiver<PassingCommand>,
        session_id: u64,
        timeout: Duration,
    ) -> (String, String, Option<String>) {
        let mut out = String::new();
        let mut status = String::new();
        let mut ended = None;
        while let Ok(message) = main_rx.recv_timeout(timeout) {
            if let PassingCommand::ToHelper(command) = message {
                match command {
                    HelperCommand::SessionChunk {
                        session_id: id,
                        stream,
                        text,
                    } if id == session_id => match stream {
                        SessionStream::Status => status.push_str(&text),
                        SessionStream::Out | SessionStream::Err => out.push_str(&text),
                    },
                    HelperCommand::SessionEnded {
                        session_id: id,
                        message,
                    } if id == session_id => {
                        ended = Some(message);
                        break;
                    }
                    _ => {}
                }
            }
        }
        (out, status, ended)
    }

    #[test]
    fn interactive_session_streams_input_and_eof() {
        let _guard = session_test_lock();
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("zcph_runner_session_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Python,
            extra_flags: vec![],
            ..Default::default()
        }));
        let code_file = root.join("Live.py");
        std::fs::write(
            &code_file,
            "import sys\nline = sys.stdin.readline()\nprint('got:' + line.strip(), flush=True)\nrest = sys.stdin.read()\nprint('eof:' + rest.strip(), flush=True)\n",
        )
        .unwrap();
        let problem = ActiveProblem {
            name: "Live".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: Vec::new(),
            code_file,
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);
        let (input_tx, input_rx) = channel();
        let session_id = 41;
        runner_tx
            .send(RunnerCommand::Interact {
                problem,
                session_id,
                cancel: Arc::new(AtomicBool::new(false)),
                input: input_rx,
                pgid: Arc::new(AtomicI32::new(0)),
            })
            .unwrap();
        input_tx.send(SessionInput::Line("42".into())).unwrap();
        input_tx.send(SessionInput::Eof).unwrap();

        let (out, status, ended) = collect_session(&main_rx, session_id, Duration::from_secs(20));
        assert!(status.contains("running"), "{status:?}");
        // The pty must not echo the line: the UI prints it, exactly once, so
        // the transcript stays ordered and styled.
        assert_eq!(out.trim(), "got:42\neof:", "unexpected transcript: {out:?}");
        assert_eq!(ended.as_deref(), Some("exited"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn interactive_cancel_kills_the_child() {
        let _guard = session_test_lock();
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let root =
            std::env::temp_dir().join(format!("zcph_runner_session_cancel_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Python,
            extra_flags: vec![],
            ..Default::default()
        }));
        let code_file = root.join("HangLive.py");
        std::fs::write(&code_file, "while True:\n    pass\n").unwrap();
        let problem = ActiveProblem {
            name: "HangLive".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: Vec::new(),
            code_file,
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);
        let (_input_tx, input_rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let session_id = 42;
        runner_tx
            .send(RunnerCommand::Interact {
                problem,
                session_id,
                cancel: cancel.clone(),
                input: input_rx,
                pgid: Arc::new(AtomicI32::new(0)),
            })
            .unwrap();
        thread::sleep(Duration::from_millis(200));
        let stopped_at = Instant::now();
        cancel.store(true, Ordering::SeqCst);
        let (_, _, ended) = collect_session(&main_rx, session_id, Duration::from_secs(2));
        assert_eq!(ended.as_deref(), Some("stopped"));
        assert!(
            stopped_at.elapsed() < Duration::from_secs(1),
            "cancellation took {:?}",
            stopped_at.elapsed()
        );
        kill_live_session();

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn interactive_interrupt_reaches_the_child() {
        let _guard = session_test_lock();
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let root =
            std::env::temp_dir().join(format!("zcph_runner_session_int_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Python,
            extra_flags: vec![],
            ..Default::default()
        }));
        let code_file = root.join("InterruptLive.py");
        std::fs::write(
            &code_file,
            "import time\nprint('ready', flush=True)\nwhile True:\n    time.sleep(0.05)\n",
        )
        .unwrap();
        let problem = ActiveProblem {
            name: "InterruptLive".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: Vec::new(),
            code_file,
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);
        let (input_tx, input_rx) = channel();
        let session_id = 43;
        runner_tx
            .send(RunnerCommand::Interact {
                problem,
                session_id,
                cancel: Arc::new(AtomicBool::new(false)),
                input: input_rx,
                pgid: Arc::new(AtomicI32::new(0)),
            })
            .unwrap();

        let mut out = String::new();
        let mut sent = false;
        let mut ended = None;
        while let Ok(message) = main_rx.recv_timeout(Duration::from_secs(5)) {
            if let PassingCommand::ToHelper(command) = message {
                match command {
                    HelperCommand::SessionChunk {
                        session_id: id,
                        stream,
                        text,
                    } if id == session_id => {
                        if stream != SessionStream::Status {
                            out.push_str(&text);
                        }
                        if !sent && out.contains("ready") {
                            input_tx.send(SessionInput::Interrupt).unwrap();
                            sent = true;
                        }
                    }
                    HelperCommand::SessionEnded {
                        session_id: id,
                        message,
                    } if id == session_id => {
                        ended = Some(message);
                        break;
                    }
                    _ => {}
                }
            }
        }
        assert!(sent, "the session never became ready: {out:?}");
        assert!(
            out.contains("KeyboardInterrupt"),
            "Ctrl-C did not reach the child: {out:?}"
        );
        assert!(ended.is_some(), "the session should report an end");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn kill_live_session_terminates_the_current_child() {
        let _guard = session_test_lock();
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let root =
            std::env::temp_dir().join(format!("zcph_runner_session_kill_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Python,
            extra_flags: vec![],
            ..Default::default()
        }));
        let code_file = root.join("KillLive.py");
        std::fs::write(&code_file, "while True:\n    pass\n").unwrap();
        let problem = ActiveProblem {
            name: "KillLive".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: Vec::new(),
            code_file,
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);
        let (_input_tx, input_rx) = channel();
        let pgid = Arc::new(AtomicI32::new(0));
        let session_id = 44;
        runner_tx
            .send(RunnerCommand::Interact {
                problem,
                session_id,
                cancel: Arc::new(AtomicBool::new(false)),
                input: input_rx,
                pgid: pgid.clone(),
            })
            .unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while pgid.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            pgid.load(Ordering::SeqCst) > 0,
            "the session never became live"
        );

        kill_live_session();
        assert_eq!(ACTIVE_SESSION_PGID.load(Ordering::SeqCst), 0);
        let (_, _, ended) = collect_session(&main_rx, session_id, Duration::from_secs(2));
        assert!(ended.is_some(), "the runner should notice the killed child");

        let _ = std::fs::remove_dir_all(&root);
    }
}
