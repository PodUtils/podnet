//! The line of meeting points that refused the WebSocket upgrade (GitHub
//! #990): each answer once, and the next step.
//!
//! `Failed::Unreachable` of `pod-wormhole` joins the words of each meeting
//! point with "; ", and its source is the failure of the first point. Where
//! each point got the same answer, the line said that answer once for each
//! point and once more for the source. Here the line says it once.

use std::fmt;

use pod_wormhole::Missed;

/// Meeting points that answered the upgrade with an HTTP status: the words
/// of the first, the count of the other points with the same answer, and
/// the words of the points with another failure.
#[derive(Debug)]
pub struct UpgradeRefused {
    /// The words of the first point.
    first: String,
    /// The count of the other points with the same answer.
    same: usize,
    /// The words of each point with another failure.
    others: Vec<String>,
    /// The HTTP status of the answer.
    pub status: u16,
}

impl fmt::Display for UpgradeRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no meeting point could be reached: {}", self.first)?;
        match self.same {
            0 => {}
            1 => f.write_str(" (and 1 more meeting point with the same answer)")?,
            n => write!(f, " (and {n} more meeting points with the same answer)")?,
        }
        for other in &self.others {
            write!(f, "; {other}")?;
        }
        Ok(())
    }
}

impl std::error::Error for UpgradeRefused {}

impl UpgradeRefused {
    /// The next step, as the second line of the error.
    pub fn step(&self) -> String {
        format!(
            "the meeting point answered HTTP {}, not the WebSocket upgrade, and a proxy or a \
             gateway on the way can answer in its place; give a meeting point that the way \
             allows with --mailbox URL, or see each way with podnet doctor",
            self.status
        )
    }
}

/// The answer of a refused upgrade in the chain of `err`: its status and
/// its body.
fn refused_upgrade(err: &(dyn std::error::Error + 'static)) -> Option<(u16, String)> {
    let mut next = Some(err);
    while let Some(e) = next {
        if let Some(pod_ws::ConnectError::Refused { status, body, .. }) =
            e.downcast_ref::<pod_ws::ConnectError>()
        {
            return Some((*status, body.clone()));
        }
        next = e.source();
    }
    None
}

/// The line of `missed` when its first point refused the upgrade, else
/// `None`. The words of each point are the parts of the text of `missed`,
/// one for each failure; with another count, the text stays as it is.
pub fn upgrade_refused(missed: &Missed) -> Option<UpgradeRefused> {
    let causes = missed.causes();
    let words: Vec<&str> = missed.split("; ").collect();
    if causes.is_empty() || words.len() != causes.len() {
        return None;
    }
    let answers: Vec<_> = causes.iter().map(|c| refused_upgrade(&**c)).collect();
    let first = answers[0].clone()?;
    let mut same = 0;
    let mut others = Vec::new();
    for (answer, text) in answers.iter().zip(&words).skip(1) {
        match answer.as_ref() == Some(&first) {
            true => same += 1,
            false => others.push(text.to_string()),
        }
    }
    Some(UpgradeRefused {
        first: words[0].to_string(),
        same,
        others,
        status: first.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pod_wormhole::Failed;

    fn point(url: &str, status: u16, body: &str) -> Missed {
        let refused = pod_ws::ConnectError::Refused {
            status,
            body: body.into(),
            relay: false,
        };
        let words = match body {
            "" => format!("{url} refused the upgrade: HTTP {status}"),
            body => format!("{url} refused the upgrade: HTTP {status}: {body}"),
        };
        Missed::caused(words, refused)
    }

    // GitHub #990 (T-832): the answer is said once, with the count of the
    // other points that got it, and one step line. A point with another
    // answer keeps its words.
    #[test]
    fn transfer_upgrade_refusal_is_said_once_with_a_step() {
        let a = |n| format!("wss://m{n}.example/v1");
        let lab = "pod-lab stand-in";
        let first = format!("{} refused the upgrade: HTTP 200: {lab}", a(1));
        for (points, tail) in [
            (vec![point(&a(1), 200, lab)], String::new()),
            (
                vec![point(&a(1), 200, lab), point(&a(2), 200, lab)],
                " (and 1 more meeting point with the same answer)".to_string(),
            ),
            (
                vec![
                    point(&a(1), 200, lab),
                    point(&a(2), 200, lab),
                    point(&a(3), 200, lab),
                ],
                " (and 2 more meeting points with the same answer)".to_string(),
            ),
            (
                vec![point(&a(1), 200, lab), point(&a(2), 403, "")],
                format!("; {} refused the upgrade: HTTP 403", a(2)),
            ),
        ] {
            let failed = super::super::failed(Failed::Unreachable(Missed::join(points)));
            assert_eq!(crate::exit::code_of(&failed), crate::exit::UNAVAILABLE);
            let line = crate::report::error_line(&failed);
            let lines: Vec<&str> = line.lines().collect();
            assert_eq!(lines.len(), 2, "{line}");
            assert_eq!(
                lines[0],
                format!("podnet: no meeting point could be reached: {first}{tail}")
            );
            assert_eq!(lines[0].matches(lab).count(), 1, "{line}");
            assert!(lines[1].starts_with("podnet: the meeting point answered HTTP 200"));
            assert!(lines[1].contains("--mailbox URL"), "{line}");
        }
        // A failure that is no refused upgrade keeps the words of the crate.
        let dns = Missed::new("wss://m1.example/v1: no address");
        assert!(upgrade_refused(&dns).is_none());
    }
}
