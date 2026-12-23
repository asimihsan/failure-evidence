// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validated terminal report for a bounded JSON event projection.

mod wire_validation;

use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;

use self::wire_validation::validate_wire_snapshot;
use super::{JsonEncodingFailureKind, JsonEventProjectionMode, JsonEventProjectionStop};
use crate::{SinkAccounting, SinkDisposition};

/// The terminal state of a bounded diagnostic projection.
///
/// This report has a JSON-specific wire contract: serialization emits the
/// immutable event-array bytes admitted by the collector. It does not call
/// `Serialize` on retained event values again. The typed event prefix remains
/// available through [`Self::events`].
#[derive(Clone, Debug)]
pub struct JsonEventProjectionReport<E> {
    mode: JsonEventProjectionMode,
    events: Vec<E>,
    accounting: SinkAccounting,
    json_array_bytes: u64,
    stop: Option<JsonEventProjectionStop>,
    encoded_events: Box<RawValue>,
}

impl<E> JsonEventProjectionReport<E> {
    pub(super) fn from_live_projection(
        mode: JsonEventProjectionMode,
        events: Vec<E>,
        accounting: SinkAccounting,
        json_array_bytes: u64,
        stop: Option<JsonEventProjectionStop>,
        encoded_events: Box<RawValue>,
    ) -> Result<Self, InvalidJsonEventReport> {
        let report = Self {
            mode,
            events,
            accounting,
            json_array_bytes,
            stop,
            encoded_events,
        };
        report.validate_structure()?;
        Ok(report)
    }

    /// Returns the retained complete-event prefix.
    #[must_use]
    pub fn events(&self) -> &[E] {
        &self.events
    }

    /// Transfers the retained typed prefix, dropping projection metadata and
    /// the frozen JSON snapshot. Read any required metadata before consuming;
    /// use this when another report owns the events under its own wire contract.
    #[must_use]
    pub fn into_events(self) -> Vec<E> {
        self.events
    }

    /// Returns exact checked retained/omitted offer accounting.
    #[must_use]
    pub const fn accounting(&self) -> SinkAccounting {
        self.accounting
    }

    /// Returns the compact JSON byte count for the retained array.
    #[must_use]
    pub const fn json_array_bytes(&self) -> u64 {
        self.json_array_bytes
    }

    /// Returns the construction mode and caller-supplied limit.
    #[must_use]
    pub const fn mode(&self) -> JsonEventProjectionMode {
        self.mode
    }

    /// Returns the first terminal reason, if capture stopped.
    #[must_use]
    pub const fn stop(&self) -> Option<JsonEventProjectionStop> {
        self.stop
    }

    /// Reads a report from JSON while allowing retained events to borrow from
    /// the input slice.
    ///
    /// Borrowed events cannot be read through the general Serde `Deserialize`
    /// implementation because the report owns its immutable JSON snapshot.
    /// Use this explicit slice reader when `E` contains references into the
    /// input. The report copies only the already-validated, cap-bounded event
    /// array into its own snapshot; borrowed fields in `E` remain tied to
    /// `input`.
    pub fn from_borrowed_json_slice<'de>(input: &'de [u8]) -> Result<Self, serde_json::Error>
    where
        E: Deserialize<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct BorrowedWire<'wire> {
            mode: JsonEventProjectionMode,
            #[serde(borrow)]
            events: &'wire RawValue,
            accounting: SinkAccounting,
            json_array_bytes: u64,
            stop: Option<JsonEventProjectionStop>,
        }

        let wire = serde_json::from_slice::<BorrowedWire<'de>>(input)?;
        validate_wire_snapshot(wire.mode, wire.json_array_bytes, wire.events)
            .map_err(<serde_json::Error as serde::de::Error>::custom)?;
        let events = serde_json::from_str(wire.events.get())?;
        let encoded_events = wire.events.to_owned();
        Self::from_live_projection(
            wire.mode,
            events,
            wire.accounting,
            wire.json_array_bytes,
            wire.stop,
            encoded_events,
        )
        .map_err(<serde_json::Error as serde::de::Error>::custom)
    }

    /// Reports whether the retained prefix is a complete capture.
    ///
    /// Disabled capture is never complete, even when it received no offers.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        matches!(self.mode, JsonEventProjectionMode::Enabled { .. })
            && self.stop.is_none()
            && self.accounting.is_complete()
    }

    fn validate_structure(&self) -> Result<(), InvalidJsonEventReport> {
        let event_count_as_usize = self.events.len();
        let event_count = u64::try_from(event_count_as_usize).map_err(|_conversion_error| {
            InvalidJsonEventReport::EventCountNotRepresentable {
                event_count: event_count_as_usize,
            }
        })?;
        if self.accounting.retained() != event_count {
            return Err(InvalidJsonEventReport::RetainedCountMismatch {
                retained: self.accounting.retained(),
                events: event_count,
            });
        }

        self.validate_snapshot()?;
        self.validate_stop_and_accounting()
    }

    fn validate_snapshot(&self) -> Result<(), InvalidJsonEventReport> {
        let snapshot = self.encoded_events.get();
        if !snapshot.starts_with('[') || !snapshot.ends_with(']') {
            return Err(InvalidJsonEventReport::SnapshotIsNotArray);
        }

        match self.mode {
            JsonEventProjectionMode::Disabled => {
                if !self.events.is_empty() {
                    let events = u64::try_from(self.events.len()).map_err(|_conversion_error| {
                        InvalidJsonEventReport::EventCountNotRepresentable {
                            event_count: self.events.len(),
                        }
                    })?;
                    return Err(InvalidJsonEventReport::DisabledHasEvents { events });
                }
                if self.json_array_bytes != 0 {
                    return Err(InvalidJsonEventReport::DisabledHasBytes {
                        bytes: self.json_array_bytes,
                    });
                }
                if snapshot != "[]" {
                    return Err(InvalidJsonEventReport::DisabledSnapshotIsNotEmpty);
                }
            }
            JsonEventProjectionMode::Enabled { max_array_bytes } => {
                if max_array_bytes < 2 {
                    return Err(InvalidJsonEventReport::InvalidArrayLimit { max_array_bytes });
                }
                let snapshot_bytes =
                    u64::try_from(snapshot.len()).map_err(|_conversion_error| {
                        InvalidJsonEventReport::SnapshotLengthNotRepresentable {
                            bytes: snapshot.len(),
                        }
                    })?;
                if self.json_array_bytes != snapshot_bytes {
                    return Err(InvalidJsonEventReport::JsonByteCountMismatch {
                        recorded: self.json_array_bytes,
                        measured: snapshot_bytes,
                    });
                }
                if snapshot_bytes > max_array_bytes {
                    return Err(InvalidJsonEventReport::JsonArrayExceedsLimit {
                        bytes: snapshot_bytes,
                        limit: max_array_bytes,
                    });
                }
            }
        }

        Ok(())
    }

    const fn validate_stop_and_accounting(&self) -> Result<(), InvalidJsonEventReport> {
        let disposition = self.accounting.disposition();
        if matches!(self.mode, JsonEventProjectionMode::Disabled)
            && matches!(
                self.stop,
                Some(
                    JsonEventProjectionStop::ByteLimit
                        | JsonEventProjectionStop::EncodingFailure(_)
                        | JsonEventProjectionStop::ByteAccountingOverflow
                )
            )
        {
            return Err(InvalidJsonEventReport::DisabledHasEnabledStop);
        }
        if matches!(
            self.stop,
            Some(
                JsonEventProjectionStop::ByteLimit
                    | JsonEventProjectionStop::EncodingFailure(_)
                    | JsonEventProjectionStop::ByteAccountingOverflow
            )
        ) && self.accounting.omitted() == 0
        {
            return Err(InvalidJsonEventReport::StopAccountingMismatch);
        }
        match (self.mode, self.stop, disposition) {
            (
                JsonEventProjectionMode::Disabled | JsonEventProjectionMode::Enabled { .. },
                None,
                SinkDisposition::Complete,
            )
            | (JsonEventProjectionMode::Disabled, None, SinkDisposition::IncompleteCapacity)
            | (
                JsonEventProjectionMode::Disabled | JsonEventProjectionMode::Enabled { .. },
                Some(JsonEventProjectionStop::AccountingOverflow),
                SinkDisposition::IncompleteAccountingOverflow,
            )
            | (
                JsonEventProjectionMode::Enabled { .. },
                Some(JsonEventProjectionStop::ByteLimit),
                SinkDisposition::IncompleteCapacity | SinkDisposition::IncompleteAccountingOverflow,
            )
            | (
                JsonEventProjectionMode::Enabled { .. },
                Some(
                    JsonEventProjectionStop::EncodingFailure(_)
                    | JsonEventProjectionStop::ByteAccountingOverflow,
                ),
                SinkDisposition::IncompleteRejected | SinkDisposition::IncompleteAccountingOverflow,
            ) => Ok(()),
            _ => Err(InvalidJsonEventReport::StopAccountingMismatch),
        }
    }
}

impl<E: PartialEq> PartialEq for JsonEventProjectionReport<E> {
    fn eq(&self, other: &Self) -> bool {
        self.mode == other.mode
            && self.events == other.events
            && self.accounting == other.accounting
            && self.json_array_bytes == other.json_array_bytes
            && self.stop == other.stop
            && self.encoded_events.get() == other.encoded_events.get()
    }
}

impl<E: Eq> Eq for JsonEventProjectionReport<E> {}

impl<E> Serialize for JsonEventProjectionReport<E> {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        #[derive(Serialize)]
        struct Wire<'snapshot> {
            mode: JsonEventProjectionMode,
            events: &'snapshot RawValue,
            accounting: SinkAccounting,
            json_array_bytes: u64,
            stop: Option<JsonEventProjectionStop>,
        }

        Wire {
            mode: self.mode,
            events: self.encoded_events.as_ref(),
            accounting: self.accounting,
            json_array_bytes: self.json_array_bytes,
            stop: self.stop,
        }
        .serialize(serializer)
    }
}

impl<'de, E> Deserialize<'de> for JsonEventProjectionReport<E>
where
    E: DeserializeOwned,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            mode: JsonEventProjectionMode,
            events: Box<RawValue>,
            accounting: SinkAccounting,
            json_array_bytes: u64,
            stop: Option<JsonEventProjectionStop>,
        }

        let wire = Wire::deserialize(deserializer)?;
        validate_wire_snapshot(wire.mode, wire.json_array_bytes, wire.events.as_ref())
            .map_err(serde::de::Error::custom)?;
        let events: Vec<E> =
            serde_json::from_str(wire.events.get()).map_err(serde::de::Error::custom)?;
        Self::from_live_projection(
            wire.mode,
            events,
            wire.accounting,
            wire.json_array_bytes,
            wire.stop,
            wire.events,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Why a serialized terminal report is structurally invalid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidJsonEventReport {
    /// The in-memory event count cannot be represented by the wire counter.
    EventCountNotRepresentable {
        /// Event-vector length that cannot be represented by the wire count.
        event_count: usize,
    },
    /// The retained-event count disagrees with the event vector.
    RetainedCountMismatch {
        /// Retained event count in the shared accounting.
        retained: u64,
        /// Number of events in the report vector.
        events: u64,
    },
    /// Disabled capture cannot contain retained events.
    DisabledHasEvents {
        /// Number of events present in disabled capture.
        events: u64,
    },
    /// Disabled capture has no encoded event array.
    DisabledHasBytes {
        /// Reported array byte count in disabled capture.
        bytes: u64,
    },
    /// Disabled capture must carry exactly the empty array snapshot.
    DisabledSnapshotIsNotEmpty,
    /// An enabled-only stop reason appears on disabled capture.
    DisabledHasEnabledStop,
    /// The enabled limit cannot hold an empty JSON array.
    InvalidArrayLimit {
        /// Configured maximum, below the two bytes required for `[]`.
        max_array_bytes: u64,
    },
    /// The immutable JSON snapshot is not an array value.
    SnapshotIsNotArray,
    /// The JSON snapshot length cannot be represented by the wire counter.
    SnapshotLengthNotRepresentable {
        /// Byte length that cannot be represented by the wire counter.
        bytes: usize,
    },
    /// The collector's admitted bytes are not valid UTF-8.
    SnapshotIsNotUtf8,
    /// The collector's admitted bytes do not form one JSON value.
    SnapshotEncodingFailure(JsonEncodingFailureKind),
    /// Reported retained-array bytes differ from the immutable snapshot bytes.
    JsonByteCountMismatch {
        /// Array byte count carried by the report.
        recorded: u64,
        /// Array byte count measured from the immutable snapshot.
        measured: u64,
    },
    /// The retained JSON event array exceeds its configured limit.
    JsonArrayExceedsLimit {
        /// Measured serialized event-array bytes.
        bytes: u64,
        /// Configured maximum event-array bytes.
        limit: u64,
    },
    /// The stop reason and exact accounting disposition disagree.
    StopAccountingMismatch,
}

impl fmt::Display for InvalidJsonEventReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventCountNotRepresentable { event_count } => {
                write!(f, "event count {event_count} cannot fit the wire counter")
            }
            Self::RetainedCountMismatch { retained, events } => {
                write!(
                    f,
                    "retained count {retained} differs from event count {events}"
                )
            }
            Self::DisabledHasEvents { events } => {
                write!(f, "disabled capture contains {events} retained events")
            }
            Self::DisabledHasBytes { bytes } => {
                write!(f, "disabled capture reports {bytes} JSON array bytes")
            }
            Self::DisabledSnapshotIsNotEmpty => {
                f.write_str("disabled capture does not carry the empty JSON array")
            }
            Self::DisabledHasEnabledStop => {
                f.write_str("disabled capture has an enabled-only stop reason")
            }
            Self::InvalidArrayLimit { max_array_bytes } => write!(
                f,
                "JSON array limit {max_array_bytes} cannot hold the empty array"
            ),
            Self::SnapshotIsNotArray => f.write_str("retained JSON snapshot is not an array"),
            Self::SnapshotLengthNotRepresentable { bytes } => {
                write!(
                    f,
                    "JSON snapshot length {bytes} cannot fit the wire counter"
                )
            }
            Self::SnapshotIsNotUtf8 => f.write_str("retained JSON snapshot is not valid UTF-8"),
            Self::SnapshotEncodingFailure(kind) => {
                write!(f, "retained JSON snapshot failed validation: {kind}")
            }
            Self::JsonByteCountMismatch { recorded, measured } => write!(
                f,
                "recorded JSON byte count {recorded} differs from snapshot count {measured}"
            ),
            Self::JsonArrayExceedsLimit { bytes, limit } => write!(
                f,
                "JSON snapshot uses {bytes} bytes above the {limit} byte limit"
            ),
            Self::StopAccountingMismatch => {
                f.write_str("stop reason does not agree with projection accounting")
            }
        }
    }
}

impl core::error::Error for InvalidJsonEventReport {}
