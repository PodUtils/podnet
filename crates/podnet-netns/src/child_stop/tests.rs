use super::*;

use libc::{SIGHUP, SIGINT, SIGTERM};
use Origin::{Before, Both, Here};

fn child(settled: bool) -> Phase {
    Phase::Child(Child {
        pid: 1,
        pidfd: None,
        settled,
    })
}

/// Each row: a phase, then the stop signals with their origin and their
/// time in ms, and what the relay does at each.
#[test]
fn each_stop_signal_goes_to_the_child_one_time() {
    type Step = (libc::c_int, Origin, u64, Act);
    let runs = || child(true);
    let rows: [(&str, Phase, &[Step]); 8] = [
        (
            "no child: this process ends",
            Phase::Idle,
            &[(SIGTERM, Here, 0, Act::End(SIGTERM))],
        ),
        (
            "the first stop goes, a repeat is the same stop, a later one kills",
            runs(),
            &[
                (SIGTERM, Here, 0, Act::Give(SIGTERM)),
                (SIGTERM, Here, 5, Act::Nothing),
                (SIGTERM, Here, 1500, Act::Kill),
            ],
        ),
        (
            "two signals of one second go in their order",
            runs(),
            &[
                (SIGINT, Here, 0, Act::Give(SIGINT)),
                (SIGTERM, Here, 5, Act::Give(SIGTERM)),
                (SIGINT, Here, 9, Act::Nothing),
            ],
        ),
        (
            "the program has a signal of the terminal",
            runs(),
            &[
                (SIGINT, Both, 0, Act::Nothing),
                (SIGINT, Both, 3000, Act::Nothing),
                (SIGHUP, Both, 3001, Act::Nothing),
                (SIGINT, Here, 3002, Act::Give(SIGINT)),
            ],
        ),
        (
            "a pod that starts holds a stop of each origin",
            Phase::Starting,
            &[
                (SIGINT, Before, 0, Act::Give(SIGINT)),
                (SIGINT, Before, 5, Act::Nothing),
                (SIGTERM, Here, 6, Act::Give(SIGTERM)),
                (SIGTERM, Here, 2000, Act::Kill),
            ],
        ),
        (
            "a signal of the terminal from before the fork goes",
            child(false),
            &[
                (SIGINT, Before, 0, Act::Give(SIGINT)),
                (SIGTERM, Here, 5000, Act::Give(SIGTERM)),
            ],
        ),
        (
            "a stop of a process goes, also after the same one of the terminal",
            child(false),
            &[
                (SIGINT, Before, 0, Act::Give(SIGINT)),
                (SIGINT, Here, 5000, Act::Give(SIGINT)),
            ],
        ),
        (
            "SIGINT, then SIGTERM after a second",
            runs(),
            &[
                (SIGINT, Here, 0, Act::Give(SIGINT)),
                (SIGTERM, Here, 1001, Act::Kill),
            ],
        ),
    ];
    let start = Instant::now();
    for (name, phase, steps) in rows {
        let mut state = State::new();
        state.phase = phase;
        for (signal, origin, ms, want) in steps {
            let now = start + Duration::from_millis(*ms);
            let got = state.on_stop(*signal, *origin, now);
            assert_eq!(got, *want, "{name}: signal {signal} at {ms} ms");
        }
    }
}

/// The grace runs from the first stop that the relay gives. Then the
/// program is killed: a reaper is asked until it ends.
#[test]
fn a_stop_never_waits_without_a_limit() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut state = State::new();
    state.phase = child(true);
    state.kind = First::Reaper;
    state.on_stop(SIGINT, Both, at(0));
    assert_eq!(state.left(at(0)), None, "the program has the stop");
    state.on_stop(SIGTERM, Here, at(0));
    assert_eq!(state.left(at(4000)), Some(GRACE - Duration::from_secs(4)));
    assert_eq!(state.on_time(at(9999)), Act::Nothing);
    assert_eq!(state.on_time(at(10_000)), Act::Kill);
    state.killed = Some(at(10_000));
    assert_eq!(state.on_stop(SIGTERM, Here, at(11_500)), Act::Nothing);
    assert_eq!(state.on_time(at(11_999)), Act::Nothing);
    assert_eq!(state.on_time(at(12_000)), Act::Kill, "it asks again");
    state.kind = First::Program;
    assert_eq!(state.left(at(12_000)), None, "SIGKILL is one time");

    let mut state = State::new();
    state.phase = Phase::Starting;
    state.on_stop(SIGINT, Before, at(0));
    assert_eq!(state.on_time(at(10_000)), Act::Kill, "a start that hangs");
    state.phase = child(true);
    assert_eq!(state.left(at(10_000)), None, "the program has the stop");
}

/// After the end of the child, a repeat of the stop changes nothing, and
/// a later stop ends this process with the code of the program.
#[test]
fn the_code_of_an_ended_child_stays() {
    let exited = 7 << 8;
    let rows = [
        ("a program", First::Program, true, exited, Some(7)),
        ("a program, by a signal", First::Program, true, 9, Some(137)),
        ("a reaper", First::Reaper, true, exited, Some(7)),
        ("a reaper, by a signal", First::Reaper, true, 9, None),
        ("a start that failed", First::Program, false, exited, None),
    ];
    let start = Instant::now();
    for (name, kind, settled, status, want) in rows {
        let mut state = State::new();
        state.phase = child(settled);
        state.kind = kind;
        state.on_stop(SIGTERM, Here, start);
        state.ended(true, status);
        assert_eq!(state.code, want, "{name}");
        assert_eq!(state.left(start + GRACE), None, "{name}");
        let mut stop = |ms| state.on_stop(SIGTERM, Here, start + Duration::from_millis(ms));
        assert_eq!(stop(10), Act::Nothing, "{name}");
        assert_eq!(stop(2000), Act::End(SIGTERM), "{name}");
    }
}

/// A signal of the terminal in the start of a pod: the child has it, so it
/// does not go again, and no other pod starts.
#[test]
fn a_child_that_starts_has_a_signal_of_the_terminal() {
    for phase in [Phase::Starting, child(false)] {
        let mut state = State::new();
        state.phase = phase;
        assert_eq!(state.on_stop(SIGINT, Both, Instant::now()), Act::Nothing);
        assert_eq!(state.first, Some(SIGINT));
    }
}

/// The sender of the signal, and the launch that had a child when it came,
/// give the origin.
#[test]
fn the_message_of_the_handler_gives_the_origin() {
    let int = SIGINT as u8;
    let rows = [
        ("a process", [int, 0], Here),
        ("a process, with a child", [int, 2], Here),
        ("the terminal, before the fork", [int | TERMINAL, 0], Before),
        ("the terminal, with this child", [int | TERMINAL, 2], Both),
        // `auto`: the child of the first backend had it, this one did not.
        (
            "the terminal, with an earlier child",
            [int | TERMINAL, 1],
            Before,
        ),
    ];
    for (name, stop, want) in rows {
        assert_eq!(signal_of(stop), SIGINT, "{name}");
        assert_eq!(origin_of(stop, 2, &Phase::Starting), want, "{name}");
    }
}
