// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Generic append-first recording with a bounded secondary projection.
//!
//! The recorder owns the canonical stream. A secondary [`Sink`] receives a
//! borrow only after the canonical value has been appended, so a sink that is
//! full or rejects a value cannot erase what happened. The accounting keeps
//! capacity omission and sink rejection distinct and reports an explicit
//! overflow when its `u64` counters can no longer represent another event.
//!
//! This crate deliberately knows nothing about event meaning, identity,
//! integrity, retention policy, or rendering. It is `no_std`; the recorder's
//! owned stream uses `alloc::vec::Vec`.

#![no_std]

extern crate alloc;

use core::fmt;
use core::num::NonZeroU64;
use serde::{Deserialize, Deserializer, Serialize};

#[cfg(any(test, feature = "json-std"))]
extern crate std;

/// The reason a secondary projection is not complete.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SinkDisposition {
    /// Every observed value was retained by the secondary sink.
    Complete,
    /// At least one value was omitted because the declared capacity was full.
    IncompleteCapacity,
    /// At least one value was rejected by the secondary sink.
    IncompleteRejected,
    /// Both capacity exhaustion and sink rejection caused omissions.
    IncompleteCapacityAndRejected,
    /// Counter space was exhausted; no complete accounting claim is possible.
    IncompleteAccountingOverflow,
}

/// The outcome that an accounting transition must record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetentionOutcome {
    /// The secondary sink retained the value.
    Retained,
    /// The bounded capacity prevented offering the value to the sink.
    CapacityExhausted,
    /// The sink was offered the value and declined it.
    Rejected,
}

/// Counter space was exhausted while recording an observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AccountingOverflow;

impl fmt::Display for AccountingOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("evidence stream accounting overflow")
    }
}

impl core::error::Error for AccountingOverflow {}

/// Why supplied stream accounting cannot represent a valid terminal state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidAccounting {
    /// The retained and omitted counters do not add up to the observed count.
    NonconservingCounters,
    /// Complete accounting cannot contain omitted values.
    CompleteWithOmissions,
    /// An incomplete disposition must account for at least one omission.
    IncompleteWithoutOmissions,
    /// A mixed omission disposition must account for both omission causes.
    MixedDispositionNeedsTwoOmissions,
}

impl fmt::Display for InvalidAccounting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::NonconservingCounters => "retained and omitted counters do not conserve observed",
            Self::CompleteWithOmissions => "complete accounting cannot contain omissions",
            Self::IncompleteWithoutOmissions => "incomplete accounting requires an omission",
            Self::MixedDispositionNeedsTwoOmissions => {
                "mixed capacity and rejection accounting requires two omissions"
            }
        };
        f.write_str(message)
    }
}

impl core::error::Error for InvalidAccounting {}

/// Exact accounting for values offered to a bounded secondary sink.
///
/// While [`Self::is_representable`] is true, `observed == retained + omitted`
/// is guaranteed. Once a counter cannot be incremented, the disposition is
/// [`SinkDisposition::IncompleteAccountingOverflow`] and callers must not
/// infer a complete total from the counters.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct SinkAccounting {
    /// Number of canonical values offered to the secondary projection.
    observed: u64,
    /// Number of values accepted by the secondary projection.
    retained: u64,
    /// Number of values omitted by capacity or rejection.
    omitted: u64,
    /// The terminal completeness state of this projection.
    disposition: SinkDisposition,
}

impl SinkAccounting {
    /// Creates empty, complete accounting.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            observed: 0,
            retained: 0,
            omitted: 0,
            disposition: SinkDisposition::Complete,
        }
    }

    /// Creates accounting from counters and a matching terminal disposition.
    ///
    /// This constructor is useful for replay and for boundary-law tests. A
    /// complete disposition requires zero omissions; an incomplete
    /// disposition requires at least one omission. Overflow retains the
    /// last-valid conserved counters but makes no completeness claim.
    #[must_use = "invalid accounting must be handled by the caller"]
    pub const fn try_from_counts(
        observed: u64,
        retained: u64,
        omitted: u64,
        disposition: SinkDisposition,
    ) -> Result<Self, InvalidAccounting> {
        if match retained.checked_add(omitted) {
            Some(sum) => sum == observed,
            None => false,
        } {
            // Continue with disposition-specific validation below.
        } else {
            return Err(InvalidAccounting::NonconservingCounters);
        }
        match disposition {
            SinkDisposition::Complete if omitted > 0 => {
                return Err(InvalidAccounting::CompleteWithOmissions);
            }
            SinkDisposition::IncompleteCapacity | SinkDisposition::IncompleteRejected
                if omitted == 0 =>
            {
                return Err(InvalidAccounting::IncompleteWithoutOmissions);
            }
            SinkDisposition::IncompleteCapacityAndRejected if omitted < 2 => {
                return Err(InvalidAccounting::MixedDispositionNeedsTwoOmissions);
            }
            SinkDisposition::Complete
            | SinkDisposition::IncompleteCapacity
            | SinkDisposition::IncompleteRejected
            | SinkDisposition::IncompleteCapacityAndRejected
            | SinkDisposition::IncompleteAccountingOverflow => {}
        }
        Ok(Self {
            observed,
            retained,
            omitted,
            disposition,
        })
    }

    /// Returns the number of observed canonical values.
    #[must_use]
    pub const fn observed(&self) -> u64 {
        self.observed
    }

    /// Returns the number of values retained by the secondary projection.
    #[must_use]
    pub const fn retained(&self) -> u64 {
        self.retained
    }

    /// Returns the number of values omitted by capacity or rejection.
    #[must_use]
    pub const fn omitted(&self) -> u64 {
        self.omitted
    }

    /// Returns the terminal completeness disposition.
    #[must_use]
    pub const fn disposition(&self) -> SinkDisposition {
        self.disposition
    }

    /// Reports whether the counters can be used as an exact total.
    #[must_use]
    pub const fn is_representable(&self) -> bool {
        !matches!(
            self.disposition,
            SinkDisposition::IncompleteAccountingOverflow
        ) && self.conserves_observations()
    }

    /// Reports whether every representable observation was retained.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        matches!(self.disposition, SinkDisposition::Complete) && self.is_representable()
    }

    /// Verifies the conservation equation when counters are representable.
    #[must_use]
    pub const fn conserves_observations(&self) -> bool {
        match self.retained.checked_add(self.omitted) {
            Some(sum) => sum == self.observed,
            None => false,
        }
    }

    const fn mark_overflow(&mut self) -> Result<(), AccountingOverflow> {
        self.disposition = SinkDisposition::IncompleteAccountingOverflow;
        Err(AccountingOverflow)
    }

    /// Applies one typed observation to the counters.
    ///
    /// On overflow the terminal disposition changes to
    /// [`SinkDisposition::IncompleteAccountingOverflow`]. The returned error
    /// lets a caller distinguish that terminal state from an ordinary sink
    /// rejection.
    pub const fn record(&mut self, outcome: RetentionOutcome) -> Result<(), AccountingOverflow> {
        self.record_many(outcome, NonZeroU64::MIN)
    }

    /// Applies a non-zero run of identical typed observations in one checked
    /// transition. This crate-internal primitive is used by the stopped JSON
    /// projection; public callers continue to record individual observations.
    ///
    /// If the run exceeds the remaining counter space, the last representable
    /// prefix is retained exactly as repeated [`Self::record`] calls would
    /// retain it, then accounting becomes terminally unrepresentable.
    pub(crate) const fn record_many(
        &mut self,
        outcome: RetentionOutcome,
        count: NonZeroU64,
    ) -> Result<(), AccountingOverflow> {
        if !self.is_representable() {
            return self.mark_overflow();
        }

        let requested = count.get();
        let mut applied = requested;
        let observed_room = u64::MAX - self.observed;
        if applied > observed_room {
            applied = observed_room;
        }

        let outcome_counter = match outcome {
            RetentionOutcome::Retained => self.retained,
            RetentionOutcome::CapacityExhausted | RetentionOutcome::Rejected => self.omitted,
        };
        let outcome_room = u64::MAX - outcome_counter;
        if applied > outcome_room {
            applied = outcome_room;
        }

        if applied > 0 {
            let Some(next_observed) = self.observed.checked_add(applied) else {
                return self.mark_overflow();
            };
            let Some(next_outcome_counter) = outcome_counter.checked_add(applied) else {
                return self.mark_overflow();
            };
            self.observed = next_observed;
            match outcome {
                RetentionOutcome::Retained => self.retained = next_outcome_counter,
                RetentionOutcome::CapacityExhausted | RetentionOutcome::Rejected => {
                    self.omitted = next_outcome_counter;
                }
            }
            self.disposition = disposition_after(self.disposition, outcome);
        }

        if applied < requested {
            return self.mark_overflow();
        }
        Ok(())
    }
}

const fn disposition_after(
    disposition: SinkDisposition,
    outcome: RetentionOutcome,
) -> SinkDisposition {
    match (disposition, outcome) {
        (SinkDisposition::Complete, RetentionOutcome::Retained) => SinkDisposition::Complete,
        (
            SinkDisposition::Complete | SinkDisposition::IncompleteCapacity,
            RetentionOutcome::CapacityExhausted,
        ) => SinkDisposition::IncompleteCapacity,
        (
            SinkDisposition::Complete | SinkDisposition::IncompleteRejected,
            RetentionOutcome::Rejected,
        ) => SinkDisposition::IncompleteRejected,
        (SinkDisposition::IncompleteCapacity, RetentionOutcome::Rejected)
        | (SinkDisposition::IncompleteRejected, RetentionOutcome::CapacityExhausted)
        | (SinkDisposition::IncompleteCapacityAndRejected, _) => {
            SinkDisposition::IncompleteCapacityAndRejected
        }
        (SinkDisposition::IncompleteCapacity, RetentionOutcome::Retained) => {
            SinkDisposition::IncompleteCapacity
        }
        (SinkDisposition::IncompleteRejected, RetentionOutcome::Retained) => {
            SinkDisposition::IncompleteRejected
        }
        (SinkDisposition::IncompleteAccountingOverflow, _) => {
            SinkDisposition::IncompleteAccountingOverflow
        }
    }
}

impl Default for SinkAccounting {
    fn default() -> Self {
        Self::new()
    }
}

impl<'de> Deserialize<'de> for SinkAccounting {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            observed: u64,
            retained: u64,
            omitted: u64,
            disposition: SinkDisposition,
        }

        let wire = Wire::deserialize(deserializer)?;
        Self::try_from_counts(wire.observed, wire.retained, wire.omitted, wire.disposition)
            .map_err(serde::de::Error::custom)
    }
}

/// A borrowed secondary projection of canonical values.
pub trait Sink<E> {
    /// Retains a value and returns whether the sink accepted it.
    fn retain(&mut self, value: &E) -> bool;
}

/// A bounded sink that records capacity omissions separately from rejection.
pub struct BoundedSink<S> {
    sink: S,
    capacity: u64,
    accounting: SinkAccounting,
}

#[cfg(feature = "json-std")]
mod json_projection;
mod projection;
mod receipt;
mod writer;

pub use receipt::{
    AppendStatus, CanonicalFailure, CanonicalSink, CanonicalTerminal, CompleteReceipt,
    IncompleteReceipt, TerminalReceipt,
};

#[cfg(feature = "json-std")]
pub use json_projection::{
    InvalidJsonEventReport, JsonEncodingFailure, JsonEncodingFailureKind,
    JsonEventBulkOmissionError, JsonEventOfferStatus, JsonEventProjection, JsonEventProjectionMode,
    JsonEventProjectionReport, JsonEventProjectionStop, JsonProjectionLimitError,
};
pub use projection::{BoundedProjectionReceipt, Projection};
pub use writer::{AppendOnlyRecorder, CanonicalWriter};

impl<S> BoundedSink<S> {
    /// Creates a secondary sink with a maximum number of retained values.
    #[must_use]
    pub const fn new(sink: S, capacity: u64) -> Self {
        Self {
            sink,
            capacity,
            accounting: SinkAccounting::new(),
        }
    }

    /// Returns the declared retention capacity.
    #[must_use]
    pub const fn capacity(&self) -> u64 {
        self.capacity
    }

    /// Returns exact secondary accounting.
    #[must_use]
    pub const fn accounting(&self) -> SinkAccounting {
        self.accounting
    }

    /// Returns the wrapped sink.
    #[must_use]
    pub fn into_inner(self) -> S {
        self.sink
    }

    /// Offers one borrowed canonical value to the secondary projection.
    #[expect(
        clippy::same_name_method,
        reason = "retain the existing value-only adapter alongside ordinal-aware Projection"
    )]
    pub fn observe<E>(&mut self, value: &E) -> Result<(), AccountingOverflow>
    where
        S: Sink<E>,
    {
        self.observe_at(value)
    }

    pub(crate) fn observe_at<E>(&mut self, value: &E) -> Result<(), AccountingOverflow>
    where
        S: Sink<E>,
    {
        if !self.accounting.is_representable() {
            return self.accounting.mark_overflow();
        }
        if self.accounting.observed() == u64::MAX {
            return self.accounting.mark_overflow();
        }
        let outcome = if self.accounting.retained() >= self.capacity {
            RetentionOutcome::CapacityExhausted
        } else if self.sink.retain(value) {
            RetentionOutcome::Retained
        } else {
            RetentionOutcome::Rejected
        };
        self.accounting.record(outcome)
    }
}

#[cfg(test)]
mod bulk_accounting_tests;
#[cfg(test)]
mod tests;
