//! What the start of a command waits for (T-739, GitHub #879). A step that
//! can take long (a session through a relay, a lookup) is named here while
//! it runs; the step of a crate (the last Info event of the kind
//! [`WAIT_KIND`], PodUtils/podnet#887), the plan of the start and the last
//! event of a crate are kept too. The start guard of the binary prints them
//! while the start is slow, and in the line of a start that `--run-for`
//! ended.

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
static STAGE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// The kind of the event of a crate at the start of each step of its
/// start: `pod_cloudflare::TunnelBuilder::start` sends one for the quick
/// tunnel, the discovery of the edge and the registration of each edge leg,
/// with its target (PodUtils/podcrates@T-2343).
pub const WAIT_KIND: &str = "tunnel.wait";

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

/// The step of a crate that starts now (an event of the kind
/// [`WAIT_KIND`]): it replaces the step before it.
pub fn stage(text: &str) {
    *STAGE.lock().unwrap_or_else(|e| e.into_inner()) = Some((cut(text), Instant::now()));
}

/// The text of the step of a crate, for a test.
#[cfg(test)]
pub(crate) fn current_stage() -> Option<String> {
    let stage = STAGE.lock().unwrap_or_else(|e| e.into_inner());
    stage.as_ref().map(|(what, _)| what.clone())
}

/// The longest last event that the words keep, in characters.
const LAST_CHARS: usize = 200;

/// The last event of the start (a line of a crate). A long line is cut to
/// 200 characters.
pub fn note(text: &str) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(cut(text));
}

/// `text` cut to [`LAST_CHARS`] characters.
fn cut(text: &str) -> String {
    let mut kept: String = text.chars().take(LAST_CHARS).collect();
    if kept.len() < text.len() {
        kept.push_str(" ...");
    }
    kept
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
/// step that runs, else the plan with the step of a crate and the last
/// event when they are known.
pub fn describe() -> String {
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let plan = PLAN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let stage = STAGE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|(what, since)| (what.clone(), since.elapsed()));
    describe_of(oldest(), stage, plan, last)
}

fn describe_of(
    step: Option<(String, Duration)>,
    stage: Option<(String, Duration)>,
    plan: Option<String>,
    last: Option<String>,
) -> String {
    let mut out = match (step, plan) {
        (Some((what, time)), _) => return format!("{what} (for {} s)", time.as_secs()),
        (None, Some(plan)) => plan,
        (None, None) => "the end of its start".to_string(),
    };
    let stage_text = stage.as_ref().map(|(what, _)| what.clone());
    if let Some((what, time)) = stage {
        out.push_str(&format!("; the step: {what} (for {} s)", time.as_secs()));
    }
    if let Some(last) = last.filter(|last| Some(last) != stage_text.as_ref()) {
        out.push_str("; the last event: ");
        out.push_str(&last);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words name the oldest step, else the plan, the step of a crate
    /// (T-801, PodUtils/podnet#887) and the last event.
    #[test]
    fn the_words_name_the_step_else_the_plan() {
        let step = Some(("a session to X".to_string(), Duration::from_secs(12)));
        let wait = "the edge leg http2 waits for the registration at X";
        let stage = Some((wait.to_string(), Duration::from_secs(7)));
        let plan = Some("a tunnel".to_string());
        let last = Some("the try 2 is in 2 s".to_string());
        let rows = [
            (
                step.clone(),
                None,
                plan.clone(),
                None,
                "a session to X (for 12 s)",
            ),
            (None, None, plan.clone(), None, "a tunnel"),
            (None, None, None, None, "the end of its start"),
            (
                step.clone(),
                stage.clone(),
                plan.clone(),
                last.clone(),
                "a session to X (for 12 s)",
            ),
            (
                None,
                None,
                plan.clone(),
                last.clone(),
                "a tunnel; the last event: the try 2 is in 2 s",
            ),
            (
                None,
                None,
                None,
                last.clone(),
                "the end of its start; the last event: the try 2 is in 2 s",
            ),
            (
                None,
                stage.clone(),
                plan.clone(),
                Some(wait.to_string()),
                "a tunnel; the step: the edge leg http2 waits for the registration at X (for 7 s)",
            ),
            (
                None,
                stage,
                plan,
                last,
                "a tunnel; the step: the edge leg http2 waits for the registration at X (for 7 s); \
                 the last event: the try 2 is in 2 s",
            ),
        ];
        for (step, stage, plan, last, want) in rows {
            assert_eq!(describe_of(step, stage, plan, last), want);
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
