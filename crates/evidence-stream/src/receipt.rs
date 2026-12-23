// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical writer status and terminal receipts.

use core::fmt;

/// A canonical sink receives each event in recorder-assigned order.
pub trait CanonicalSink<E> {
    /// The source error returned by canonical append or finalization.
    type Error;
    /// The sink-owned value produced by successful finalization.
    type Receipt;
    /// The sink-owned value preserved after unsuccessful finalization.
    type Abort;

    /// Appends one borrowed event at its recorder-assigned ordinal.
    fn append(&mut self, ordinal: u64, event: &E) -> Result<(), Self::Error>;

    /// Consumes the sink and returns either its receipt or owned partial state
    /// together with the source error.
    ///
    /// A sink may have buffered or otherwise owned state that must survive a
    /// failed finalization. Returning that state in the error arm makes it
    /// impossible for a caller to destructively finish and then separately
    /// attempt an abort.
    fn finish(self) -> CanonicalTerminal<Self::Receipt, Self::Abort, Self::Error>;

    /// Aborts the canonical stream while preserving its owned partial state.
    fn abort(self) -> Self::Abort;
}

/// The terminal result of consuming a canonical sink.
#[derive(Debug)]
pub enum CanonicalTerminal<R, A, E> {
    /// The sink finalized its complete canonical stream.
    Complete(R),
    /// Finalization failed while retaining the sink-owned partial state.
    Incomplete {
        /// The prefix and any buffered data retained by the sink.
        partial: A,
        /// The source error explaining why finalization failed.
        error: E,
    },
}

/// The result of attempting an append, without exposing a sink error.
#[must_use = "an append status reports whether canonical capture remains open"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppendStatus {
    /// The canonical event was written and the recorder remains usable.
    Open,
    /// The canonical writer is closed; this event was not written.
    Closed,
}

/// The canonical cause that makes a writer incomplete.
#[derive(Debug, Eq, PartialEq)]
pub enum CanonicalFailure<E> {
    /// The canonical sink rejected an event.
    Append(E),
    /// The canonical sink failed while finalizing a successful prefix.
    Finalize(E),
    /// Recorder-owned accounting could not represent the next event.
    AccountingOverflow,
}

impl<E: fmt::Display> fmt::Display for CanonicalFailure<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Append(error) => write!(f, "canonical append failed: {error}"),
            Self::Finalize(error) => write!(f, "canonical finalization failed: {error}"),
            Self::AccountingOverflow => f.write_str("canonical stream accounting overflow"),
        }
    }
}

/// The successful, consuming terminal value of a canonical writer.
#[derive(Debug)]
pub struct CompleteReceipt<R, P> {
    canonical: R,
    projection: P,
    attempted: u64,
    written: u64,
}

impl<R, P> CompleteReceipt<R, P> {
    pub(crate) const fn new(canonical: R, projection: P, attempted: u64, written: u64) -> Self {
        Self {
            canonical,
            projection,
            attempted,
            written,
        }
    }
    /// Returns the canonical sink's terminal receipt.
    #[must_use]
    pub const fn canonical(&self) -> &R {
        &self.canonical
    }

    /// Consumes the receipt and returns both owned terminal values.
    #[must_use]
    pub fn into_parts(self) -> (R, P) {
        (self.canonical, self.projection)
    }

    /// Consumes the receipt and returns the canonical sink's terminal value.
    #[must_use]
    pub fn into_canonical(self) -> R {
        self.canonical
    }

    /// Returns the projection's terminal value.
    #[must_use]
    pub const fn projection(&self) -> &P {
        &self.projection
    }

    /// Returns the number of attempted events.
    #[must_use]
    pub const fn attempted(&self) -> u64 {
        self.attempted
    }

    /// Returns the number of canonical events written.
    #[must_use]
    pub const fn written(&self) -> u64 {
        self.written
    }
}

/// The unsuccessful, consuming terminal value of a canonical writer.
#[derive(Debug)]
pub struct IncompleteReceipt<A, P, E> {
    canonical: A,
    projection: P,
    failure: CanonicalFailure<E>,
    attempted: u64,
    written: u64,
    first_unwritten_ordinal: Option<u64>,
}

impl<A, P, E> IncompleteReceipt<A, P, E> {
    pub(crate) const fn new(
        canonical: A,
        projection: P,
        failure: CanonicalFailure<E>,
        attempted: u64,
        written: u64,
        first_unwritten_ordinal: Option<u64>,
    ) -> Self {
        Self {
            canonical,
            projection,
            failure,
            attempted,
            written,
            first_unwritten_ordinal,
        }
    }
    /// Consumes the receipt and returns all owned partial terminal values.
    #[must_use]
    pub fn into_parts(self) -> (A, P, CanonicalFailure<E>) {
        (self.canonical, self.projection, self.failure)
    }

    /// Returns the preserved canonical partial state.
    #[must_use]
    pub const fn canonical(&self) -> &A {
        &self.canonical
    }

    /// Returns the projection's terminal value.
    #[must_use]
    pub const fn projection(&self) -> &P {
        &self.projection
    }

    /// Returns the canonical failure by reference.
    #[must_use]
    pub const fn failure(&self) -> &CanonicalFailure<E> {
        &self.failure
    }

    /// Returns the canonical failure, moving its source error to the caller.
    #[must_use]
    pub fn into_failure(self) -> CanonicalFailure<E> {
        self.failure
    }

    /// Returns the number of append calls admitted while the writer was open.
    #[must_use]
    pub const fn attempted(&self) -> u64 {
        self.attempted
    }

    /// Returns the successful canonical prefix length.
    #[must_use]
    pub const fn written(&self) -> u64 {
        self.written
    }

    /// Returns the first ordinal that was not canonically written, if any.
    #[must_use]
    pub const fn first_unwritten_ordinal(&self) -> Option<u64> {
        self.first_unwritten_ordinal
    }
}

/// The disjoint terminal result of consuming a canonical writer.
#[derive(Debug)]
pub enum TerminalReceipt<CR, PR, CA, E> {
    /// Canonical finalization succeeded.
    Complete(CompleteReceipt<CR, PR>),
    /// Canonical append or finalization failed.
    Incomplete(IncompleteReceipt<CA, PR, E>),
}
