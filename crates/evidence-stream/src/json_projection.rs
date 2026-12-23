// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! A lazy, byte-bounded JSON event projection.
//!
//! This lossy diagnostic projection retains a complete event prefix and counts
//! later producer offers without constructing their event values. It is not a
//! canonical stream and cannot report canonical completeness after omission.

use alloc::string::String;
use alloc::{vec, vec::Vec};
use core::fmt;
use core::num::NonZeroU64;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::{RetentionOutcome, SinkAccounting};

/// The construction policy for a [`JsonEventProjection`].
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub enum JsonEventProjectionMode {
    /// Do not serialize or retain events; producer offers are counted omitted.
    Disabled,
    /// Retain a complete prefix bounded by the compact JSON array byte count.
    Enabled {
        /// Maximum JSON bytes, including array brackets and separators.
        max_array_bytes: u64,
    },
}

/// An enabled JSON array limit cannot hold even the empty array.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JsonProjectionLimitError {
    /// The invalid caller-supplied limit.
    pub max_array_bytes: u64,
}

impl fmt::Display for JsonProjectionLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "JSON array byte limit {} is smaller than the empty array",
            self.max_array_bytes
        )
    }
}

impl core::error::Error for JsonProjectionLimitError {}

/// A classification of an event's JSON serialization failure.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum JsonEncodingFailureKind {
    /// The serializer or its writer returned an I/O failure.
    Io,
    /// The serializer reported invalid JSON structure.
    Syntax,
    /// The event's `Serialize` implementation rejected the serializer.
    Data,
    /// Serialization ended before a value was produced.
    Eof,
    /// The event's `Serialize` implementation returned success without output.
    EmptyOutput,
}

impl fmt::Display for JsonEncodingFailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let classification = match self {
            Self::Io => "I/O",
            Self::Syntax => "syntax",
            Self::Data => "data",
            Self::Eof => "end-of-input",
            Self::EmptyOutput => "empty output",
        };
        f.write_str(classification)
    }
}

/// Typed information retained when an event cannot be serialized as JSON.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct JsonEncodingFailure {
    /// The `serde_json` error classification, or empty output.
    pub kind: JsonEncodingFailureKind,
}

/// Why this projection stopped constructing event values.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum JsonEventProjectionStop {
    /// The next complete event would exceed the configured JSON array limit.
    ByteLimit,
    /// A value could not be encoded as a complete JSON item.
    EncodingFailure(JsonEncodingFailure),
    /// A checked JSON-byte counter could not represent the next value.
    ByteAccountingOverflow,
    /// The shared retained/omitted counters could not represent another offer.
    AccountingOverflow,
}

/// The outcome of one producer offer to a JSON event projection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JsonEventOfferStatus {
    /// The event was retained as the next complete prefix item.
    Retained,
    /// The event was omitted because the projection is disabled or stopped.
    Omitted,
    /// The shared checked accounting has terminally overflowed.
    AccountingOverflow,
}

/// A lazily populated, byte-bounded diagnostic projection.
///
/// The mode and limit are caller policy. No default capture limit is provided.
/// This type owns a retained prefix, not the producer's canonical history.
pub struct JsonEventProjection<E> {
    mode: JsonEventProjectionMode,
    events: Vec<E>,
    json_array: Vec<u8>,
    accounting: SinkAccounting,
    json_array_bytes: u64,
    stop: Option<JsonEventProjectionStop>,
}

impl<E> JsonEventProjection<E> {
    /// Creates a disabled projection that counts offers without constructing
    /// their events.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            mode: JsonEventProjectionMode::Disabled,
            events: Vec::new(),
            json_array: Vec::new(),
            accounting: SinkAccounting::new(),
            json_array_bytes: 0,
            stop: None,
        }
    }

    /// Creates an enabled projection with a maximum compact JSON array size.
    ///
    /// The limit includes the empty array's two bytes and every comma. An
    /// invalid limit is returned rather than silently disabling capture.
    pub fn bounded(max_array_bytes: u64) -> Result<Self, JsonProjectionLimitError> {
        if max_array_bytes < 2 {
            return Err(JsonProjectionLimitError { max_array_bytes });
        }
        let json_array = vec![b'['];
        Ok(Self {
            mode: JsonEventProjectionMode::Enabled { max_array_bytes },
            events: Vec::new(),
            json_array,
            accounting: SinkAccounting::new(),
            json_array_bytes: 2,
            stop: None,
        })
    }

    /// Reports whether the next offer can construct an event for admission.
    ///
    /// This query supports callers that need to avoid preparing expensive
    /// event fields after capture stops. Call [`Self::offer_lazy`] for every
    /// producer offer regardless of this result so omission counts stay exact.
    #[must_use]
    pub const fn is_accepting(&self) -> bool {
        matches!(self.mode, JsonEventProjectionMode::Enabled { .. })
            && self.stop.is_none()
            && self.accounting.is_representable()
            && self.accounting.observed() < u64::MAX
    }

    /// Accounts for a known non-zero run of producer offers after capture has
    /// stopped, without paying one method-call transition per offer.
    ///
    /// Disabled capture and an already stopped enabled projection may use this
    /// method. Enabled capture that has not stopped returns
    /// [`JsonEventBulkOmissionError::ProjectionNotStopped`] without
    /// changing state. The omission cause is derived from this projection's
    /// mode and stop reason: byte-limit or disabled offers are capacity
    /// omissions, while offers after encoding or byte-accounting failure are
    /// rejected. A counter overflow preserves the same last representable
    /// prefix and terminal overflow state as repeated [`Self::offer_lazy`]
    /// calls.
    ///
    /// The offer that first caused a stop must already have passed through
    /// [`Self::offer_lazy`] and is not included in `additional_offers`. The
    /// producer must pass only later offers it has established will not be
    /// individually offered for construction. This API counts those offers;
    /// it does not skip or accelerate the producer's underlying search.
    pub const fn omit_many_after_stop(
        &mut self,
        additional_offers: NonZeroU64,
    ) -> Result<(), JsonEventBulkOmissionError> {
        if !self.accounting.is_representable() {
            if self.stop.is_none() {
                self.stop = Some(JsonEventProjectionStop::AccountingOverflow);
            }
            return Err(JsonEventBulkOmissionError::AccountingOverflow);
        }
        if matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
            return Err(JsonEventBulkOmissionError::AccountingOverflow);
        }

        let outcome = match (self.mode, self.stop) {
            (JsonEventProjectionMode::Disabled, None)
            | (JsonEventProjectionMode::Enabled { .. }, Some(JsonEventProjectionStop::ByteLimit)) => {
                RetentionOutcome::CapacityExhausted
            }
            (
                JsonEventProjectionMode::Enabled { .. },
                Some(
                    JsonEventProjectionStop::EncodingFailure(_)
                    | JsonEventProjectionStop::ByteAccountingOverflow,
                ),
            ) => RetentionOutcome::Rejected,
            (
                JsonEventProjectionMode::Disabled | JsonEventProjectionMode::Enabled { .. },
                Some(JsonEventProjectionStop::AccountingOverflow),
            ) => return Err(JsonEventBulkOmissionError::AccountingOverflow),
            (JsonEventProjectionMode::Enabled { .. }, None) => {
                return Err(JsonEventBulkOmissionError::ProjectionNotStopped);
            }
            (JsonEventProjectionMode::Disabled, Some(_)) => {
                return Err(JsonEventBulkOmissionError::InvalidProjectionState);
            }
        };

        match self.accounting.record_many(outcome, additional_offers) {
            Ok(()) => Ok(()),
            Err(_overflow) => {
                if self.stop.is_none() {
                    self.stop = Some(JsonEventProjectionStop::AccountingOverflow);
                }
                Err(JsonEventBulkOmissionError::AccountingOverflow)
            }
        }
    }

    /// Offers one event, invoking `make_event` only while capture can retain it.
    ///
    /// Disabled or byte-limited projections skip the factory and record the
    /// offer as a capacity omission. Serialization failure records a rejected
    /// offer and stops event construction. Every representable offer is counted
    /// through the shared [`SinkAccounting`] authority.
    pub fn offer_lazy<F>(&mut self, make_event: F) -> JsonEventOfferStatus
    where
        E: Serialize,
        F: FnOnce() -> E,
    {
        if matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
            return JsonEventOfferStatus::AccountingOverflow;
        }

        if let Some(stop) = self.stop {
            let outcome = match stop {
                JsonEventProjectionStop::ByteLimit => RetentionOutcome::CapacityExhausted,
                JsonEventProjectionStop::EncodingFailure(_)
                | JsonEventProjectionStop::ByteAccountingOverflow => RetentionOutcome::Rejected,
                JsonEventProjectionStop::AccountingOverflow => {
                    return JsonEventOfferStatus::AccountingOverflow;
                }
            };
            return if self.record(outcome) {
                JsonEventOfferStatus::Omitted
            } else {
                JsonEventOfferStatus::AccountingOverflow
            };
        }

        match self.mode {
            JsonEventProjectionMode::Disabled => {
                if self.record(RetentionOutcome::CapacityExhausted) {
                    JsonEventOfferStatus::Omitted
                } else {
                    JsonEventOfferStatus::AccountingOverflow
                }
            }
            JsonEventProjectionMode::Enabled { max_array_bytes } => {
                if self.accounting.observed() == u64::MAX {
                    let _accounting_error =
                        self.accounting.record(RetentionOutcome::CapacityExhausted);
                    self.stop = Some(JsonEventProjectionStop::AccountingOverflow);
                    return JsonEventOfferStatus::AccountingOverflow;
                }

                let event = make_event();
                self.offer_enabled(event, max_array_bytes)
            }
        }
    }

    /// Consumes the live projection into its validated terminal report.
    pub fn finish(mut self) -> Result<JsonEventProjectionReport<E>, InvalidJsonEventReport> {
        let json_array = match self.mode {
            JsonEventProjectionMode::Disabled => String::from("[]"),
            JsonEventProjectionMode::Enabled { .. } => {
                self.json_array.push(b']');
                String::from_utf8(self.json_array)
                    .map_err(|_invalid_utf8| InvalidJsonEventReport::SnapshotIsNotUtf8)?
            }
        };
        let encoded_events = RawValue::from_string(json_array).map_err(|error| {
            InvalidJsonEventReport::SnapshotEncodingFailure(JsonEncodingFailureKind::from(
                error.classify(),
            ))
        })?;
        JsonEventProjectionReport::from_live_projection(
            self.mode,
            self.events,
            self.accounting,
            self.json_array_bytes,
            self.stop,
            encoded_events,
        )
    }

    const fn record(&mut self, outcome: RetentionOutcome) -> bool {
        if self.accounting.record(outcome).is_ok() {
            true
        } else {
            if self.stop.is_none() {
                self.stop = Some(JsonEventProjectionStop::AccountingOverflow);
            }
            false
        }
    }

    fn offer_enabled(&mut self, event: E, max_array_bytes: u64) -> JsonEventOfferStatus
    where
        E: Serialize,
    {
        let original_len = self.json_array.len();
        if !self.events.is_empty() {
            self.json_array.push(b',');
        }
        let prefix_bytes = u64::try_from(self.json_array.len());
        let item_budget = prefix_bytes
            .ok()
            .and_then(|prefix| max_array_bytes.checked_sub(prefix))
            .and_then(|remaining| remaining.checked_sub(1));
        let Some(item_budget_bytes) = item_budget else {
            self.json_array.truncate(original_len);
            self.stop_for_byte_limit();
            return JsonEventOfferStatus::Omitted;
        };

        let (written, limit_reached, count_overflowed, encoded) = {
            let mut writer = BoundedJsonWriter::new(&mut self.json_array, item_budget_bytes);
            let encoded = serde_json::to_writer(&mut writer, &event);
            (
                writer.written(),
                writer.limit_reached(),
                writer.count_overflowed(),
                encoded,
            )
        };
        if limit_reached {
            self.json_array.truncate(original_len);
            self.stop_for_byte_limit();
            return JsonEventOfferStatus::Omitted;
        }
        if count_overflowed {
            self.json_array.truncate(original_len);
            return self.stop_for_byte_accounting_overflow();
        }
        if let Err(error) = encoded {
            self.json_array.truncate(original_len);
            let failure = JsonEncodingFailure {
                kind: JsonEncodingFailureKind::from(error.classify()),
            };
            self.record(RetentionOutcome::Rejected);
            if !matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
                self.stop = Some(JsonEventProjectionStop::EncodingFailure(failure));
            }
            return if matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
                JsonEventOfferStatus::AccountingOverflow
            } else {
                JsonEventOfferStatus::Omitted
            };
        }
        if written == 0 {
            self.json_array.truncate(original_len);
            let failure = JsonEncodingFailure {
                kind: JsonEncodingFailureKind::EmptyOutput,
            };
            self.record(RetentionOutcome::Rejected);
            if !matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
                self.stop = Some(JsonEventProjectionStop::EncodingFailure(failure));
            }
            return if matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
                JsonEventOfferStatus::AccountingOverflow
            } else {
                JsonEventOfferStatus::Omitted
            };
        }

        let next_array_bytes = u64::try_from(self.json_array.len())
            .ok()
            .and_then(|bytes| bytes.checked_add(1));
        let Some(next_array_byte_count) = next_array_bytes else {
            self.json_array.truncate(original_len);
            return self.stop_for_byte_accounting_overflow();
        };
        if next_array_byte_count > max_array_bytes {
            self.json_array.truncate(original_len);
            self.stop_for_byte_limit();
            return JsonEventOfferStatus::Omitted;
        }

        if !self.record(RetentionOutcome::Retained) {
            self.json_array.truncate(original_len);
            return JsonEventOfferStatus::AccountingOverflow;
        }
        self.json_array_bytes = next_array_byte_count;
        self.events.push(event);
        JsonEventOfferStatus::Retained
    }

    const fn stop_for_byte_limit(&mut self) {
        self.record(RetentionOutcome::CapacityExhausted);
        if !matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
            self.stop = Some(JsonEventProjectionStop::ByteLimit);
        }
    }

    const fn stop_for_byte_accounting_overflow(&mut self) -> JsonEventOfferStatus {
        self.record(RetentionOutcome::Rejected);
        if !matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
            self.stop = Some(JsonEventProjectionStop::ByteAccountingOverflow);
        }
        if matches!(self.stop, Some(JsonEventProjectionStop::AccountingOverflow)) {
            JsonEventOfferStatus::AccountingOverflow
        } else {
            JsonEventOfferStatus::Omitted
        }
    }

    #[cfg(test)]
    fn with_accounting_for_test(mode: JsonEventProjectionMode, accounting: SinkAccounting) -> Self {
        let json_array = match mode {
            JsonEventProjectionMode::Disabled => Vec::new(),
            JsonEventProjectionMode::Enabled { .. } => vec![b'['],
        };
        Self {
            mode,
            events: Vec::new(),
            json_array,
            accounting,
            json_array_bytes: match mode {
                JsonEventProjectionMode::Disabled => 0,
                JsonEventProjectionMode::Enabled { .. } => 2,
            },
            stop: None,
        }
    }
}

impl From<serde_json::error::Category> for JsonEncodingFailureKind {
    fn from(category: serde_json::error::Category) -> Self {
        match category {
            serde_json::error::Category::Io => Self::Io,
            serde_json::error::Category::Syntax => Self::Syntax,
            serde_json::error::Category::Data => Self::Data,
            serde_json::error::Category::Eof => Self::Eof,
        }
    }
}

mod bulk_omission;
mod report;
mod writer;

pub use bulk_omission::JsonEventBulkOmissionError;

pub use report::{InvalidJsonEventReport, JsonEventProjectionReport};
use writer::BoundedJsonWriter;

#[cfg(test)]
mod tests;
