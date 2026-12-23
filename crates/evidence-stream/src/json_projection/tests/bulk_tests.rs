// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use core::fmt::Debug;

use super::*;

#[derive(Debug, Eq, PartialEq, serde::Serialize)]
struct MoveOnlyEvent(u8);

#[expect(
    clippy::expect_used,
    reason = "all bulk-law multiplicities are fixed positive fixtures"
)]
fn offer_count(count: u64) -> NonZeroU64 {
    NonZeroU64::new(count).expect("fixture multiplicity is positive")
}

#[test]
fn report_transfers_owned_events_without_a_clone_bound() {
    let mut projection = JsonEventProjection::<MoveOnlyEvent>::bounded(16)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    assert_eq!(
        projection.offer_lazy(|| MoveOnlyEvent(7)),
        JsonEventOfferStatus::Retained
    );

    let events = finish(projection).into_events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0], MoveOnlyEvent(7));
}

#[expect(
    clippy::expect_used,
    reason = "near-maximum conservation fixtures must be valid to exercise overflow"
)]
fn near_overflow_accounting(disposition: SinkDisposition) -> SinkAccounting {
    SinkAccounting::try_from_counts(u64::MAX - 2, 0, u64::MAX - 2, disposition)
        .expect("fixture counters conserve observations")
}

fn assert_stopped_projection_overflow<E, F>(
    mut repeated: JsonEventProjection<E>,
    mut bulk: JsonEventProjection<E>,
    expected_stop: JsonEventProjectionStop,
    mut make_event: F,
) where
    E: Serialize + Debug + PartialEq,
    F: FnMut() -> E,
{
    let mut factory_calls = 0_u8;
    let mut statuses = Vec::new();
    for _ in 0_u8..4_u8 {
        statuses.push(repeated.offer_lazy(|| {
            factory_calls += 1;
            make_event()
        }));
    }
    assert_eq!(
        statuses,
        [
            JsonEventOfferStatus::Omitted,
            JsonEventOfferStatus::AccountingOverflow,
            JsonEventOfferStatus::AccountingOverflow,
            JsonEventOfferStatus::AccountingOverflow,
        ]
    );
    assert_eq!(factory_calls, 0);
    let repeated_report = finish(repeated);

    assert_eq!(
        bulk.omit_many_after_stop(offer_count(4)),
        Err(JsonEventBulkOmissionError::AccountingOverflow)
    );
    let bulk_report = finish(bulk);
    assert_eq!(bulk_report, repeated_report);
    assert_eq!(bulk_report.stop(), Some(expected_stop));
    assert_eq!(
        bulk_report.accounting().disposition(),
        SinkDisposition::IncompleteAccountingOverflow
    );
    assert_eq!(bulk_report.accounting().observed(), u64::MAX);
    assert_eq!(bulk_report.accounting().retained(), 0);
    assert_eq!(bulk_report.accounting().omitted(), u64::MAX);
}

#[test]
fn bulk_omission_matches_repeated_offers_after_byte_limit() {
    let mut repeated = JsonEventProjection::<NeutralEvent>::bounded(2)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    let mut repeated_factory_calls = 0_u16;
    assert_eq!(
        repeated.offer_lazy(|| {
            repeated_factory_calls += 1;
            NeutralEvent {
                text: String::from("crossing event"),
                ordinal: 0,
            }
        }),
        JsonEventOfferStatus::Omitted
    );
    for _ in 0_u16..512_u16 {
        assert_eq!(
            repeated.offer_lazy(|| {
                repeated_factory_calls += 1;
                NeutralEvent {
                    text: String::from("must remain lazy"),
                    ordinal: 1,
                }
            }),
            JsonEventOfferStatus::Omitted
        );
    }
    assert_eq!(repeated_factory_calls, 1);
    let repeated_report = finish(repeated);

    let mut bulk = JsonEventProjection::<NeutralEvent>::bounded(2)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    let mut bulk_factory_calls = 0_u8;
    assert_eq!(
        bulk.offer_lazy(|| {
            bulk_factory_calls += 1;
            NeutralEvent {
                text: String::from("crossing event"),
                ordinal: 0,
            }
        }),
        JsonEventOfferStatus::Omitted
    );
    assert_eq!(bulk_factory_calls, 1);
    assert!(!bulk.is_accepting());
    assert_eq!(bulk.omit_many_after_stop(offer_count(512)), Ok(()));
    assert_eq!(finish(bulk), repeated_report);
}

#[test]
fn bulk_omission_is_rejected_while_enabled_projection_is_accepting() {
    let mut attempted = JsonEventProjection::<NeutralEvent>::bounded(64)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    let unchanged = JsonEventProjection::<NeutralEvent>::bounded(64)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    assert!(attempted.is_accepting());
    assert_eq!(
        attempted.omit_many_after_stop(offer_count(3)),
        Err(JsonEventBulkOmissionError::ProjectionNotStopped)
    );
    assert!(attempted.is_accepting());
    assert_eq!(finish(attempted), finish(unchanged));
}

#[test]
fn bulk_disabled_omission_matches_repeated_lazy_offers() {
    let mut repeated = JsonEventProjection::<NeutralEvent>::disabled();
    let mut repeated_factory_calls = 0_u8;
    for _ in 0_u8..17_u8 {
        assert_eq!(
            repeated.offer_lazy(|| {
                repeated_factory_calls += 1;
                NeutralEvent {
                    text: String::from("not built"),
                    ordinal: 0,
                }
            }),
            JsonEventOfferStatus::Omitted
        );
    }
    let repeated_report = finish(repeated);

    let mut bulk = JsonEventProjection::<NeutralEvent>::disabled();
    assert_eq!(bulk.omit_many_after_stop(offer_count(17)), Ok(()));
    assert_eq!(repeated_factory_calls, 0);
    assert_eq!(finish(bulk), repeated_report);
}

#[test]
fn bulk_rejection_matches_repeated_offers_after_encoding_failure() {
    let mut repeated = JsonEventProjection::<FailingEvent>::bounded(64)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    let mut repeated_factory_calls = 0_u8;
    assert_eq!(
        repeated.offer_lazy(|| {
            repeated_factory_calls += 1;
            FailingEvent
        }),
        JsonEventOfferStatus::Omitted
    );
    for _ in 0_u8..5_u8 {
        assert_eq!(
            repeated.offer_lazy(|| {
                repeated_factory_calls += 1;
                FailingEvent
            }),
            JsonEventOfferStatus::Omitted
        );
    }
    assert_eq!(repeated_factory_calls, 1);
    let repeated_report = finish(repeated);

    let mut bulk = JsonEventProjection::<FailingEvent>::bounded(64)
        .unwrap_or_else(|_invalid_limit| JsonEventProjection::disabled());
    let mut bulk_factory_calls = 0_u8;
    assert_eq!(
        bulk.offer_lazy(|| {
            bulk_factory_calls += 1;
            FailingEvent
        }),
        JsonEventOfferStatus::Omitted
    );
    assert_eq!(bulk_factory_calls, 1);
    assert_eq!(bulk.omit_many_after_stop(offer_count(5)), Ok(()));
    assert_eq!(finish(bulk), repeated_report);
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "near-maximum checked counters are the exact overflow boundary fixture"
)]
fn bulk_omission_matches_repeated_offers_through_counter_overflow() {
    let initial = SinkAccounting::try_from_counts(
        u64::MAX - 2,
        0,
        u64::MAX - 2,
        SinkDisposition::IncompleteCapacity,
    )
    .expect("fixture counters conserve observations");

    let mut repeated = JsonEventProjection::<NeutralEvent>::with_accounting_for_test(
        JsonEventProjectionMode::Disabled,
        initial,
    );
    let mut repeated_statuses = Vec::new();
    for _ in 0_u8..5_u8 {
        repeated_statuses.push(repeated.offer_lazy(|| NeutralEvent {
            text: String::from("not built"),
            ordinal: 0,
        }));
    }
    assert_eq!(
        repeated_statuses,
        [
            JsonEventOfferStatus::Omitted,
            JsonEventOfferStatus::Omitted,
            JsonEventOfferStatus::AccountingOverflow,
            JsonEventOfferStatus::AccountingOverflow,
            JsonEventOfferStatus::AccountingOverflow,
        ]
    );
    let repeated_report = finish(repeated);

    let mut bulk = JsonEventProjection::<NeutralEvent>::with_accounting_for_test(
        JsonEventProjectionMode::Disabled,
        initial,
    );
    assert_eq!(
        bulk.omit_many_after_stop(offer_count(5)),
        Err(JsonEventBulkOmissionError::AccountingOverflow)
    );
    assert_eq!(finish(bulk), repeated_report);
}

#[test]
fn overflow_preserves_byte_limit_stop_as_repeated_offers_do() {
    let repeated_accounting = near_overflow_accounting(SinkDisposition::IncompleteCapacity);
    let bulk_accounting = repeated_accounting;
    let mut repeated = JsonEventProjection::with_accounting_for_test(
        JsonEventProjectionMode::Enabled { max_array_bytes: 2 },
        repeated_accounting,
    );
    let mut bulk = JsonEventProjection::with_accounting_for_test(
        JsonEventProjectionMode::Enabled { max_array_bytes: 2 },
        bulk_accounting,
    );
    for projection in [&mut repeated, &mut bulk] {
        assert_eq!(
            projection.offer_lazy(|| NeutralEvent {
                text: String::from("crossing"),
                ordinal: 1,
            }),
            JsonEventOfferStatus::Omitted
        );
        assert_eq!(projection.stop, Some(JsonEventProjectionStop::ByteLimit));
    }

    assert_stopped_projection_overflow(repeated, bulk, JsonEventProjectionStop::ByteLimit, || {
        NeutralEvent {
            text: String::from("must stay lazy"),
            ordinal: 2,
        }
    });
}

#[test]
fn overflow_preserves_encoding_failure_stop_as_repeated_offers_do() {
    let initial = near_overflow_accounting(SinkDisposition::IncompleteRejected);
    let mut repeated = JsonEventProjection::with_accounting_for_test(
        JsonEventProjectionMode::Enabled {
            max_array_bytes: 64,
        },
        initial,
    );
    let mut bulk = JsonEventProjection::with_accounting_for_test(
        JsonEventProjectionMode::Enabled {
            max_array_bytes: 64,
        },
        initial,
    );
    for projection in [&mut repeated, &mut bulk] {
        assert_eq!(
            projection.offer_lazy(|| FailingEvent),
            JsonEventOfferStatus::Omitted
        );
        assert_eq!(
            projection.stop,
            Some(JsonEventProjectionStop::EncodingFailure(
                JsonEncodingFailure {
                    kind: JsonEncodingFailureKind::Data,
                }
            ))
        );
    }

    assert_stopped_projection_overflow(
        repeated,
        bulk,
        JsonEventProjectionStop::EncodingFailure(JsonEncodingFailure {
            kind: JsonEncodingFailureKind::Data,
        }),
        || FailingEvent,
    );
}
