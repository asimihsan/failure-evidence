// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::SinkDisposition;
use alloc::borrow::ToOwned as _;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::string::ToString as _;
use alloc::{vec, vec::Vec};
use core::cell::Cell;
use core::num::NonZeroU64;
use proptest::prelude::*;
use serde::Serializer;
use serde::ser::SerializeSeq as _;
use std::io::Cursor;

mod bulk_tests;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct NeutralEvent {
    text: String,
    ordinal: u64,
}

#[derive(Debug, Eq, PartialEq)]
struct FailingEvent;

impl Serialize for FailingEvent {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut sequence = serializer.serialize_seq(Some(2))?;
        sequence.serialize_element(&"partial item")?;
        Err(serde::ser::Error::custom("injected serialization failure"))
    }
}

struct ChangingEvent {
    value: Cell<u8>,
    serialization_calls: Rc<Cell<u8>>,
}

struct RejectDeserialization;

impl<'de> Deserialize<'de> for RejectDeserialization {
    fn deserialize<D>(_deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Err(serde::de::Error::custom("typed event deserializer ran"))
    }
}

impl Serialize for ChangingEvent {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let value = self.value.get();
        self.value.set(value.saturating_add(1));
        self.serialization_calls
            .set(self.serialization_calls.get().saturating_add(1));
        serializer.serialize_u8(value)
    }
}

impl<'de> Deserialize<'de> for ChangingEvent {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = u8::deserialize(deserializer)?;
        Ok(Self {
            value: Cell::new(value),
            serialization_calls: Rc::new(Cell::new(0)),
        })
    }
}

fn json_bytes<T: Serialize>(value: &T) -> u64 {
    serde_json::to_vec(value).map_or(0, |bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX))
}

#[expect(
    clippy::expect_used,
    reason = "an invalid terminal report means the collector violated the law under test"
)]
fn finish<E: Serialize>(projection: JsonEventProjection<E>) -> JsonEventProjectionReport<E> {
    projection
        .finish()
        .expect("collector builds a valid report")
}

#[test]
fn disabled_projection_counts_without_constructing_events() {
    let mut projection = JsonEventProjection::<NeutralEvent>::disabled();
    assert!(!projection.is_accepting());
    let mut factory_calls = 0_u8;
    for _ in 0_i32..3_i32 {
        assert_eq!(
            projection.offer_lazy(|| {
                factory_calls += 1;
                NeutralEvent {
                    text: "unused".to_owned(),
                    ordinal: 0,
                }
            }),
            JsonEventOfferStatus::Omitted
        );
    }
    assert_eq!(factory_calls, 0);
    let report = finish(projection);
    assert!(!report.is_complete());
    assert_eq!(report.events(), &[]);
    assert_eq!(report.json_array_bytes(), 0);
    assert_eq!(report.accounting().observed(), 3);
    assert_eq!(report.accounting().retained(), 0);
    assert_eq!(report.accounting().omitted(), 3);
    assert_eq!(
        report.accounting().disposition(),
        SinkDisposition::IncompleteCapacity
    );
}

#[test]
fn byte_limit_keeps_a_complete_prefix_and_skips_later_factories() {
    let first = NeutralEvent {
        text: "quote \" slash \\ line\n snowman \u{2603}".to_owned(),
        ordinal: 1,
    };
    let first_array = vec![first.clone()];
    let retained_bytes = json_bytes(&first_array);
    let limit = retained_bytes + 2;
    let mut projection = JsonEventProjection::bounded(limit)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    assert!(projection.is_accepting());
    let mut factory_calls = 0_u8;
    assert_eq!(
        projection.offer_lazy(|| {
            factory_calls += 1;
            first.clone()
        }),
        JsonEventOfferStatus::Retained
    );
    assert_eq!(
        projection.offer_lazy(|| {
            factory_calls += 1;
            NeutralEvent {
                text: "a longer event that cannot fit".to_owned(),
                ordinal: 2,
            }
        }),
        JsonEventOfferStatus::Omitted
    );
    assert!(!projection.is_accepting());
    assert_eq!(
        projection.offer_lazy(|| {
            factory_calls += 1;
            NeutralEvent {
                text: "must not be constructed".to_owned(),
                ordinal: 3,
            }
        }),
        JsonEventOfferStatus::Omitted
    );
    assert_eq!(factory_calls, 2);

    let report = finish(projection);
    assert_eq!(report.events(), first_array.as_slice());
    assert_eq!(report.json_array_bytes(), retained_bytes);
    assert_eq!(report.accounting().observed(), 3);
    assert_eq!(report.accounting().retained(), 1);
    assert_eq!(report.accounting().omitted(), 2);
    assert_eq!(report.stop(), Some(JsonEventProjectionStop::ByteLimit));
    assert!(!report.is_complete());
}

#[test]
fn report_round_trip_uses_immutable_bytes_from_admission() {
    let serialization_calls = Rc::new(Cell::new(0_u8));
    let event = ChangingEvent {
        value: Cell::new(9),
        serialization_calls: Rc::clone(&serialization_calls),
    };
    let mut projection = JsonEventProjection::bounded(3)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    assert_eq!(
        projection.offer_lazy(|| event),
        JsonEventOfferStatus::Retained
    );
    assert_eq!(serialization_calls.get(), 1);

    let report = finish(projection);
    assert_eq!(serialization_calls.get(), 1);
    assert_eq!(report.json_array_bytes(), 3);
    assert_eq!(report.accounting().retained(), 1);

    let encoded = serde_json::to_vec(&report).unwrap_or_default();
    assert_eq!(serialization_calls.get(), 1);
    assert!(
        serde_json::from_slice::<serde_json::Value>(&encoded)
            .is_ok_and(|wire| { wire["events"] == serde_json::json!([9_i32]) })
    );
    let decoded = serde_json::from_slice::<JsonEventProjectionReport<ChangingEvent>>(&encoded)
        .unwrap_or_else(|_error| finish(JsonEventProjection::<ChangingEvent>::disabled()));
    assert_eq!(decoded.events()[0].value.get(), 9);
    assert_eq!(decoded.json_array_bytes(), 3);
    assert_eq!(serialization_calls.get(), 1);
}

#[test]
fn owned_deserialization_paths_preserve_immutable_admission() {
    let serialization_calls = Rc::new(Cell::new(0_u8));
    let event = ChangingEvent {
        value: Cell::new(9),
        serialization_calls: Rc::clone(&serialization_calls),
    };
    let mut projection = JsonEventProjection::bounded(3)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    assert_eq!(
        projection.offer_lazy(|| event),
        JsonEventOfferStatus::Retained
    );
    let report = finish(projection);
    let encoded = serde_json::to_vec(&report).unwrap_or_default();
    let value = serde_json::from_slice::<serde_json::Value>(&encoded).unwrap_or_default();

    let decoded_from_slice =
        serde_json::from_slice::<JsonEventProjectionReport<ChangingEvent>>(&encoded);
    let decoded_from_reader = serde_json::from_reader::<_, JsonEventProjectionReport<ChangingEvent>>(
        Cursor::new(encoded.as_slice()),
    );
    let decoded_from_value =
        serde_json::from_value::<JsonEventProjectionReport<ChangingEvent>>(value);

    for decoded_result in [decoded_from_slice, decoded_from_reader, decoded_from_value] {
        assert!(decoded_result.is_ok_and(|decoded| {
            decoded.events()[0].value.get() == 9
                && decoded.json_array_bytes() == 3
                && decoded.accounting().retained() == 1
                && decoded.is_complete()
        }));
    }
    assert_eq!(serialization_calls.get(), 1);
}

#[test]
fn tiny_limit_counts_many_offers_after_one_crossing_factory() {
    let mut projection = JsonEventProjection::<NeutralEvent>::bounded(2)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    assert!(projection.is_accepting());
    let mut factory_calls = 0_u16;
    for _ in 0_u16..512_u16 {
        assert_eq!(
            projection.offer_lazy(|| {
                factory_calls += 1;
                NeutralEvent {
                    text: String::from("candidate"),
                    ordinal: 0,
                }
            }),
            JsonEventOfferStatus::Omitted
        );
    }
    assert_eq!(factory_calls, 1);
    assert!(!projection.is_accepting());

    let report = finish(projection);
    assert_eq!(report.events(), []);
    assert_eq!(report.json_array_bytes(), 2);
    assert_eq!(report.accounting().observed(), 512);
    assert_eq!(report.accounting().retained(), 0);
    assert_eq!(report.accounting().omitted(), 512);
    assert_eq!(report.stop(), Some(JsonEventProjectionStop::ByteLimit));
    assert!(!report.is_complete());
}

#[test]
fn report_json_round_trip_validates_array_bytes_and_completeness() {
    let event = NeutralEvent {
        text: "variable \"size\"".to_owned(),
        ordinal: 44,
    };
    let mut projection = JsonEventProjection::bounded(256)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    assert_eq!(
        projection.offer_lazy(|| event.clone()),
        JsonEventOfferStatus::Retained
    );
    let report = finish(projection);
    assert!(report.is_complete());
    assert_eq!(report.json_array_bytes(), json_bytes(&report.events()));

    let encoded = serde_json::to_vec(&report).unwrap_or_default();
    assert!(
        serde_json::from_slice::<JsonEventProjectionReport<NeutralEvent>>(&encoded)
            .is_ok_and(|decoded| decoded == report && decoded.is_complete())
    );

    let forged_byte_count_rejected = serde_json::from_slice::<serde_json::Value>(&encoded)
        .is_ok_and(|mut forged| {
            forged["json_array_bytes"] = serde_json::json!(report.json_array_bytes() + 1);
            serde_json::to_vec(&forged).is_ok_and(|forged_bytes| {
                serde_json::from_slice::<JsonEventProjectionReport<NeutralEvent>>(&forged_bytes)
                    .is_err()
            })
        });
    assert!(forged_byte_count_rejected);
}

#[test]
fn report_deserialization_checks_snapshot_cap_before_typed_events() {
    let over_limit = r#"{"mode":{"enabled":{"max_array_bytes":2}},"events":[1],"accounting":{"observed":1,"retained":1,"omitted":0,"disposition":"complete"},"json_array_bytes":3,"stop":null}"#;
    let error =
        serde_json::from_str::<JsonEventProjectionReport<RejectDeserialization>>(over_limit)
            .err()
            .map_or_default(|error| error.to_string());
    assert!(error.contains("above the 2 byte limit"));
    assert!(!error.contains("typed event deserializer ran"));
}

#[test]
fn borrowed_slice_reader_preserves_borrowed_event_types_and_snapshot() {
    let encoded = br#"{"mode":{"enabled":{"max_array_bytes":8}},"events":["view"],"accounting":{"observed":1,"retained":1,"omitted":0,"disposition":"complete"},"json_array_bytes":8,"stop":null}"#;
    let decoded = JsonEventProjectionReport::<&str>::from_borrowed_json_slice(encoded);
    assert!(decoded.is_ok_and(|report| {
        report.events() == ["view"]
            && report.json_array_bytes() == 8
            && report.is_complete()
            && serde_json::to_vec(&report).is_ok_and(|serialized| serialized == encoded)
    }));
}

#[test]
fn report_deserialization_rejects_an_erased_stop_reason() {
    let mut projection = JsonEventProjection::bounded(2)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    assert_eq!(
        projection.offer_lazy(|| NeutralEvent {
            text: "does not fit".to_owned(),
            ordinal: 1,
        }),
        JsonEventOfferStatus::Omitted
    );
    let report = finish(projection);
    assert_eq!(report.stop(), Some(JsonEventProjectionStop::ByteLimit));

    let erased_stop_rejected = serde_json::to_value(&report).is_ok_and(|mut forged| {
        forged["stop"] = serde_json::Value::Null;
        serde_json::to_vec(&forged).is_ok_and(|forged_bytes| {
            serde_json::from_slice::<JsonEventProjectionReport<NeutralEvent>>(&forged_bytes)
                .is_err()
        })
    });
    assert!(erased_stop_rejected);
}

#[test]
fn serializer_failure_is_distinct_and_does_not_leak_partial_event() {
    let mut projection = JsonEventProjection::bounded(64)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    let mut factory_calls = 0_u8;
    assert_eq!(
        projection.offer_lazy(|| {
            factory_calls += 1;
            FailingEvent
        }),
        JsonEventOfferStatus::Omitted
    );
    assert_eq!(
        projection.offer_lazy(|| {
            factory_calls += 1;
            FailingEvent
        }),
        JsonEventOfferStatus::Omitted
    );
    assert_eq!(factory_calls, 1);
    let report = finish(projection);
    assert_eq!(report.events(), []);
    assert_eq!(report.json_array_bytes(), 2);
    assert_eq!(report.accounting().observed(), 2);
    assert_eq!(report.accounting().retained(), 0);
    assert_eq!(report.accounting().omitted(), 2);
    assert_eq!(
        report.accounting().disposition(),
        SinkDisposition::IncompleteRejected
    );
    assert_eq!(
        report.stop(),
        Some(JsonEventProjectionStop::EncodingFailure(
            JsonEncodingFailure {
                kind: JsonEncodingFailureKind::Data
            }
        ))
    );
    assert!(!report.is_complete());
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "the reconciled maximum counters are the accounting overflow fixture"
)]
fn counter_overflow_is_typed_and_preserves_last_representable_counts() {
    let accounting =
        SinkAccounting::try_from_counts(u64::MAX, 0, u64::MAX, SinkDisposition::IncompleteCapacity)
            .expect("fixture counters conserve observations");
    let mut projection = JsonEventProjection::with_accounting_for_test(
        JsonEventProjectionMode::Disabled,
        accounting,
    );
    assert!(!projection.is_accepting());
    let mut factory_calls = 0_u8;
    assert_eq!(
        projection.offer_lazy(|| {
            factory_calls += 1;
            NeutralEvent {
                text: "not built".to_owned(),
                ordinal: 1,
            }
        }),
        JsonEventOfferStatus::AccountingOverflow
    );
    assert_eq!(factory_calls, 0);
    let report = finish(projection);
    assert_eq!(report.accounting().observed(), u64::MAX);
    assert_eq!(report.accounting().retained(), 0);
    assert_eq!(report.accounting().omitted(), u64::MAX);
    assert_eq!(
        report.accounting().disposition(),
        SinkDisposition::IncompleteAccountingOverflow
    );
    assert_eq!(
        report.stop(),
        Some(JsonEventProjectionStop::AccountingOverflow)
    );
    assert!(!report.is_complete());
}

#[test]
fn enabled_limit_must_hold_the_empty_array() {
    for max_array_bytes in [0, 1] {
        assert!(matches!(
            JsonEventProjection::<NeutralEvent>::bounded(max_array_bytes),
            Err(JsonProjectionLimitError { max_array_bytes: actual }) if actual == max_array_bytes
        ));
    }
    let projection = JsonEventProjection::<NeutralEvent>::bounded(2)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::<NeutralEvent>::disabled());
    let report = finish(projection);
    assert!(report.is_complete() && report.json_array_bytes() == 2);
}

proptest! {
    #[test]
    fn generated_variable_size_events_retain_only_the_exact_prefix(
        events in prop::collection::vec("[ -~\\x{2603}]{0,30}", 0_usize..20_usize),
        limit in 2_u64..512,
    ) {
        let mut expected = Vec::new();
        for event in &events {
            let mut candidate = expected.clone();
            candidate.push(event.clone());
            let candidate_bytes = serde_json::to_vec(&candidate)
                .map_err(|error| TestCaseError::fail(error.to_string()))?;
            if u64::try_from(candidate_bytes.len()).unwrap_or(u64::MAX) > limit {
                break;
            }
            expected.push(event.clone());
        }

        let mut projection = JsonEventProjection::bounded(limit)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        for event in &events {
            let _status = projection.offer_lazy(|| event.clone());
        }
        let report = projection
            .finish()
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        let expected_bytes = serde_json::to_vec(&expected)
            .map_err(|error| TestCaseError::fail(error.to_string()))?;
        prop_assert_eq!(report.events(), expected.as_slice());
        prop_assert_eq!(report.json_array_bytes(), u64::try_from(expected_bytes.len()).unwrap_or(u64::MAX));
        prop_assert!(report.json_array_bytes() <= limit);
        prop_assert_eq!(report.accounting().observed(), u64::try_from(events.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(report.accounting().retained(), u64::try_from(expected.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(report.accounting().omitted(), u64::try_from(events.len() - expected.len()).unwrap_or(u64::MAX));
        prop_assert_eq!(report.is_complete(), events.len() == expected.len());
    }
}
