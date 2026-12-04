//! What the start of a command waits for (T-739, GitHub #879). A step that
//! can take long (a session through a relay, a lookup) is named here while
//! it runs; the plan of the start and the last event of a crate are kept
//! too. The start guard of the binary prints them while the start is slow,
//! and in the line of a start that `--run-for` ended.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// One step that runs.
struct Step {
    id: u64,
    what: String,
    since: Instant,
}

static STEPS: Mutex<Vec<Step>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);
static PLAN: Mutex<Option<String>> = Mutex::new(None);
static LAST: Mutex<Option<String>> = Mutex::new(None);

/// A step that runs until its drop.
#[must_use = "the step ends at the drop"]
pub struct Waiting {
    id: u64,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let mut steps = STEPS.lock().unwrap_or_else(|e| e.into_inner());
        steps.retain(|step| step.id != self.id);
    }
}

/// Name a step that runs from now until the drop of the result, for
/// example "a session to 198.41.200.53:7844 through the relay URL".
pub fn waiting_for(what: impl Into<String>) -> Waiting {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let step = Step {
        id,
        what: what.into(),
        since: Instant::now(),
    };
    STEPS.lock().unwrap_or_else(|e| e.into_inner()).push(step);
    Waiting { id }
}

/// The plan of the start: what the whole start waits for.
pub fn plan(what: impl Into<String>) {
    *PLAN.lock().unwrap_or_else(|e| e.into_inner()) = Some(what.into());
}

/// The longest last event that the words keep, in characters.
const LAST_CHARS: usize = 200;

/// The last event of the start (a line of a crate). A long line is cut to
/// [`LAST_CHARS`] characters.
pub fn note(text: &str) {
    let mut kept: String = text.chars().take(LAST_CHARS).collect();
    if kept.len() < text.len() {
        kept.push_str(" ...");
    }
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(kept);
}

/// The oldest step that runs, and its time.
fn oldest() -> Option<(String, Duration)> {
    let steps = STEPS.lock().unwrap_or_else(|e| e.into_inner());
    steps
        .iter()
        .min_by_key(|step| step.since)
        .map(|step| (step.what.clone(), step.since.elapsed()))
}

/// What the start waits for, as words after "it waits for": the oldest
/// step that runs, else the plan with the last event when it is known.
pub fn describe() -> String {
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let plan = PLAN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    describe_of(oldest(), plan, last)
}

fn describe_of(
    step: Option<(String, Duration)>,
    plan: Option<String>,
    last: Option<String>,
) -> String {
    let mut out = match (step, plan) {
        (Some((what, time)), _) => return format!("{what} (for {} s)", time.as_secs()),
        (None, Some(plan)) => plan,
        (None, None) => "the end of its start".to_string(),
    };
    if let Some(last) = last {
        out.push_str("; the last event: ");
        out.push_str(&last);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words name the oldest step, else the plan and the last event.
    #[test]
    fn the_words_name_the_step_else_the_plan() {
        let step = Some(("a session to X".to_string(), Duration::from_secs(12)));
        let plan = Some("a tunnel".to_string());
        let last = Some("the try 2 is in 2 s".to_string());
        let rows = [
            (
                step.clone(),
                plan.clone(),
                None,
                "a session to X (for 12 s)",
            ),
            (None, plan.clone(), None, "a tunnel"),
            (None, None, None, "the end of its start"),
            (
                step,
                plan.clone(),
                last.clone(),
                "a session to X (for 12 s)",
            ),
            (
                None,
                plan,
                last.clone(),
                "a tunnel; the last event: the try 2 is in 2 s",
            ),
            (
                None,
                None,
                last,
                "the end of its start; the last event: the try 2 is in 2 s",
            ),
        ];
        for (step, plan, last, want) in rows {
            assert_eq!(describe_of(step, plan, last), want);
        }
    }

    /// A step ends at its drop.
    #[test]
    fn a_step_ends_at_its_drop() {
        let step = waiting_for("a lookup of T-739");
        assert!(STEPS
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.what == "a lookup of T-739"));
        drop(step);
        assert!(!STEPS
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.what == "a lookup of T-739"));
    }
}
