//! Compiling a solution, and skipping it when nothing relevant changed.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use super::{RunnerState, session::kill_session_group};
use crate::core::{
    ActiveProblem, Language, Toolchain,
    fs_ops::{FsOps, write_atomic},
};

pub(super) const POLL_INTERVAL: Duration = Duration::from_millis(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ArtifactStamp {
    modified: SystemTime,
    len: u64,
}

impl ArtifactStamp {
    fn encode(&self) -> String {
        let nanos = self
            .modified
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{nanos} {}", self.len)
    }
}

impl RunnerState {
    fn compiler_id(&mut self, program: &str) -> &str {
        self.compiler_ids
            .entry(program.to_string())
            .or_insert_with(|| {
                Command::new(program)
                    .arg("--version")
                    .stdin(Stdio::null())
                    .output()
                    .map(|out| {
                        let mut id = String::from_utf8_lossy(&out.stdout).into_owned();
                        id.push_str(&String::from_utf8_lossy(&out.stderr));
                        id
                    })
                    .unwrap_or_default()
            })
    }
}

pub(super) enum Compile {
    NotNeeded,
    Skipped,
    Compiled(Duration),
    Cancelled,
}

/// Everything that decides what a compile produces: the source, language,
/// flags, compiler version, and where the output goes.
fn cache_key(
    problem: &ActiveProblem,
    toolchain: &Toolchain,
    compiler_id: &str,
    fs_ops: &FsOps,
) -> std::io::Result<u64> {
    let source = fs::read(&problem.code_file)?;
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    problem.code_file.hash(&mut hasher);
    toolchain.hash(&mut hasher);
    compiler_id.hash(&mut hasher);
    fs_ops.binary_dir.join(&problem.name).hash(&mut hasher);
    Ok(hasher.finish())
}

/// The cache record next to the binary: `<key> <artifact mtime> <len>`.
/// It lives on disk, so an unchanged file is not recompiled after a restart.
fn cache_record_path(problem: &ActiveProblem, fs_ops: &FsOps) -> PathBuf {
    fs_ops.binary_dir.join(format!("{}.zchkey", problem.name))
}

fn cache_record(key: u64, stamp: &ArtifactStamp) -> String {
    format!("{key:016x} {}", stamp.encode())
}

pub(super) fn compile(
    problem: &ActiveProblem,
    toolchain: &Toolchain,
    fs_ops: &FsOps,
    cache: &mut RunnerState,
    cancel: &AtomicBool,
) -> Result<Compile, String> {
    if cancel.load(Ordering::SeqCst) {
        return Ok(Compile::Cancelled);
    }
    if !problem.code_file.exists() {
        return Err(format!(
            "source file not found: {}",
            problem.code_file.display()
        ));
    }

    let binary_path = fs_ops.binary_dir.join(&problem.name);
    let Some((program, args)) =
        toolchain
            .language
            .compile_cmd(&problem.code_file, &binary_path, &toolchain.flags)
    else {
        return Ok(Compile::NotNeeded);
    };
    let artifact_path = artifact_path(problem, toolchain.language, &binary_path);

    let compiler_id = cache.compiler_id(&program).to_string();
    let key = cache_key(problem, toolchain, &compiler_id, fs_ops)
        .map_err(|e| format!("cannot read {}: {e}", problem.code_file.display()))?;
    let record_path = cache_record_path(problem, fs_ops);
    if let Some(stamp) = artifact_path.as_deref().and_then(artifact_stamp)
        && fs::read_to_string(&record_path).ok().as_deref() == Some(&cache_record(key, &stamp))
    {
        return Ok(Compile::Skipped);
    }
    // The old record no longer describes the artifact, whatever happens next.
    let _ = fs::remove_file(&record_path);

    let start = Instant::now();
    let Some(output) = wait_for_command(&program, &args, cancel)? else {
        return Ok(Compile::Cancelled);
    };
    if !output.status.success() {
        let mut error = String::from_utf8_lossy(&output.stderr).to_string();
        if error.trim().is_empty() {
            error = String::from_utf8_lossy(&output.stdout).to_string();
        }
        return Err(error.trim_end().to_string());
    }

    if let Some(stamp) = artifact_path.as_deref().and_then(artifact_stamp) {
        let _ = write_atomic(&record_path, cache_record(key, &stamp).as_bytes());
    }
    Ok(Compile::Compiled(start.elapsed()))
}

fn artifact_path(
    problem: &ActiveProblem,
    language: Language,
    binary_path: &Path,
) -> Option<PathBuf> {
    match language {
        Language::Cpp => Some(binary_path.to_path_buf()),
        Language::Java => Some(problem.code_file.with_extension("class")),
        Language::Python => None,
    }
}

fn artifact_stamp(path: &Path) -> Option<ArtifactStamp> {
    let metadata = fs::metadata(path).ok()?;
    Some(ArtifactStamp {
        modified: metadata.modified().ok()?,
        len: metadata.len(),
    })
}

/// Start a child in its own process group on Unix, so cancelling can take
/// down compiler drivers and their children instead of only the direct child.
pub(super) fn command(program: &str, args: &[String]) -> duct::Expression {
    let expression = duct::cmd(program, args);
    #[cfg(unix)]
    let expression = {
        use std::os::unix::process::CommandExt;
        expression.before_spawn(|cmd| {
            cmd.process_group(0);
            Ok(())
        })
    };
    expression
}

pub(super) fn stop(handle: &duct::Handle) {
    if let Some(pid) = handle.pids().first() {
        kill_session_group(*pid as i32);
    }
    let _ = handle.kill();
    let _ = handle.wait();
}

/// Run a blocking compiler while still honouring the cancel flag.
fn wait_for_command(
    program: &str,
    args: &[String],
    cancel: &AtomicBool,
) -> Result<Option<Output>, String> {
    let handle = command(program, args)
        .stdout_capture()
        .stderr_capture()
        .unchecked()
        .start()
        .map_err(|e| format!("failed to start {program}: {e}"))?;

    loop {
        match handle.try_wait() {
            Ok(Some(output)) => return Ok(Some(output.clone())),
            Ok(None) => {
                if cancel.load(Ordering::SeqCst) {
                    stop(&handle);
                    return Ok(None);
                }
                thread::sleep(POLL_INTERVAL);
            }
            Err(e) => return Err(format!("failed to read {program} status: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc::channel};

    use super::*;
    use crate::core::{
        ReceivingTestCase, RunnerCommand, UserConfig, Verdict,
        runner::{spawn_runner, test_support::collect_run},
    };

    #[test]
    fn compile_cache_key_tracks_source_flags_and_language() {
        let root = std::env::temp_dir().join(format!("zcph_runner_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("A.cpp");
        std::fs::write(&file, "int main() {}").unwrap();
        let fs_ops = FsOps::with_root(root.clone());

        let problem = ActiveProblem {
            name: "A".into(),
            url: String::new(),
            time_limit: 1000,
            test_cases: Vec::new(),
            code_file: file.clone(),
            checker: None,
            original: None,
        };
        let cpp = Toolchain {
            language: Language::Cpp,
            flags: vec!["-O2".into()],
        };
        let first = cache_key(&problem, &cpp, "g++ 1", &fs_ops).unwrap();
        assert_eq!(first, cache_key(&problem, &cpp, "g++ 1", &fs_ops).unwrap());

        let mut other_flags = cpp.clone();
        other_flags.flags.push("-std=c++20".into());
        assert_ne!(
            first,
            cache_key(&problem, &other_flags, "g++ 1", &fs_ops).unwrap()
        );

        // A compiler upgrade invalidates the binary too.
        assert_ne!(first, cache_key(&problem, &cpp, "g++ 2", &fs_ops).unwrap());

        std::fs::write(&file, "int main() { return 0; }").unwrap();
        assert_ne!(first, cache_key(&problem, &cpp, "g++ 1", &fs_ops).unwrap());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn second_run_reuses_the_compiled_binary() {
        if std::process::Command::new("g++")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }

        let root =
            std::env::temp_dir().join(format!("zcph_runner_compile_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Cpp,
            extra_flags: vec![],
            ..Default::default()
        }));

        let code_file = root.join("Add.cpp");
        std::fs::write(
            &code_file,
            "#include <iostream>\nint main() { long long a, b; std::cin >> a >> b; std::cout << a + b << '\\n'; }\n",
        )
        .unwrap();

        let problem = ActiveProblem {
            name: "Add".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: vec![ReceivingTestCase {
                input: "1 2".into(),
                expected_output: "3".into(),
            }],
            code_file,
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);

        let collect = |run_id: u64| {
            runner_tx
                .send(RunnerCommand::RunCode {
                    problem: problem.clone(),
                    only: None,
                    run_id,
                    cancel: Arc::new(AtomicBool::new(false)),
                })
                .unwrap();
            collect_run(&main_rx, run_id, Duration::from_secs(20))
        };

        let (phases, verdicts) = collect(1);
        assert!(
            phases.iter().any(|phase| phase.contains("compiled in")),
            "{phases:?}"
        );
        assert!(matches!(verdicts[0], Verdict::Success { .. }));

        let (phases, verdicts) = collect(2);
        assert!(
            phases.iter().any(|phase| phase.contains("compile skipped")),
            "{phases:?}"
        );
        assert!(matches!(verdicts[0], Verdict::Success { .. }));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn java_recompiles_after_source_changes() {
        if std::process::Command::new("javac")
            .arg("-version")
            .output()
            .is_err()
            || std::process::Command::new("java")
                .arg("-version")
                .output()
                .is_err()
        {
            return;
        }

        let root = std::env::temp_dir().join(format!("zcph_runner_java_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        assert!(fs_ops.save_config(&UserConfig {
            language: Language::Java,
            extra_flags: vec![],
            ..Default::default()
        }));

        let code_file = root.join("JavaCache.java");
        let write = |body: &str| {
            std::fs::write(
                &code_file,
                format!(
                    "public class JavaCache {{ public static void main(String[] args) {{ {body} }} }}"
                ),
            )
            .unwrap();
        };
        write("System.out.println(1);");

        let problem = ActiveProblem {
            name: "JavaCache".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: vec![ReceivingTestCase {
                input: String::new(),
                expected_output: "1".into(),
            }],
            code_file: code_file.clone(),
            checker: None,
            original: None,
        };

        let (main_tx, main_rx) = channel();
        let runner_tx = spawn_runner(main_tx, fs_ops);
        let run = |run_id: u64| {
            runner_tx
                .send(RunnerCommand::RunCode {
                    problem: problem.clone(),
                    only: None,
                    run_id,
                    cancel: Arc::new(AtomicBool::new(false)),
                })
                .unwrap();
            collect_run(&main_rx, run_id, Duration::from_secs(20))
        };

        let (phases, _) = run(1);
        assert!(
            phases.iter().any(|phase| phase.contains("compiled in")),
            "{phases:?}"
        );

        let (phases, _) = run(2);
        assert!(
            phases.iter().any(|phase| phase.contains("compile skipped")),
            "{phases:?}"
        );

        write("System.out.println(222222);");
        let (phases, _) = run(3);
        assert!(
            phases.iter().any(|phase| phase.contains("compiled in")),
            "{phases:?}"
        );

        // Restoring the old source must not reuse the class from run 3.
        write("System.out.println(1);");
        let (phases, verdicts) = run(4);
        assert!(
            phases.iter().any(|phase| phase.contains("compiled in")),
            "{phases:?}"
        );
        match verdicts.first() {
            Some(Verdict::Success { output, .. }) => {
                assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "1");
            }
            other => panic!("expected a successful run, got {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn compiled_binaries_survive_a_restart() {
        if std::process::Command::new("g++")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let root = std::env::temp_dir().join(format!("zcph_runner_restart_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fs_ops = FsOps::with_root(root.clone());
        let code_file = root.join("Restart.cpp");
        std::fs::write(&code_file, "int main() { return 0; }\n").unwrap();
        let problem = ActiveProblem {
            name: "Restart".into(),
            url: String::new(),
            time_limit: 3000,
            test_cases: vec![ReceivingTestCase {
                input: String::new(),
                expected_output: String::new(),
            }],
            code_file,
            checker: None,
            original: None,
        };

        let run = |run_id: u64| {
            // A fresh runner each time, as after quitting and restarting zch.
            let (main_tx, main_rx) = channel();
            let runner_tx = spawn_runner(main_tx, fs_ops.clone());
            runner_tx
                .send(RunnerCommand::RunCode {
                    problem: problem.clone(),
                    only: None,
                    run_id,
                    cancel: Arc::new(AtomicBool::new(false)),
                })
                .unwrap();
            collect_run(&main_rx, run_id, Duration::from_secs(20)).0
        };
        let phases = run(1);
        assert!(
            phases.iter().any(|p| p.contains("compiled in")),
            "{phases:?}"
        );
        let phases = run(2);
        assert!(
            phases.iter().any(|p| p.contains("compile skipped")),
            "{phases:?}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
