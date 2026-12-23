// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Ordinal-aware secondary projections and their owned terminal receipts.

use crate::{BoundedSink, Sink, SinkAccounting};

/// A secondary projection observes canonical events after they are written.
///
/// The projection receives the recorder-owned ordinal but does not have to
/// retain it, count it, or use the crate's bounded accounting. Its associated
/// receipt is the projection's own typed terminal value, so projections with
/// buffering, indexing, or other state do not need a forced parallel counter
/// representation.
pub trait Projection<E> {
    /// The projection-owned terminal value.
    type Receipt;

    /// Observes one canonical event in recorder order.
    fn observe(&mut self, ordinal: u64, event: &E);

    /// Seals the projection and returns its owned terminal value.
    fn finish(self) -> Self::Receipt;
}

/// The owned terminal value of the built-in bounded projection.
pub struct BoundedProjectionReceipt<S> {
    sink: S,
    accounting: SinkAccounting,
}

impl<S> BoundedProjectionReceipt<S> {
    /// Returns the exact bounded-projection accounting.
    #[must_use]
    pub const fn accounting(&self) -> SinkAccounting {
        self.accounting
    }

    /// Consumes the receipt and returns the wrapped projection sink.
    #[must_use]
    pub fn into_inner(self) -> S {
        self.sink
    }
}

impl<E, S> Projection<E> for BoundedSink<S>
where
    S: Sink<E>,
{
    type Receipt = BoundedProjectionReceipt<S>;

    fn observe(&mut self, _ordinal: u64, event: &E) {
        let _accounting_overflow = self.observe_at(event).is_err();
    }

    fn finish(self) -> Self::Receipt {
        BoundedProjectionReceipt {
            sink: self.sink,
            accounting: self.accounting,
        }
    }
}
