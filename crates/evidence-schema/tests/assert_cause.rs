// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws for `assert_cause!`.
//!
//! The macro exists for exactly one reason: when an assertion on a typed cause
//! fails, the operands must reach the reader. So the laws here are about the
//! *panic message*, not about whether the macro accepts the right values —
//! `assert!(matches!(..))` already accepts the right values, and that is
//! precisely why it was not good enough.
//!
//! Each law is negative-controlled by construction: it asserts on the message
//! produced by a real failing match, so a macro arm that dropped the observed
//! value would fail these tests rather than quietly pass them.
//!
//! Negative control after degrading arm 4 (the no-message
//! binding arm every plain form delegates to) to print only the pattern:
//! **4 red, 5 green**. The four that went red are exactly the four that read the
//! observation:
//!
//! - `a_failed_assertion_reports_every_operand_of_the_observed_cause`
//! - `a_failed_disjunction_still_names_the_cause_that_fired`
//! - `an_operand_free_cause_is_still_assertable_and_reports_only_its_name`
//! - `an_unexpected_success_reports_what_succeeded`
//!
//! An earlier record said "three red, five green". That was true of an
//! eight-test file and went stale when a ninth test was added without re-running
//! the control — which is why the tests are now named rather than counted.

use evidence_schema::assert_cause;
use std::sync::Mutex;

/// Serializes panic-hook manipulation.
///
/// `set_hook`/`take_hook` are process-global and cargo runs these tests on many
/// threads. Two unsynchronized `message_from` calls can interleave so that one
/// thread's silencing hook is installed permanently and a later real failure is
/// swallowed: libtest then reports `FAILED` with an empty output block. That is
/// a failure arriving as nothing — the exact defect this crate exists to retire —
/// inside the harness that proves the macro does not do it.
///
/// Not poisoning-aware on purpose: a panic inside the critical section is the
/// normal case here, so a poisoned lock must not turn every later law into a
/// second failure.
static HOOK: Mutex<()> = Mutex::new(());

/// Run a failing `assert_cause!` and return the panic message it produced.
fn message_from(failing: impl FnOnce() + std::panic::UnwindSafe) -> String {
    #[expect(
        clippy::panic,
        reason = "a harness that cannot abort cannot prove the macro aborts"
    )]
    fn unreachable_payload() -> ! {
        panic!("panic payload was neither String nor &str");
    }

    let _guard = HOOK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(failing);
    std::panic::set_hook(previous);
    let Err(payload) = outcome else {
        #[expect(
            clippy::panic,
            reason = "a law whose subject accepted the value has not been stated"
        )]
        fn accepted() -> ! {
            panic!("the assertion must panic, but it accepted the value");
        }
        accepted();
    };
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_owned();
    }
    unreachable_payload();
}

#[derive(Debug, PartialEq)]
struct Overrun {
    candidate: u32,
    frozen: u32,
    excess: u32,
}

#[derive(Debug, PartialEq)]
enum Cause {
    Overrun(Overrun),
    NotFound { id: u32 },
    Bare,
}

const OVERRUN: Cause = Cause::Overrun(Overrun {
    candidate: 0b1111,
    frozen: 0b0011,
    excess: 0b1100,
});

/// THE law. Everything else in this file is secondary.
#[test]
fn a_failed_assertion_reports_every_operand_of_the_observed_cause() {
    let message = message_from(|| {
        let result: Result<(), Cause> = Err(OVERRUN);
        assert_cause!(result, Err(Cause::Bare));
    });

    // The operands, which `assert!(matches!(..))` replaces with the word `false`.
    for operand in ["candidate", "15", "frozen", "3", "excess", "12"] {
        assert!(
            message.contains(operand),
            "the observed cause must reach the reader, but {operand:?} is missing \
             from:\n{message}"
        );
    }
}

#[test]
fn a_failed_assertion_reports_the_expectation_as_written() {
    let message = message_from(|| {
        let result: Result<(), Cause> = Err(OVERRUN);
        assert_cause!(result, Err(Cause::NotFound { .. }));
    });
    assert!(
        message.contains("Err(Cause::NotFound { .. })"),
        "the expected pattern must appear verbatim in:\n{message}"
    );
}

/// A disjunction is the shape that hid a real defect: it passes for either
/// cause, so the message must show which one actually fired.
#[test]
fn a_failed_disjunction_still_names_the_cause_that_fired() {
    let message = message_from(|| {
        let result: Result<(), Cause> = Err(OVERRUN);
        assert_cause!(result, Err(Cause::Bare | Cause::NotFound { .. }));
    });
    assert!(
        message.contains("Overrun"),
        "the cause that fired must be named in:\n{message}"
    );
}

#[test]
fn an_explanation_is_reported_alongside_the_pattern_and_the_observation() {
    let message = message_from(|| {
        let result: Result<(), Cause> = Err(OVERRUN);
        assert_cause!(result, Err(Cause::Bare), "a bare cause carries no operands");
    });
    assert!(
        message.contains("a bare cause carries no operands"),
        "the explanation must survive into:\n{message}"
    );
    assert!(message.contains("Err(Cause::Bare)"), "{message}");
    assert!(message.contains("Overrun"), "{message}");
}

#[test]
fn a_matching_cause_does_not_panic() {
    let result: Result<(), Cause> = Err(Cause::NotFound { id: 7 });
    assert_cause!(result, Err(Cause::NotFound { id: 7 }));
}

/// An operand-free cause is the shape this crate exists to retire, but while one
/// still exists it must remain assertable — and the message can then only report
/// the variant, because there is nothing else to report. That is the cost of the
/// bare variant, made visible.
#[test]
fn an_operand_free_cause_is_still_assertable_and_reports_only_its_name() {
    let result: Result<(), Cause> = Err(Cause::Bare);
    assert_cause!(result, Err(Cause::Bare));

    let message = message_from(|| {
        let observed: Result<(), Cause> = Err(Cause::Bare);
        assert_cause!(observed, Err(Cause::NotFound { .. }));
    });
    assert!(message.contains("Bare"), "{message}");
}

/// The binding form is what lets a test pin the RELATION between operands
/// instead of three literal numbers.
#[test]
fn the_binding_form_returns_the_operands_for_further_assertions() {
    let result: Result<(), Cause> = Err(OVERRUN);
    let overrun = assert_cause!(result, Err(Cause::Overrun(overrun)) => overrun);
    assert_eq!(overrun.excess, overrun.candidate & !overrun.frozen);
    assert_ne!(overrun.excess, 0);
}

#[test]
fn a_guard_that_holds_accepts_and_a_guard_that_fails_reports_both() {
    let satisfied: Result<(), Cause> = Err(Cause::NotFound { id: 7 });
    assert_cause!(satisfied, Err(Cause::NotFound { id }) if id == 7);

    let message = message_from(|| {
        let violated: Result<(), Cause> = Err(Cause::NotFound { id: 7 });
        assert_cause!(violated, Err(Cause::NotFound { id }) if id == 9);
    });
    assert!(message.contains("id == 9"), "{message}");
    assert!(message.contains('7'), "{message}");
}

/// A cause is not always an `Err`: the macro must work on any `Debug` value, so
/// an unexpected `Ok` is as diagnosable as an unexpected variant.
#[test]
fn an_unexpected_success_reports_what_succeeded() {
    let message = message_from(|| {
        let result: Result<u32, Cause> = Ok(4321);
        assert_cause!(result, Err(Cause::Bare));
    });
    assert!(message.contains("Ok"), "{message}");
    assert!(message.contains("4321"), "{message}");
}

/// The law: the observation is pretty-printed, not compacted.
///
/// Every other law here uses `contains`, and `format!("{cause:?}")` contains the
/// same operand substrings as `{:#?}` — so a macro degraded from `{:#?}` to
/// `{:?}` passes all of them. Verified: it does. Pin the multi-line shape, which
/// is what makes a fourteen-field cause readable at 2am.
#[test]
fn the_observation_is_pretty_printed_over_multiple_lines() {
    let message = message_from(|| {
        let result: Result<(), Cause> = Err(OVERRUN);
        assert_cause!(result, Err(Cause::Bare));
    });
    // `map_or` rather than `expect`: a missing label is a law violation to
    // report, not a harness abort, and `expect_used` is denied for that reason.
    let observed = message.split_once("observed:").map_or("", |split| split.1);
    assert!(
        !observed.is_empty(),
        "the message must label its observation:\n{message}"
    );
    assert!(
        observed
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count()
            >= 5,
        "a struct-carrying cause must print one field per line, not compacted \
         onto one:\n{message}"
    );
    // Each operand alone on its own line is the property `{:?}` would lose: it
    // would render `Overrun { candidate: 15, frozen: 3, excess: 12 }` on one.
    assert!(
        observed.lines().any(|line| line.trim() == "candidate: 15,"),
        "each operand must occupy its own line:\n{message}"
    );
}

/// The law: the subject is evaluated exactly once.
///
/// The current macro satisfies this, but the obvious refactor —
/// `if !matches!($observed, ..) { panic!("{:#?}", $observed) }` — evaluates it
/// twice and passes every other law in this file. `assert_cause!(parser.next(),
/// ..)` is a realistic site, and a second `next()` would consume another item.
#[test]
fn the_subject_is_evaluated_exactly_once() {
    // An atomic rather than a `Cell`: the failing half must cross a
    // `catch_unwind` boundary, and `Cell` is not `RefUnwindSafe`.
    use std::sync::atomic::{AtomicU32, Ordering};

    static MATCHING: AtomicU32 = AtomicU32::new(0);
    static FAILING: AtomicU32 = AtomicU32::new(0);

    let observe = || {
        MATCHING.fetch_add(1, Ordering::Relaxed);
        Err::<(), Cause>(Cause::Bare)
    };
    assert_cause!(observe(), Err(Cause::Bare));
    assert_eq!(
        MATCHING.load(Ordering::Relaxed),
        1,
        "a matching subject must be evaluated once"
    );

    let message = message_from(|| {
        assert_cause!(
            {
                FAILING.fetch_add(1, Ordering::Relaxed);
                Err::<(), Cause>(Cause::Bare)
            },
            Err(Cause::NotFound { .. })
        );
    });
    assert!(message.contains("Bare"), "{message}");
    assert_eq!(
        FAILING.load(Ordering::Relaxed),
        1,
        "a FAILING subject must also be evaluated once, or the panic path \
         re-runs a side effect"
    );
}

/// The law: a borrowed subject is assertable without being moved out of.
///
/// The commonest shape among the sites being migrated is a field behind `&self`.
/// Binding the failing arm by value made that `E0507`, which would have turned a
/// mechanical migration into a per-site rewrite.
#[test]
fn a_subject_behind_a_shared_reference_needs_no_clone() {
    struct Holder {
        outcome: Result<(), Cause>,
    }
    fn check(holder: &Holder) {
        assert_cause!(holder.outcome, Err(Cause::Bare));
    }
    check(&Holder {
        outcome: Err(Cause::Bare),
    });
}

/// Arm coverage: guard + binding + explanation, the widest shape.
#[test]
fn the_guarded_binding_form_with_an_explanation_reports_all_three_parts() {
    let result: Result<(), Cause> = Err(OVERRUN);
    let excess = assert_cause!(
        result,
        Err(Cause::Overrun(overrun)) if overrun.excess != 0 => overrun.excess,
        "a rejection must report a non-empty excess",
    );
    assert_eq!(excess, 0b1100);

    let message = message_from(|| {
        let observed: Result<(), Cause> = Err(OVERRUN);
        let _: u32 = assert_cause!(
            observed,
            Err(Cause::Overrun(overrun)) if overrun.excess == 0 => overrun.excess,
            "a rejection must report a non-empty excess",
        );
    });
    assert!(message.contains("a rejection must report"), "{message}");
    assert!(message.contains("overrun.excess == 0"), "{message}");
    assert!(message.contains("candidate: 15"), "{message}");
}

/// Arm coverage: binding + explanation, no guard.
#[test]
fn the_binding_form_with_an_explanation_reports_the_explanation() {
    let message = message_from(|| {
        let observed: Result<(), Cause> = Err(OVERRUN);
        let _: u32 = assert_cause!(
            observed,
            Err(Cause::NotFound { id }) => id,
            "the universe must reject an absent subject",
        );
    });
    assert!(message.contains("the universe must reject"), "{message}");
    assert!(message.contains("Err(Cause::NotFound { id })"), "{message}");
    assert!(message.contains("candidate: 15"), "{message}");
}
