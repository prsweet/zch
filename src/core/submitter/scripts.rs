//! The JavaScript injected into the Codeforces tab, with its placeholders filled.
//!
//! The `.js` files must stay pure ASCII: AppleScript reads them as MacRoman.

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};

use super::platform::{Platform, tracking};

/// Fills in the submit form and presses submit.
const FILL_JS: &str = include_str!("fill.js");

/// Run on the submit page before submitting: the newest submission id on the
/// results page. Anything above it afterwards is a new submission.
const BASELINE_JS: &str = include_str!("baseline.js");

/// One verdict poll, answered as `<submission id>|<state>`. The AppleScript
/// prepends `ZCH_ID` (the id once known) and `ZCH_BASE` (the baseline).
///
/// The results page is fetched with a synchronous XHR and parsed off-screen
/// instead of reloading the tab: no CSS/JS/images per poll, so Codeforces is
/// far less likely to throttle or challenge us. The row is picked by id —
/// never "the top row" — so parallel submissions cannot read each other's
/// verdict, and an old verdict for the same problem is never reported.
const RESULT_JS: &str = include_str!("result.js");

/// The JavaScript files the AppleScript reads.
pub(super) struct Scripts {
    pub(super) fill: String,
    pub(super) baseline: String,
    pub(super) result: String,
}

impl Scripts {
    pub(super) fn new(platform: &Platform, code: &str, language_id: &str) -> Self {
        let lang_id = js_literal_safe(language_id);
        let problem_code = js_literal_safe(&platform.problem_code.to_uppercase());
        let code_b64 = BASE64.encode(strip_metadata(code).as_bytes());

        let (_, results_url, _) = tracking(&platform.submit_url);
        let results_path = results_url
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|i| rest[i..].to_string()))
            .unwrap_or_else(|| "/".to_string());
        let results_path = js_literal_safe(&results_path);

        Self {
            fill: FILL_JS
                .replace("__CODE_B64__", &code_b64)
                .replace("__LANG_ID__", &lang_id)
                .replace("__PROBLEM_CODE__", &problem_code),
            baseline: BASELINE_JS.replace("__RESULTS_PATH__", &results_path),
            result: RESULT_JS
                .replace("__RESULTS_PATH__", &results_path)
                .replace("__PROBLEM_CODE__", &problem_code),
        }
    }
}

/// Remove the `// URL:` header (and legacy embedded test blocks) before submitting.
fn strip_metadata(code: &str) -> String {
    let mut out = code.to_string();
    if let Some(start) = out.find("/* === TEST CASES ===")
        && let Some(end_rel) = out[start..].find("=== END TEST CASES === */")
    {
        let end = start + end_rel + "=== END TEST CASES === */".len();
        out.replace_range(start..end, "");
    }
    out.lines()
        .filter(|l| !(l.starts_with("// URL:") || l.starts_with("# URL:")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Values pasted into a single-quoted JS string: anything but plain
/// URL/identifier characters is dropped, so a crafted URL cannot break out.
fn js_literal_safe(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "/?=&._-".contains(*c))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{fs, process::Command};

    use super::{BASELINE_JS, FILL_JS, RESULT_JS, js_literal_safe, strip_metadata};
    use crate::core::submitter::applescript::temp_file;

    #[test]
    fn values_pasted_into_javascript_cannot_escape_the_string() {
        assert_eq!(js_literal_safe("A1"), "A1");
        assert_eq!(js_literal_safe("/contest/1/my"), "/contest/1/my");
        assert_eq!(
            js_literal_safe("/problemset/status?my=on"),
            "/problemset/status?my=on"
        );
        assert_eq!(js_literal_safe("A');alert(1);//"), "Aalert1//");
    }

    /// Syntax-check the injected JavaScript when Node is available.
    #[test]
    fn injected_javascript_parses() {
        if Command::new("node").arg("--version").output().is_err() {
            return;
        }
        for (name, source) in [
            ("fill", FILL_JS),
            ("baseline", BASELINE_JS),
            ("result", RESULT_JS),
        ] {
            assert!(
                source.is_ascii(),
                "{name}: AppleScript reads the file as MacRoman"
            );
            let path = temp_file(&format!("syntax_{name}"), ".js");
            fs::write(&path, source).unwrap();
            let out = Command::new("node")
                .arg("--check")
                .arg(&path)
                .output()
                .unwrap();
            let _ = fs::remove_file(&path);
            assert!(
                out.status.success(),
                "{name} does not parse:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    #[test]
    fn strips_url_and_test_blocks() {
        let code = "// URL: https://codeforces.com/contest/1/problem/A\n#include <bits/stdc++.h>\n/* === TEST CASES ===\n1\n=== END TEST CASES === */\nint main(){}";
        let clean = strip_metadata(code);
        assert!(!clean.contains("URL:"));
        assert!(!clean.contains("TEST CASES"));
        assert!(clean.contains("#include"));
    }
}
