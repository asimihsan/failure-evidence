// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Fallible canonical stream writing and the legacy owned-`Vec` adapter.

use alloc::vec::Vec;
use core::convert::Infallible;

use crate::TerminalReceipt;
use crate::{AccountingOverflow, BoundedSink, Projection, Sink, SinkAccounting};
use crate::{
    AppendStatus, CanonicalFailure, CanonicalSink, CanonicalTerminal, CompleteReceipt,
    IncompleteReceipt,
};

struct OpenState {
    /// Number of events in the successful canonical prefix.
    prefix_len: u64,
}

enum WriterState<E> {
    Open(OpenState),
    Failed {
        attempted: u64,
        written: u64,
        first_unwritten_ordinal: Option<u64>,
        failure: CanonicalFailure<E>,
    },
}

struct AppendTransition<E> {
    state: WriterState<E>,
}

struct TransitionResult {
    status: AppendStatus,
    secondary_overflow: bool,
}

impl<E> AppendTransition<E> {
    const fn new() -> Self {
        Self {
            state: WriterState::Open(OpenState { prefix_len: 0 }),
        }
    }

    fn append<T, F, A, P>(
        &mut self,
        event: T,
        mut canonical: F,
        mut after_canonical: A,
        projection: &mut P,
    ) -> TransitionResult
    where
        F: FnMut(u64, &T) -> Result<(), E>,
        A: FnMut(u64, T, &mut P) -> bool,
    {
        let WriterState::Open(open) = &self.state else {
            return TransitionResult {
                status: AppendStatus::Closed,
                secondary_overflow: false,
            };
        };
        let ordinal = open.prefix_len;
        let Some(next_prefix_len) = ordinal.checked_add(1) else {
            self.fail(
                ordinal,
                ordinal,
                Some(ordinal),
                CanonicalFailure::AccountingOverflow,
            );
            return TransitionResult {
                status: AppendStatus::Closed,
                secondary_overflow: false,
            };
        };
        if let Err(error) = canonical(ordinal, &event) {
            self.fail(
                next_prefix_len,
                ordinal,
                Some(ordinal),
                CanonicalFailure::Append(error),
            );
            return TransitionResult {
                status: AppendStatus::Closed,
                secondary_overflow: false,
            };
        }
        self.state = WriterState::Open(OpenState {
            prefix_len: next_prefix_len,
        });
        TransitionResult {
            status: AppendStatus::Open,
            secondary_overflow: after_canonical(ordinal, event, projection),
        }
    }

    fn fail(
        &mut self,
        attempted: u64,
        written: u64,
        first_unwritten_ordinal: Option<u64>,
        failure: CanonicalFailure<E>,
    ) {
        self.state = WriterState::Failed {
            attempted,
            written,
            first_unwritten_ordinal,
            failure,
        };
    }
}

/// A fallible canonical stream writer with an independent projection.
#[must_use = "canonical evidence must be consumed with finish"]
pub struct CanonicalWriter<E, C, P>
where
    C: CanonicalSink<E>,
    P: Projection<E>,
{
    canonical: C,
    projection: P,
    transition: AppendTransition<C::Error>,
    marker: core::marker::PhantomData<fn() -> E>,
}

impl<E, C, P> CanonicalWriter<E, C, P>
where
    C: CanonicalSink<E>,
    P: Projection<E>,
{
    /// Creates an open canonical writer.
    pub const fn new(canonical: C, projection: P) -> Self {
        Self {
            canonical,
            projection,
            transition: AppendTransition::new(),
            marker: core::marker::PhantomData,
        }
    }

    /// Appends canonically before observing the secondary projection.
    pub fn append(&mut self, event: &E) -> AppendStatus {
        let canonical = &mut self.canonical;
        self.transition
            .append(
                event,
                |ordinal, value| canonical.append(ordinal, value),
                |ordinal, value, projection| {
                    projection.observe(ordinal, value);
                    false
                },
                &mut self.projection,
            )
            .status
    }

    /// Consumes the writer into a complete or incomplete terminal receipt.
    #[must_use]
    pub fn finish(self) -> TerminalReceipt<C::Receipt, P::Receipt, C::Abort, C::Error> {
        let Self {
            canonical,
            projection,
            transition,
            ..
        } = self;
        let projection_receipt = projection.finish();
        match transition.state {
            WriterState::Open(open) => match canonical.finish() {
                CanonicalTerminal::Complete(canonical_receipt) => {
                    TerminalReceipt::Complete(CompleteReceipt::new(
                        canonical_receipt,
                        projection_receipt,
                        open.prefix_len,
                        open.prefix_len,
                    ))
                }
                CanonicalTerminal::Incomplete { partial, error } => {
                    TerminalReceipt::Incomplete(IncompleteReceipt::new(
                        partial,
                        projection_receipt,
                        CanonicalFailure::Finalize(error),
                        open.prefix_len,
                        open.prefix_len,
                        None,
                    ))
                }
            },
            WriterState::Failed {
                attempted,
                written,
                first_unwritten_ordinal,
                failure,
            } => TerminalReceipt::Incomplete(IncompleteReceipt::new(
                canonical.abort(),
                projection_receipt,
                failure,
                attempted,
                written,
                first_unwritten_ordinal,
            )),
        }
    }
}

/// The existing owned-`Vec` recorder, backed by the shared transition engine.
pub struct AppendOnlyRecorder<E, S> {
    events: Vec<E>,
    sink: BoundedSink<S>,
    transition: AppendTransition<Infallible>,
}

impl<E, S: Sink<E>> AppendOnlyRecorder<E, S> {
    /// Creates an empty append-first recorder.
    #[must_use]
    pub const fn new(sink: S, capacity: u64) -> Self {
        Self::with_accounting(sink, capacity, SinkAccounting::new())
    }

    /// Internal constructor used by accounting boundary tests.
    pub(crate) const fn with_accounting(
        sink: S,
        capacity: u64,
        accounting: SinkAccounting,
    ) -> Self {
        Self {
            events: Vec::new(),
            sink: BoundedSink {
                sink,
                capacity,
                accounting,
            },
            transition: AppendTransition::new(),
        }
    }

    #[cfg(test)]
    pub(crate) const fn with_prefix_for_tests(sink: S, prefix_len: u64) -> Self {
        Self {
            events: Vec::new(),
            sink: BoundedSink::new(sink, u64::MAX),
            transition: AppendTransition {
                state: WriterState::Open(OpenState { prefix_len }),
            },
        }
    }

    /// Appends to the owned canonical vector before the secondary projection.
    pub fn append(&mut self, event: E) -> Result<(), AccountingOverflow> {
        let events = &mut self.events;
        let result = self.transition.append(
            event,
            |_ordinal, _event| Ok(()),
            |_ordinal, owned_event, projection| {
                events.push(owned_event);
                let index = events.len() - 1;
                projection.observe_at(&events[index]).is_err()
            },
            &mut self.sink,
        );
        if result.status == AppendStatus::Closed || result.secondary_overflow {
            Err(AccountingOverflow)
        } else {
            Ok(())
        }
    }

    /// Returns the complete canonical stream, regardless of projection loss.
    #[must_use]
    pub fn events(&self) -> &[E] {
        &self.events
    }

    /// Returns secondary accounting.
    #[must_use]
    pub const fn accounting(&self) -> SinkAccounting {
        self.sink.accounting()
    }

    /// Consumes the recorder into its canonical values and secondary sink.
    #[must_use]
    pub fn into_parts(self) -> (Vec<E>, BoundedSink<S>) {
        (self.events, self.sink)
    }
}
