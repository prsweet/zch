//! What the AppleScript's output means: progress lines while it runs, and the
//! judge's verdict at the end.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    PartiallyAccepted,
    Accepted,
    Rejected,
    Failed,
}

/// Judge verdict of the final `submitter::submit` string. Shared by the TUI
/// submission bar and result classification.
///
/// Only a final `RESULT:` is a verdict. Failures mention pretests too
/// ("Wrong answer on pretest 2"), so "pretest" alone means nothing; only
/// "Pretests passed" is the partial (yellow) outcome.
pub fn classify(result: &str) -> Outcome {
    if result.starts_with("REJECTED") {
        return Outcome::Rejected;
    }
    let Some(verdict) = result.strip_prefix("RESULT:") else {
        return Outcome::Failed;
    };
    let verdict = verdict.trim().to_lowercase();
    if verdict.starts_with("pretests passed") {
        Outcome::PartiallyAccepted
    } else if verdict.starts_with("accepted")
        || verdict.starts_with("happy new year")
        || verdict.starts_with("perfect result")
    {
        Outcome::Accepted
    } else {
        Outcome::Rejected
    }
}

/// One AppleScript log line as plain progress text. Glyphs and colours are
/// the UI's business: this only says what is happening.
pub(super) fn status_for_line(line: &str) -> Option<String> {
    if line.starts_with("CAPTCHA") {
        Some("captcha".to_string())
    } else if let Some(rest) = line.strip_prefix("RELOAD: ") {
        Some(rest.trim().to_string())
    } else if let Some(rest) = line.strip_prefix("BLOCKED: ") {
        Some(format!("Codeforces answered {}, retrying", rest.trim()))
    } else if line == "WAIT" {
        Some("waiting for Codeforces".to_string())
    } else if let Some(rest) = line.strip_prefix("WAIT:") {
        Some(rest.trim().to_string())
    } else if line.is_empty() || line.contains("RESULT") || line.contains("REJECTED") {
        None
    } else {
        Some(line.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::{Outcome, classify};

    #[test]
    fn interrupted_submissions_classify_as_failed() {
        assert_eq!(
            classify("INTERRUPTED: Safari tab was closed"),
            Outcome::Failed
        );
        assert_eq!(
            classify("TIMED OUT: the judge did not answer (last state: WAIT)"),
            Outcome::Failed
        );
        assert_eq!(
            classify("BLOCKED: Codeforces answered 403; check the verdict on the site"),
            Outcome::Failed
        );
    }

    #[test]
    fn pretest_failures_are_rejections() {
        assert_eq!(
            classify("RESULT: Wrong answer on pretest 2"),
            Outcome::Rejected
        );
        assert_eq!(
            classify("RESULT: Time limit exceeded on pretest 1"),
            Outcome::Rejected
        );
        assert_eq!(
            classify("RESULT: Pretests passed"),
            Outcome::PartiallyAccepted
        );
        assert_eq!(classify("RESULT: Accepted"), Outcome::Accepted);
        assert_eq!(classify("RESULT: Happy New Year!"), Outcome::Accepted);
        assert_eq!(classify("RESULT: Compilation error"), Outcome::Rejected);
        assert_eq!(
            classify("REJECTED: You have submitted exactly the same code before"),
            Outcome::Rejected
        );
        assert_eq!(
            classify("ERROR: Codeforces offers no language id 70 here"),
            Outcome::Failed
        );
    }
}
