//! The JavaScript injected into the Codeforces tab, with its placeholders filled.
//!
//! The `.js` files must stay pure ASCII: AppleScript reads them as MacRoman.

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};

use super::platform::{Platform, tracking};

/// Fills in the submit form and presses submit.
const FILL_JS: &str = include_str!("fill.js");

/// Run on the submit page before submitting: the newest submission id on the
/// results page and the problem name from the submit dropdown (`<id>|<name>`).
/// Anything above `<id>` afterwards is a new submission; `EMPTY` means the
/// results table loaded cleanly with no rows yet, and `0` means it could not
/// be read reliably.
const BASELINE_JS: &str = include_str!("baseline.js");

/// One verdict poll, answered as `<submission id>|<state>`. The AppleScript
/// prepends `ZCH_ID` (the id once known), `ZCH_BASE` (the baseline) and
/// `ZCH_NAME` (the problem name from the submit page, when available).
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
    pub(super) fn new(platform: &Platform, code: &str, language_id: &str, file_stem: &str) -> Self {
        let lang_id = js_literal_safe(language_id);
        let problem_code = js_literal_safe(&platform.problem_code.to_uppercase());
        let problem_name = problem_name_from_stem(file_stem, &problem_code);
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
            baseline: BASELINE_JS
                .replace("__RESULTS_PATH__", &results_path)
                .replace("__PROBLEM_CODE__", &problem_code),
            result: RESULT_JS
                .replace("__RESULTS_PATH__", &results_path)
                .replace("__PROBLEM_CODE__", &problem_code)
                .replace("__PROBLEM_NAME__", &problem_name),
        }
    }
}

/// Derive a normalized ASCII problem title from a zch filename stem like
/// `E__No_Trace` (used as a fallback when the submit page has no dropdown,
/// such as `/problemset/submit`). Arbitrary filenames return `""`.
fn problem_name_from_stem(stem: &str, problem_code: &str) -> String {
    let index = problem_code.trim_start_matches(|c: char| c.is_ascii_digit());
    let upper_stem = stem.to_ascii_uppercase();
    let rest = [problem_code, index]
        .into_iter()
        .filter(|prefix| !prefix.is_empty())
        .find_map(|prefix| {
            let marker = format!("{prefix}__");
            upper_stem
                .starts_with(&marker)
                .then(|| &stem[marker.len()..])
        });
    let Some(rest) = rest else {
        return String::new();
    };
    normalize_ascii_words(rest)
}

fn normalize_ascii_words(text: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim_end().to_string()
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

    use super::{
        BASELINE_JS, FILL_JS, RESULT_JS, Scripts, js_literal_safe, problem_name_from_stem,
        strip_metadata,
    };
    use crate::core::submitter::{applescript::temp_file, platform::detect_platform};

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

    #[test]
    fn derives_fallback_problem_name_only_from_matching_stem() {
        assert_eq!(problem_name_from_stem("E__No_Trace", "E"), "no trace");
        assert_eq!(problem_name_from_stem("E__No_Trace", "2266E"), "no trace");
        assert_eq!(
            problem_name_from_stem("2266E__No_Trace", "2266E"),
            "no trace"
        );
        assert_eq!(
            problem_name_from_stem("E1__No_Trace__Easy_Version_", "E1"),
            "no trace easy version"
        );
        assert_eq!(problem_name_from_stem("Easy_Problem", "E"), "");
        assert_eq!(problem_name_from_stem("solution", "E"), "");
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

    /// Run fill.js on a small fake page in Node and read the textarea back.
    #[test]
    fn submitted_source_keeps_non_ascii_text() {
        if Command::new("node").arg("--version").output().is_err() {
            return;
        }
        let source = "// नमस्ते दुनिया → 🎉 é\nint main() { puts(\"हिन्दी → 🚀\"); }";
        let fill = Scripts::new(
            &detect_platform("https://codeforces.com/contest/2266/problem/E").unwrap(),
            source,
            "89",
            "E__No_Trace",
        )
        .fill;
        assert!(fill.is_ascii(), "AppleScript reads the file as MacRoman");

        let harness = r#"
const assert = require('assert');
const vm = require('vm');
const fs = require('fs');

const fillJS = fs.readFileSync(process.argv[2], 'utf8');
const source = fs.readFileSync(process.argv[3], 'utf8');

const textarea = { value: '' };
const form = {};
const answer = vm.runInNewContext(fillJS, {
    atob,
    TextDecoder,
    setTimeout: function() {},
    document: {
        getElementById(id) {
            return { sourceCodeTextarea: textarea, submitForm: form }[id] || null;
        },
        querySelector() { return null; },
    },
});
assert.strictEqual(answer, 'SUBMITTED');
assert.strictEqual(textarea.value, source);
"#;

        let fill_path = temp_file("fill_text", ".js");
        let source_path = temp_file("fill_source", ".txt");
        let harness_path = temp_file("fill_harness", ".js");
        fs::write(&fill_path, fill).unwrap();
        fs::write(&source_path, source).unwrap();
        fs::write(&harness_path, harness).unwrap();

        let out = Command::new("node")
            .arg(&harness_path)
            .arg(&fill_path)
            .arg(&source_path)
            .output()
            .unwrap();

        let _ = fs::remove_file(&fill_path);
        let _ = fs::remove_file(&source_path);
        let _ = fs::remove_file(&harness_path);

        assert!(
            out.status.success(),
            "Node script test failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Exercise result.js and baseline.js against small fake pages in Node.
    #[test]
    fn result_and_baseline_scripts_behave_on_fake_pages() {
        if Command::new("node").arg("--version").output().is_err() {
            return;
        }
        let contest_scripts = Scripts::new(
            &detect_platform("https://codeforces.com/contest/2266/problem/E").unwrap(),
            "",
            "89",
            "E__No_Trace",
        );
        let problemset_scripts = Scripts::new(
            &detect_platform("https://codeforces.com/problemset/problem/2266/E").unwrap(),
            "",
            "89",
            "E__No_Trace",
        );

        let harness = r#"
const assert = require('assert');
const vm = require('vm');
const fs = require('fs');

const contestResultJS = fs.readFileSync(process.argv[2], 'utf8');
const problemsetResultJS = fs.readFileSync(process.argv[3], 'utf8');
const baselineJS = fs.readFileSync(process.argv[4], 'utf8');

function matchesPart(el, part) {
    let rest = part;
    const tagMatch = rest.match(/^[A-Za-z][A-Za-z0-9]*/);
    if (tagMatch) {
        if ((el.tag || '').toLowerCase() !== tagMatch[0].toLowerCase()) return false;
        rest = rest.slice(tagMatch[0].length);
    }
    const idRe = /#([A-Za-z0-9_-]+)/g;
    let m;
    while ((m = idRe.exec(rest)) !== null) {
        if ((el.attrs && el.attrs.id) !== m[1]) return false;
    }
    rest = rest.replace(idRe, '');
    const attrRe = /\[([A-Za-z0-9_-]+)(?:(\*?=)"([^"]*)")?\]/g;
    while ((m = attrRe.exec(rest)) !== null) {
        const val = el.getAttribute(m[1]);
        if (m[2] === undefined) {
            if (val === null) return false;
        } else if (m[2] === '=') {
            if (val !== m[3]) return false;
        } else if (m[2] === '*=') {
            if (val === null || val.indexOf(m[3]) === -1) return false;
        }
    }
    rest = rest.replace(attrRe, '');
    const clsRe = /\.([A-Za-z0-9_-]+)/g;
    const classes = ((el.attrs && el.attrs.class) || '').split(/\s+/).filter(Boolean);
    while ((m = clsRe.exec(rest)) !== null) {
        if (classes.indexOf(m[1]) === -1) return false;
    }
    return true;
}

function makeEl(spec) {
    const attrs = Object.assign({}, spec.attrs || {});
    const el = {
        tag: spec.tag || 'div',
        attrs,
        hidden: !!spec.hidden,
        style: spec.style || {},
        innerHTML: spec.innerHTML !== undefined ? spec.innerHTML : '',
        value: spec.value !== undefined ? spec.value : (attrs.value || ''),
        text: spec.text,
        textContent: spec.textContent !== undefined ? spec.textContent : (spec.text || ''),
        options: spec.options ? spec.options.map(o => ({ value: o.value, text: o.text, textContent: o.text })) : undefined,
        children: (spec.children || []).map(makeEl),
        getAttribute(name) {
            return Object.prototype.hasOwnProperty.call(attrs, name) ? String(attrs[name]) : null;
        },
        querySelectorAll(sel) {
            return queryAll(el, sel, false);
        },
        querySelector(sel) {
            return queryAll(el, sel, false)[0] || null;
        },
    };
    return el;
}

function queryAll(root, selector, includeRoot) {
    const groups = selector.split(',').map(s => s.trim()).filter(Boolean);
    const out = [];
    const seen = new Set();
    function walk(node, ancestors) {
        for (const group of groups) {
            const parts = group.split(/\s+/).filter(Boolean);
            if (matchesPart(node, parts[parts.length - 1])) {
                let idx = parts.length - 2;
                let a = ancestors.length - 1;
                while (idx >= 0 && a >= 0) {
                    if (matchesPart(ancestors[a], parts[idx])) idx--;
                    a--;
                }
                if (idx < 0 && !seen.has(node)) {
                    seen.add(node);
                    out.push(node);
                }
            }
        }
        const nextAnc = ancestors.concat([node]);
        for (const child of node.children || []) walk(child, nextAnc);
    }
    if (includeRoot) {
        walk(root, []);
    } else {
        for (const child of root.children || []) walk(child, [root]);
    }
    return out;
}

function makeDoc(spec) {
    const body = makeEl({
        tag: 'body',
        textContent: spec.bodyText || '',
        children: spec.nodes || [],
    });
    return {
        title: spec.title || '',
        location: { href: spec.href || 'https://codeforces.com/contest/2266/my' },
        body,
        querySelectorAll(sel) { return body.querySelectorAll(sel); },
        querySelector(sel) { return body.querySelector(sel); },
    };
}

function runScript(js, opts) {
    const page = makeDoc(opts.page || {});
    const fetched = makeDoc(opts.results || {});
    const ctx = {
        document: page,
        ZCH_ID: opts.id || '',
        ZCH_BASE: opts.base !== undefined ? opts.base : '100',
        ZCH_NAME: opts.name !== undefined ? opts.name : '',
        XMLHttpRequest: function() {
            this.status = opts.status !== undefined ? opts.status : 200;
            this.responseText = 'mock';
            this.open = function() {};
            this.send = function() {};
        },
        DOMParser: function() {
            this.parseFromString = function() { return fetched; };
        },
    };
    return vm.runInNewContext(js, ctx);
}

function row(id, href, linkText, verdict, waiting) {
    const children = [];
    if (href !== null) {
        children.push({ tag: 'a', attrs: { href }, textContent: linkText });
    }
    children.push({
        tag: 'td',
        attrs: { class: 'status-verdict-cell', waiting: waiting ? 'true' : 'false' },
        textContent: verdict,
    });
    return { tag: 'tr', attrs: { 'data-submission-id': String(id) }, children };
}

// 1. A new row is recognised and its verdict returned.
assert.strictEqual(
    runScript(contestResultJS, {
        base: '100',
        name: 'no trace',
        results: { nodes: [
            row(101, '/contest/2266/problem/E', 'E - No Trace', 'Accepted', false),
            row(100, '/contest/2266/problem/E', 'E - No Trace', 'Wrong answer on test 1', false),
        ] },
    }),
    '101|RESULT: Accepted'
);

// 2. Only old rows: keep waiting for submission.
assert.strictEqual(
    runScript(contestResultJS, {
        base: '100',
        name: 'no trace',
        results: { nodes: [
            row(100, '/contest/2266/problem/E', 'E - No Trace', 'Accepted', false),
            row(99, '/contest/2266/problem/E', 'E - No Trace', 'Wrong answer on test 2', false),
        ] },
    }),
    '|RELOAD: Waiting for submission'
);

// 3. Unreadable baseline ('0') must never take an old submission as the new one.
assert.strictEqual(
    runScript(contestResultJS, {
        base: '0',
        name: 'no trace',
        results: { nodes: [
            row(100, '/contest/2266/problem/E', 'E - No Trace', 'Accepted', false),
        ] },
    }),
    '|RELOAD: Waiting for submission'
);

// 4. Verified empty baseline ('EMPTY') accepts the first submission row.
assert.strictEqual(
    runScript(contestResultJS, {
        base: 'EMPTY',
        name: 'no trace',
        results: { nodes: [
            row(101, '/contest/2266/problem/E', 'E - No Trace', 'Accepted', false),
        ] },
    }),
    '101|RESULT: Accepted'
);

// 5. Twin problem listed under paired division code (contest and problemset).
assert.strictEqual(
    runScript(contestResultJS, {
        base: '100',
        name: 'no trace',
        results: { nodes: [
            row(101, '/contest/2265/problem/C', 'C - No Trace', 'Pretests passed', false),
        ] },
    }),
    '101|RESULT: Pretests passed'
);
assert.strictEqual(
    runScript(problemsetResultJS, {
        base: '100',
        results: { nodes: [
            row(101, '/problemset/problem/2265/C', '2265C - No Trace', 'Accepted', false),
        ] },
    }),
    '101|RESULT: Accepted'
);

// 6. Parallel submissions: ignore other problems, unlinked rows, and ambiguous twins.
assert.strictEqual(
    runScript(contestResultJS, {
        base: '100',
        name: 'no trace',
        results: { nodes: [
            row(102, '/contest/2266/problem/A', 'A - Watermelon', 'Accepted', false),
            row(101, null, '', 'Accepted', false),
        ] },
    }),
    '|RELOAD: Waiting for submission'
);
assert.strictEqual(
    runScript(contestResultJS, {
        base: '100',
        name: 'no trace',
        results: { nodes: [
            row(102, '/contest/2267/problem/D', 'D - No Trace', 'Accepted', false),
            row(101, '/contest/2265/problem/C', 'C - No Trace', 'Wrong answer on test 1', false),
        ] },
    }),
    '|RELOAD: Waiting for submission'
);
assert.strictEqual(
    runScript(contestResultJS, {
        base: '100',
        name: 'no trace',
        results: { nodes: [
            row(102, '/contest/2266/problem/E', 'E - No Trace', 'Accepted', false),
            row(101, '/contest/2265/problem/C', 'C - No Trace', 'Wrong answer on test 1', false),
        ] },
    }),
    '102|RESULT: Accepted'
);
assert.strictEqual(
    runScript(contestResultJS, {
        base: '100',
        name: 'no trace',
        results: { nodes: [
            row(101, '/contest/2265/problem/E', 'E - Different Problem', 'Accepted', false),
        ] },
    }),
    '|RELOAD: Waiting for submission'
);
assert.strictEqual(
    runScript(contestResultJS, {
        id: '101',
        base: '100',
        name: 'no trace',
        results: { nodes: [
            row(102, '/contest/2266/problem/E', 'E - No Trace', 'Accepted', false),
            row(101, '/contest/2266/problem/E', 'E - No Trace', 'Running on test 3', true),
        ] },
    }),
    '101|RELOAD: Running on test 3'
);

// 7. Errors on the submit page (including visible alert-danger and captcha errors).
assert.strictEqual(
    runScript(contestResultJS, {
        page: {
            href: 'https://codeforces.com/contest/2266/submit',
            nodes: [{ tag: 'span', attrs: { class: 'error for__source' }, textContent: 'You have submitted exactly the same code before' }],
        },
    }),
    '|REJECTED: You have submitted exactly the same code before'
);
assert.strictEqual(
    runScript(contestResultJS, {
        page: {
            href: 'https://codeforces.com/contest/2266/submit',
            nodes: [{ tag: 'div', attrs: { class: 'alert-danger' }, textContent: 'Virtual contest has ended' }],
        },
    }),
    '|REJECTED: Virtual contest has ended'
);
assert.strictEqual(
    runScript(contestResultJS, {
        page: {
            href: 'https://codeforces.com/contest/2266/submit',
            nodes: [{ tag: 'span', attrs: { class: 'error for__source' }, textContent: 'Please solve the captcha' }],
        },
    }),
    '|CAPTCHA'
);

// 8. CAPTCHAs on the submit page (unsolved vs solved Turnstile, Cloudflare title).
assert.strictEqual(
    runScript(contestResultJS, {
        page: {
            href: 'https://codeforces.com/contest/2266/submit',
            nodes: [{ tag: 'div', attrs: { class: 'cf-turnstile' }, innerHTML: '<div>widget</div>' }],
        },
    }),
    '|CAPTCHA'
);
assert.strictEqual(
    runScript(contestResultJS, {
        page: {
            href: 'https://codeforces.com/contest/2266/submit',
            nodes: [
                { tag: 'div', attrs: { class: 'cf-turnstile' }, innerHTML: '<div>widget</div>' },
                { tag: 'input', attrs: { name: 'cf-turnstile-response', value: '0.solved' } },
            ],
        },
    }),
    '|WAIT'
);
assert.strictEqual(
    runScript(contestResultJS, {
        page: {
            title: 'Just a moment...',
            href: 'https://codeforces.com/contest/2266/submit',
        },
    }),
    '|CAPTCHA'
);

// 9. baseline.js distinguishes rows, verified empty table, and unreadable responses.
const submitPage = {
    href: 'https://codeforces.com/contest/2266/submit',
    nodes: [{
        tag: 'select',
        attrs: { name: 'submittedProblemIndex' },
        options: [{ value: 'E', text: 'E - No Trace' }],
    }],
};
assert.strictEqual(
    runScript(baselineJS, {
        page: submitPage,
        results: { nodes: [row(100, '/contest/2266/problem/E', 'E - No Trace', 'Accepted', false)] },
    }),
    '100|no trace'
);
assert.strictEqual(
    runScript(baselineJS, {
        page: submitPage,
        results: { nodes: [{ tag: 'table', attrs: { class: 'status-frame-datatable' } }] },
    }),
    'EMPTY|no trace'
);
assert.strictEqual(
    runScript(baselineJS, {
        page: submitPage,
        status: 503,
        results: {},
    }),
    '0|no trace'
);
assert.strictEqual(
    runScript(baselineJS, {
        page: submitPage,
        results: { title: 'Just a moment...' },
    }),
    '0|no trace'
);
"#;

        let contest_path = temp_file("result_contest", ".js");
        let problemset_path = temp_file("result_problemset", ".js");
        let baseline_path = temp_file("baseline_contest", ".js");
        let harness_path = temp_file("result_harness", ".js");
        fs::write(&contest_path, contest_scripts.result).unwrap();
        fs::write(&problemset_path, problemset_scripts.result).unwrap();
        fs::write(&baseline_path, contest_scripts.baseline).unwrap();
        fs::write(&harness_path, harness).unwrap();

        let out = Command::new("node")
            .arg(&harness_path)
            .arg(&contest_path)
            .arg(&problemset_path)
            .arg(&baseline_path)
            .output()
            .unwrap();

        let _ = fs::remove_file(&contest_path);
        let _ = fs::remove_file(&problemset_path);
        let _ = fs::remove_file(&baseline_path);
        let _ = fs::remove_file(&harness_path);

        assert!(
            out.status.success(),
            "Node script tests failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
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
