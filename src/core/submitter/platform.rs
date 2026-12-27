//! Which judge a problem URL belongs to, and the pages a submission visits.

/// A supported judge page, derived from the problem URL.
pub(super) struct Platform {
    pub(super) submit_url: String,
    pub(super) problem_code: String,
    pub(super) ready_selector: &'static str,
}

/// The judge page for `url`, or `None` unless it is a problem on Codeforces. A
/// link can come from somebody else, and its parts end up in scripts.
pub(super) fn detect_platform(url: &str) -> Option<Platform> {
    let url = url.split(['?', '#']).next()?;
    let (scheme, rest) = url.split_once("://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let scheme = scheme.to_ascii_lowercase();
    let host = host.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") || !is_codeforces(&host) {
        return None;
    }
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let origin = format!("{scheme}://{host}");

    // Contest / gym (also inside group URLs): .../contest/<id>/problem/<code>
    for i in 0..segments.len() {
        let is_contest = segments[i] == "contest" || segments[i] == "gym";
        if is_contest
            && segments.get(i + 2) == Some(&"problem")
            && let Some(code) = segments.get(i + 3)
        {
            let prefix = &segments[..=i + 1];
            if !prefix.iter().chain([code]).all(|part| is_plain(part)) {
                return None;
            }
            return Some(Platform {
                submit_url: format!("{origin}/{}/submit", prefix.join("/")),
                problem_code: code.to_string(),
                ready_selector: "select[name=\"programTypeId\"]",
            });
        }
    }
    // Problemset: /problemset/problem/<id>/<index>
    if let Some(i) = segments.iter().position(|s| *s == "problemset")
        && segments.get(i + 1) == Some(&"problem")
        && let (Some(id), Some(index)) = (segments.get(i + 2), segments.get(i + 3))
        && is_plain(id)
        && is_plain(index)
    {
        return Some(Platform {
            submit_url: format!("{origin}/problemset/submit"),
            problem_code: format!("{id}{index}"),
            ready_selector: "select[name=\"programTypeId\"]",
        });
    }
    None
}

/// `codeforces.com` or a subdomain of it, in lower case. Only letters, digits,
/// dots and hyphens, so there is no user info and no port.
fn is_codeforces(host: &str) -> bool {
    let is_label = |label: &str| {
        !label.is_empty() && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    host == "codeforces.com"
        || host
            .strip_suffix(".codeforces.com")
            .is_some_and(|sub| sub.split('.').all(is_label))
}

/// Whether a part of the path is safe to paste into a URL and a script.
fn is_plain(part: &str) -> bool {
    part.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
}

/// Where Safari should report verdicts for a submission, plus the URL pieces
/// used to open and detect the results page. Safari's scripting dictionary
/// exposes no tab `id`, so the tab is tagged with a unique URL fragment and
/// `window.name` instead of falling back to other tabs of the contest.
pub(super) fn tracking(submit_url: &str) -> (String, String, &'static str) {
    let prefix = submit_url
        .strip_suffix("submit")
        .unwrap_or(submit_url)
        .to_string();
    if submit_url.ends_with("/problemset/submit") {
        (prefix.clone(), format!("{prefix}status?my=on"), "/status")
    } else {
        (prefix.clone(), format!("{prefix}my"), "/my")
    }
}

/// Hostname of a judge URL (e.g. `codeforces.com`), used to restrict
/// `window.name` reads to tabs on that judge.
pub(super) fn host(submit_url: &str) -> &str {
    submit_url
        .split_once("://")
        .map(|(_, rest)| rest.split('/').next().unwrap_or(rest))
        .unwrap_or("codeforces.com")
}

#[cfg(test)]
mod tests {
    use super::{detect_platform, tracking};

    #[test]
    fn detects_codeforces_contest() {
        let p = detect_platform("https://codeforces.com/contest/2266/problem/E").unwrap();
        assert_eq!(p.submit_url, "https://codeforces.com/contest/2266/submit");
        assert_eq!(p.problem_code, "E");
    }

    #[test]
    fn detects_codeforces_group_contest() {
        let p = detect_platform("https://codeforces.com/group/xyz/contest/123/problem/A1").unwrap();
        assert_eq!(
            p.submit_url,
            "https://codeforces.com/group/xyz/contest/123/submit"
        );
        assert_eq!(p.problem_code, "A1");
    }

    #[test]
    fn detects_codeforces_problemset() {
        let p = detect_platform("https://codeforces.com/problemset/problem/2266/E").unwrap();
        assert_eq!(p.submit_url, "https://codeforces.com/problemset/submit");
        assert_eq!(p.problem_code, "2266E");
    }

    #[test]
    fn rejects_unsupported_platforms() {
        assert!(detect_platform("https://example.com/problem/1").is_none());
        assert!(detect_platform("https://atcoder.jp/contests/abc452/tasks/abc452_c").is_none());
    }

    #[test]
    fn only_codeforces_links_are_accepted() {
        for (url, submit_url, code) in [
            (
                "https://codeforces.com/contest/2266/problem/E",
                "https://codeforces.com/contest/2266/submit",
                "E",
            ),
            (
                "http://codeforces.com/gym/104/problem/B2",
                "http://codeforces.com/gym/104/submit",
                "B2",
            ),
            (
                "https://codeforces.com/group/x-Y_z/contest/123/problem/A",
                "https://codeforces.com/group/x-Y_z/contest/123/submit",
                "A",
            ),
            (
                "https://codeforces.com/problemset/problem/2266/E",
                "https://codeforces.com/problemset/submit",
                "2266E",
            ),
            (
                "https://m1.codeforces.com/contest/1/problem/A",
                "https://m1.codeforces.com/contest/1/submit",
                "A",
            ),
            (
                "HTTPS://CodeForces.com/contest/1/problem/A",
                "https://codeforces.com/contest/1/submit",
                "A",
            ),
            (
                "https://codeforces.com/contest/1/problem/A?locale=en",
                "https://codeforces.com/contest/1/submit",
                "A",
            ),
            (
                "https://codeforces.com/contest/1/problem/A#\"x",
                "https://codeforces.com/contest/1/submit",
                "A",
            ),
        ] {
            let p = detect_platform(url).unwrap_or_else(|| panic!("refused {url}"));
            assert_eq!(p.submit_url, submit_url);
            assert_eq!(p.problem_code, code);
        }

        for host in [
            "evilcodeforces.com",
            "codeforces.com.evil.com",
            "evil.com?.codeforces.com",
            "evil.com#.codeforces.com",
            "user@codeforces.com",
            "user:pw@codeforces.com",
            "evil.com@codeforces.com",
            "codeforces.com:8080",
            ".codeforces.com",
            "a..codeforces.com",
            "a\".codeforces.com",
            "a\\.codeforces.com",
            "a\n.codeforces.com",
            "codeforces.com\n",
            "é.codeforces.com",
            "",
        ] {
            let url = format!("https://{host}/contest/1/problem/A");
            assert!(detect_platform(&url).is_none(), "{url:?}");
        }

        for scheme in ["ftp", "file", "javascript", "x\"https", ""] {
            let url = format!("{scheme}://codeforces.com/contest/1/problem/A");
            assert!(detect_platform(&url).is_none(), "{url:?}");
        }

        for bad in ["\"", "\\", "\n", " ", "é", "%22"] {
            for path in [
                format!("contest/1{bad}/problem/A"),
                format!("contest/1/problem/A{bad}"),
                format!("gym/1{bad}/problem/A"),
                format!("group/x{bad}/contest/1/problem/A"),
                format!("problemset/problem/1{bad}/A"),
                format!("problemset/problem/1/A{bad}"),
            ] {
                let url = format!("https://codeforces.com/{path}");
                assert!(detect_platform(&url).is_none(), "{url:?}");
            }
        }
    }

    #[test]
    fn derives_tracking_urls() {
        let (prefix, results, mark) = tracking("https://codeforces.com/contest/2266/submit");
        assert_eq!(prefix, "https://codeforces.com/contest/2266/");
        assert_eq!(results, "https://codeforces.com/contest/2266/my");
        assert_eq!(mark, "/my");

        let (prefix, results, mark) = tracking("https://codeforces.com/problemset/submit");
        assert_eq!(prefix, "https://codeforces.com/problemset/");
        assert_eq!(results, "https://codeforces.com/problemset/status?my=on");
        assert_eq!(mark, "/status");
    }
}
