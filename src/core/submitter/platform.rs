//! Which judge a problem URL belongs to, and the pages a submission visits.

/// A supported judge page, derived from the problem URL.
pub(super) struct Platform {
    pub(super) submit_url: String,
    pub(super) problem_code: String,
    pub(super) ready_selector: &'static str,
}

pub(super) fn detect_platform(url: &str) -> Option<Platform> {
    let (scheme, rest) = url.split_once("://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let origin = format!("{scheme}://{host}");

    if host.ends_with("codeforces.com") {
        // Contest / gym (also inside group URLs): .../contest/<id>/problem/<code>
        for i in 0..segments.len() {
            let is_contest = segments[i] == "contest" || segments[i] == "gym";
            if is_contest
                && segments.get(i + 2) == Some(&"problem")
                && segments.get(i + 3).is_some()
                && segments.get(i + 1).is_some_and(|id| !id.is_empty())
            {
                let prefix = segments[..=i + 1].join("/");
                return Some(Platform {
                    submit_url: format!("{origin}/{prefix}/submit"),
                    problem_code: segments[i + 3].to_string(),
                    ready_selector: "select[name=\"programTypeId\"]",
                });
            }
        }
        // Problemset: /problemset/problem/<id>/<index>
        if let Some(i) = segments.iter().position(|s| *s == "problemset")
            && segments.get(i + 1) == Some(&"problem")
            && let (Some(id), Some(index)) = (segments.get(i + 2), segments.get(i + 3))
        {
            return Some(Platform {
                submit_url: format!("{origin}/problemset/submit"),
                problem_code: format!("{id}{index}"),
                ready_selector: "select[name=\"programTypeId\"]",
            });
        }
        return None;
    }

    None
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
