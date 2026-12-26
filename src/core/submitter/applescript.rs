//! The AppleScript engine: silent background submissions, Safari only.

use std::{
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use super::{
    outcome::status_for_line,
    platform::{Platform, host, tracking},
    scripts::Scripts,
};
use crate::error::AppError;

pub(super) const APP_NAME: &str = "Safari";
const SUBMISSION_TIMEOUT: Duration = Duration::from_secs(300);
const APPLESCRIPT_TEMPLATE: &str = include_str!("submit.applescript");

pub(super) fn safari_installed() -> bool {
    Path::new("/Applications/Safari.app").exists()
        || Path::new("/System/Applications/Safari.app").exists()
        || Path::new("/System/Cryptexes/App/System/Applications/Safari.app").exists()
}

pub(super) fn temp_file(prefix: &str, suffix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "cphelper_{prefix}_{}_{nanos}{suffix}",
        std::process::id()
    ))
}

/// Where the AppleScript finds each JavaScript file.
struct ScriptPaths<'a> {
    fill: &'a Path,
    baseline: &'a Path,
    result: &'a Path,
}

fn build_applescript(platform: &Platform, paths: &ScriptPaths, tag: &str) -> String {
    // Quotes inside the inline `do JavaScript` string must be escaped for AppleScript.
    let safe_selector = platform.ready_selector.replace('"', "\\\"");
    let (_prefix, results_url, results_mark) = tracking(&platform.submit_url);
    let cf_host = host(&platform.submit_url);
    APPLESCRIPT_TEMPLATE
        .replace("__APP__", APP_NAME)
        .replace("__SUBMIT_URL__", &platform.submit_url)
        .replace("__TAG__", tag)
        .replace("__CF_HOST__", cf_host)
        .replace("__RESULTS_URL__", &results_url)
        .replace("__RESULTS_MARK__", results_mark)
        .replace("__READY_SELECTOR__", &safe_selector)
        .replace("__FILL_JS_PATH__", &paths.fill.to_string_lossy())
        .replace("__BASELINE_JS_PATH__", &paths.baseline.to_string_lossy())
        .replace("__RESULT_JS_PATH__", &paths.result.to_string_lossy())
}

/// Run the submission in Safari and return the final state it reports.
pub(super) fn run_applescript(
    platform: &Platform,
    scripts: &Scripts,
    tag: &str,
    notify: impl Fn(String) + Send + Clone + 'static,
) -> Result<String, AppError> {
    let fill_path = temp_file("fill", ".js");
    let baseline_path = temp_file("baseline", ".js");
    let result_path = temp_file("result", ".js");
    let script_path = temp_file("run", ".applescript");

    let written = fs::write(&fill_path, &scripts.fill)
        .and_then(|_| fs::write(&baseline_path, &scripts.baseline))
        .and_then(|_| fs::write(&result_path, &scripts.result));
    if let Err(e) = written {
        for path in [&fill_path, &baseline_path, &result_path] {
            let _ = fs::remove_file(path);
        }
        return Err(AppError::Io(e.to_string()));
    }

    let paths = ScriptPaths {
        fill: &fill_path,
        baseline: &baseline_path,
        result: &result_path,
    };
    let script = build_applescript(platform, &paths, tag);
    fs::write(&script_path, script).map_err(|e| AppError::Io(e.to_string()))?;

    let result = (|| -> Result<String, AppError> {
        let mut child = Command::new("/usr/bin/osascript")
            .arg(&script_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AppError::Io(format!("failed to run osascript: {e}")))?;

        // Drain both pipes on their own threads: a full stderr pipe would block
        // osascript and the timeout below would never fire.
        let stderr = child.stderr.take().expect("stderr piped");
        let notify_thread = notify.clone();
        let stderr_reader = thread::spawn(move || {
            let mut buffer = String::new();
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                buffer.push_str(&line);
                buffer.push('\n');
                if let Some(msg) = status_for_line(line.trim()) {
                    notify_thread(msg);
                }
            }
            buffer
        });
        let stdout = child.stdout.take().expect("stdout piped");
        let stdout_reader = thread::spawn(move || {
            let mut buffer = String::new();
            let _ = BufReader::new(stdout).read_to_string(&mut buffer);
            buffer
        });

        let started = Instant::now();
        let outcome = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(Some(status)),
                Ok(None) => {
                    if started.elapsed() >= SUBMISSION_TIMEOUT {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Ok(None);
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(e);
                }
            }
        };

        let stderr_text = stderr_reader.join().unwrap_or_default();
        let stdout_text = stdout_reader.join().unwrap_or_default();

        match outcome {
            Err(e) => Err(AppError::Io(format!("failed to watch osascript: {e}"))),
            Ok(None) => Err(AppError::Io(format!(
                "submission timed out after {}s — the judge never answered",
                SUBMISSION_TIMEOUT.as_secs()
            ))),
            Ok(Some(status)) if !status.success() => {
                let detail = if stderr_text.trim().is_empty() {
                    stdout_text.trim()
                } else {
                    stderr_text.trim()
                };
                let detail = detail
                    .lines()
                    .rev()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("")
                    .trim();
                Err(AppError::Io(if detail.is_empty() {
                    format!("osascript exited with {status}")
                } else {
                    format!("osascript exited with {status}: {detail}")
                }))
            }
            Ok(Some(_)) => Ok(stdout_text.trim().to_string()),
        }
    })();

    let _ = fs::remove_file(&fill_path);
    let _ = fs::remove_file(&baseline_path);
    let _ = fs::remove_file(&result_path);
    let _ = fs::remove_file(&script_path);

    result
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::{fs, process::Command};

    use super::{ScriptPaths, build_applescript, temp_file};
    use crate::core::submitter::platform::detect_platform;

    #[test]
    fn generated_applescript_compiles() {
        let platform = detect_platform("https://codeforces.com/contest/2266/problem/E").unwrap();
        let fill = temp_file("testfill", ".js");
        let baseline = temp_file("testbaseline", ".js");
        let result = temp_file("testresult", ".js");
        fs::write(&fill, "1").unwrap();
        fs::write(&baseline, "1").unwrap();
        fs::write(&result, "1").unwrap();

        let paths = ScriptPaths {
            fill: &fill,
            baseline: &baseline,
            result: &result,
        };
        let script = build_applescript(&platform, &paths, "zchtest123");
        assert!(
            !script.contains("__"),
            "every placeholder must be filled:\n{script}"
        );
        assert!(
            !script.contains("window.location.reload"),
            "verdicts are polled in the background, never by reloading the tab"
        );
        assert!(
            script.contains("on findSubmitTab(theTab, wantedTag, cfHost)"),
            "tab lookup handler missing"
        );
        assert!(script.contains("#zchtest123"), "unique tab tag missing");
        assert!(
            script.contains("window.name"),
            "window.name identity tracking missing"
        );
        assert!(
            !script.contains("fallback")
                && !script.contains("contestPrefix")
                && !script.contains("if u starts with contestPrefix"),
            "fallback matching any tab of the contest must be gone:\n{script}"
        );
        assert!(
            script.contains("NOT FOUND: it may not have been submitted; check My submissions"),
            "not-found ending missing"
        );
        assert!(
            !script.contains("id of"),
            "Safari tabs have no scriptable id — identity lookup must not come back"
        );
        assert!(
            script.contains("https://codeforces.com/contest/2266/my"),
            "results URL missing"
        );
        assert!(
            script.contains("display notification"),
            "captcha alert missing"
        );
        let script_path = temp_file("testcompile", ".applescript");
        let out_path = temp_file("testcompile", ".scpt");
        fs::write(&script_path, script).unwrap();

        let compile = Command::new("/usr/bin/osacompile")
            .arg("-o")
            .arg(&out_path)
            .arg(&script_path)
            .output()
            .expect("osacompile should run");

        let _ = fs::remove_file(&fill);
        let _ = fs::remove_file(&baseline);
        let _ = fs::remove_file(&result);
        let _ = fs::remove_file(&script_path);
        let _ = fs::remove_file(&out_path);

        assert!(
            compile.status.success(),
            "AppleScript failed to compile:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );
    }
}
