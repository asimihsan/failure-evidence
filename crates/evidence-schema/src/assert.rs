// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Asserting on a typed cause without discarding what was observed.
//!
//! # The defect this exists to retire
//!
//! This crate makes a cause carry its operands. That guarantee is worth nothing
//! at the moment a *test* throws them away, and the idiom that throws them away
//! is everywhere:
//!
//! ```text
//! assert!(matches!(result, Err(Error::UnexpectedSubject(_))));
//! ```
//!
//! When that fails, `rustc` prints exactly this and nothing else:
//!
//! ```text
//! assertion failed: matches!(result, Err(Error::UnexpectedSubject(_)))
//! ```
//!
//! The assertion omits the observed value. A typed cause may carry the fields
//! needed to explain the mismatch, but the reader sees only a Boolean result.
//!
//!
//!
//!
//!
//!
//!
//! # Two failure modes, not one
//!
//! The idiom also invites a second, quieter defect. Because `matches!` takes a
//! pattern, a disjunction costs nothing to write:
//!
//! ```text
//! assert!(matches!(result, Err(Error::A(_) | Error::B(_))));
//! ```
//!
//! The assertion passes if either cause fires. If the two causes are
//! meaningfully different, a regression can satisfy the wrong arm.
//! When a third cause appears, printing the observed value shows whether
//! the test expectation or the program behavior needs to change.
//!
//!
//!
//!
//! So the macro reports the expectation *as written* alongside the observation.
//! A reader who sees
//!
//! ```text
//! expected: Err(Error::A(_) | Error::B(_))
//! observed: Err(ApplicabilityOverrun { candidate: .., frozen: .., excess: .. })
//! ```
//!
//! can act without reproducing anything.
//!
//! # Why here
//!
//! [`assert_cause!`](crate::assert_cause) is `macro_rules!`, so it costs nothing
//! when unused and needs no feature gate and no `std`. It lives beside the causes
//! it asserts on because a consumer that already depends on this crate for its
//! errors should not need a second dependency to test them.
//!
//! For a consumer that wants *only* the macro, take it without default features —
//! `evidence-schema = { version = "0.1", default-features = false }`. The default
//! `derive` feature pulls `evidence-derive` and thence `darling`, `syn`, `quote`
//! and `heck`, which an assert-only consumer has no use for.
//!
//! # What it does NOT check
//!
//! Only [`Debug`](core::fmt::Debug). It is not restricted to a
//! [`FailureCause`](crate::FailureCause) and does not pin `code()` or `class()`,
//! so it constrains the **cause** layer only. A variant name is the least stable
//! thing in a diff while a code is the wire contract, so a test that must survive
//! a rename should assert on the identity layer as well.

/// Assert that a value matches a typed-cause pattern, reporting both the
/// expectation and the observed value on failure.
///
/// Prefer this to `assert!(matches!(..))` for anything carrying operands: the
/// point of a typed cause is the operands, and this is the form that shows them.
///
/// # Binding form
///
/// The `=> binding` form returns a value out of the match, so operands can be
/// asserted *individually* after the variant is pinned. This is what turns an
/// example into a law — pin the relation between operands rather than three
/// literal numbers, and the assertion keeps its meaning when a fixture changes:
///
/// ```
/// # use evidence_schema::assert_cause;
/// # #[derive(Debug)] struct Overrun { candidate: u32, frozen: u32, excess: u32 }
/// # #[derive(Debug)] enum Error { Overrun(Overrun), Other }
/// # let result: Result<(), Error> = Err(Error::Overrun(Overrun { candidate: 0b1111, frozen: 0b0011, excess: 0b1100 }));
/// let overrun = assert_cause!(result, Err(Error::Overrun(overrun)) => overrun);
/// assert_eq!(overrun.excess, overrun.candidate & !overrun.frozen);
/// ```
///
/// # Plain form
///
/// ```
/// # use evidence_schema::assert_cause;
/// # #[derive(Debug)] enum Error { NotFound { id: u32 } }
/// # let result: Result<(), Error> = Err(Error::NotFound { id: 7 });
/// assert_cause!(result, Err(Error::NotFound { .. }));
/// ```
///
/// A guard and a trailing explanation are both accepted:
///
/// ```
/// # use evidence_schema::assert_cause;
/// # #[derive(Debug)] enum Error { Overrun { excess: u32 } }
/// # let result: Result<(), Error> = Err(Error::Overrun { excess: 12 });
/// assert_cause!(
///     result,
///     Err(Error::Overrun { excess }) if excess > 0,
///     "a rejection must report a non-empty excess",
/// );
/// ```
///
/// # A message cannot name a pattern binding
///
/// The guard sees the pattern's bindings; the message does not, because it is
/// formatted in the *failing* arm where they did not bind. So
/// `assert_cause!(r, Err(E::NotFound { id }), "id was {id}")` is a scope error
/// with an unhelpful suggestion. Put the fact in the guard, or assert it after
/// the binding form.
///
/// # Panics
///
/// Panics when the value does not match, which is the intended behaviour in a
/// test. The message names the expected pattern verbatim and pretty-prints the
/// observed value, so the type must implement [`Debug`](core::fmt::Debug) — for
/// a type deriving [`FailureCause`](crate::FailureCause) that is already true.
#[macro_export]
macro_rules! assert_cause {
    // Binding form with a guard and an explanation.
    ($observed:expr, $pattern:pat if $guard:expr => $binding:expr, $($message:tt)+) => {
        match $observed {
            $pattern if $guard => $binding,
            ref other => ::core::panic!(
                "{}\nexpected: {} if {}\nobserved:\n{:#?}",
                ::core::format_args!($($message)+),
                ::core::stringify!($pattern),
                ::core::stringify!($guard),
                other,
            ),
        }
    };
    // Binding form with a guard.
    ($observed:expr, $pattern:pat if $guard:expr => $binding:expr $(,)?) => {
        match $observed {
            $pattern if $guard => $binding,
            ref other => ::core::panic!(
                "expected: {} if {}\nobserved:\n{:#?}",
                ::core::stringify!($pattern),
                ::core::stringify!($guard),
                other,
            ),
        }
    };
    // Binding form with an explanation.
    ($observed:expr, $pattern:pat => $binding:expr, $($message:tt)+) => {
        match $observed {
            $pattern => $binding,
            ref other => ::core::panic!(
                "{}\nexpected: {}\nobserved:\n{:#?}",
                ::core::format_args!($($message)+),
                ::core::stringify!($pattern),
                other,
            ),
        }
    };
    // Binding form.
    ($observed:expr, $pattern:pat => $binding:expr $(,)?) => {
        match $observed {
            $pattern => $binding,
            ref other => ::core::panic!(
                "expected: {}\nobserved:\n{:#?}",
                ::core::stringify!($pattern),
                other,
            ),
        }
    };
    // Plain form with a guard and an explanation.
    ($observed:expr, $pattern:pat if $guard:expr, $($message:tt)+) => {
        $crate::assert_cause!($observed, $pattern if $guard => (), $($message)+)
    };
    // Plain form with a guard.
    ($observed:expr, $pattern:pat if $guard:expr $(,)?) => {
        $crate::assert_cause!($observed, $pattern if $guard => ())
    };
    // Plain form with an explanation.
    ($observed:expr, $pattern:pat, $($message:tt)+) => {
        $crate::assert_cause!($observed, $pattern => (), $($message)+)
    };
    // Plain form.
    ($observed:expr, $pattern:pat $(,)?) => {
        $crate::assert_cause!($observed, $pattern => ())
    };
}
