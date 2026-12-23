// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;
use alloc::string::ToString as _;
use alloc::vec::Vec;

#[derive(Default)]
struct Collector {
    accepted: u64,
    rejected: bool,
}

impl Sink<u32> for Collector {
    fn retain(&mut self, _value: &u32) -> bool {
        if self.rejected {
            false
        } else {
            self.accepted += 1;
            true
        }
    }
}

#[derive(Default)]
struct CountingSink {
    calls: u64,
}

#[derive(Debug, Eq, PartialEq)]
struct CanonicalError(u32);

struct RecordingCanonical {
    events: Vec<(u64, u32)>,
    fail_at: Option<u64>,
    fail_finish: bool,
}

impl CanonicalSink<u32> for RecordingCanonical {
    type Error = CanonicalError;
    type Receipt = Vec<(u64, u32)>;
    type Abort = Vec<(u64, u32)>;

    fn append(&mut self, ordinal: u64, event: &u32) -> Result<(), Self::Error> {
        if self.fail_at == Some(ordinal) {
            return Err(CanonicalError(*event));
        }
        self.events.push((ordinal, *event));
        Ok(())
    }

    fn finish(self) -> CanonicalTerminal<Self::Receipt, Self::Abort, Self::Error> {
        if self.fail_finish {
            CanonicalTerminal::Incomplete {
                partial: self.events,
                error: CanonicalError(99),
            }
        } else {
            CanonicalTerminal::Complete(self.events)
        }
    }

    fn abort(self) -> Self::Abort {
        self.events
    }
}

#[derive(Default)]
struct SecondaryCalls {
    calls: u32,
}

#[derive(Default)]
struct RecordingProjection {
    events: Vec<(u64, u32)>,
}

impl Projection<u32> for RecordingProjection {
    type Receipt = Vec<(u64, u32)>;

    fn observe(&mut self, ordinal: u64, event: &u32) {
        self.events.push((ordinal, *event));
    }

    fn finish(self) -> Self::Receipt {
        self.events
    }
}

struct BufferedCanonical {
    events: Vec<(u64, u32)>,
    pending: Vec<(u64, u32)>,
    chunk_size: usize,
}

#[expect(
    clippy::expect_used,
    reason = "generated test sizes are deliberately bounded below u64::MAX"
)]
fn ordinal(value: usize) -> u64 {
    value.try_into().expect("bounded test index fits u64")
}

impl BufferedCanonical {
    fn flush(&mut self) {
        self.events.append(&mut self.pending);
    }
}

impl CanonicalSink<u32> for BufferedCanonical {
    type Error = CanonicalError;
    type Receipt = Vec<(u64, u32)>;
    type Abort = Vec<(u64, u32)>;

    fn append(&mut self, ordinal: u64, event: &u32) -> Result<(), Self::Error> {
        self.pending.push((ordinal, *event));
        if self.pending.len() >= self.chunk_size {
            self.flush();
        }
        Ok(())
    }

    fn finish(mut self) -> CanonicalTerminal<Self::Receipt, Self::Abort, Self::Error> {
        self.flush();
        CanonicalTerminal::Complete(self.events)
    }

    fn abort(self) -> Self::Abort {
        let mut events = self.events;
        events.extend(self.pending);
        events
    }
}

impl Sink<u32> for SecondaryCalls {
    fn retain(&mut self, _value: &u32) -> bool {
        self.calls += 1;
        true
    }
}

impl Sink<u32> for CountingSink {
    fn retain(&mut self, _value: &u32) -> bool {
        self.calls += 1;
        true
    }
}

#[test]
fn zero_capacity_is_capacity_incomplete() {
    let mut sink = BoundedSink::new(Collector::default(), 0);
    assert_eq!(sink.observe(&1), Ok(()));
    assert_eq!(sink.observe(&2), Ok(()));
    let accounting = sink.accounting();
    assert_eq!(accounting.observed(), 2);
    assert_eq!(accounting.retained(), 0);
    assert_eq!(accounting.omitted(), 2);
    assert_eq!(
        accounting.disposition(),
        SinkDisposition::IncompleteCapacity
    );
    assert!(accounting.conserves_observations());
}

#[test]
fn rejection_is_not_capacity_exhaustion() {
    let mut sink = BoundedSink::new(
        Collector {
            rejected: true,
            ..Collector::default()
        },
        2,
    );
    assert_eq!(sink.observe(&1), Ok(()));
    let accounting = sink.accounting();
    assert_eq!(
        accounting.disposition(),
        SinkDisposition::IncompleteRejected
    );
    assert_eq!(accounting.omitted(), 1);
    assert!(accounting.conserves_observations());
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "a failed accounting transition invalidates this KAT"
)]
fn capacity_and_rejection_are_distinct_and_composable() {
    let mut accounting = SinkAccounting::new();
    accounting
        .record(RetentionOutcome::Rejected)
        .expect("count");
    accounting
        .record(RetentionOutcome::CapacityExhausted)
        .expect("count");
    assert_eq!(
        accounting.disposition(),
        SinkDisposition::IncompleteCapacityAndRejected
    );
    assert!(accounting.conserves_observations());
}

#[test]
fn append_survives_secondary_rejection() {
    let mut recorder = AppendOnlyRecorder::new(
        Collector {
            rejected: true,
            ..Collector::default()
        },
        8,
    );
    assert_eq!(recorder.append(11), Ok(()));
    assert_eq!(recorder.append(22), Ok(()));
    assert_eq!(recorder.events(), &[11, 22]);
    assert_eq!(recorder.accounting().retained(), 0);
    assert_eq!(recorder.accounting().omitted(), 2);
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "the maximum reconciled counters are the overflow fixture"
)]
fn overflow_is_a_testable_terminal_transition() {
    let mut accounting =
        SinkAccounting::try_from_counts(u64::MAX, u64::MAX, 0, SinkDisposition::Complete)
            .expect("sum");
    let error = accounting
        .record(RetentionOutcome::Retained)
        .expect_err("overflow");
    assert_eq!(error, AccountingOverflow);
    assert_eq!(
        accounting.disposition(),
        SinkDisposition::IncompleteAccountingOverflow
    );
    assert!(!accounting.is_representable());
}

#[test]
fn invalid_accounting_reports_each_invariant_class() {
    assert_eq!(
        SinkAccounting::try_from_counts(1, 0, 1, SinkDisposition::Complete),
        Err(InvalidAccounting::CompleteWithOmissions)
    );
    assert_eq!(
        SinkAccounting::try_from_counts(0, 0, 0, SinkDisposition::IncompleteRejected),
        Err(InvalidAccounting::IncompleteWithoutOmissions)
    );
    assert_eq!(
        SinkAccounting::try_from_counts(1, 0, 1, SinkDisposition::IncompleteCapacityAndRejected,),
        Err(InvalidAccounting::MixedDispositionNeedsTwoOmissions)
    );
    assert_eq!(
        SinkAccounting::try_from_counts(2, 0, 1, SinkDisposition::IncompleteRejected),
        Err(InvalidAccounting::NonconservingCounters)
    );
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "the maximum reconciled counters are the overflow fixture"
)]
fn append_survives_overflow_and_does_not_reenter_sink() {
    let accounting = SinkAccounting::try_from_counts(
        u64::MAX,
        u64::MAX - 1,
        1,
        SinkDisposition::IncompleteRejected,
    )
    .expect("sum");
    let mut recorder =
        AppendOnlyRecorder::with_accounting(CountingSink::default(), u64::MAX, accounting);
    assert_eq!(recorder.append(7), Err(AccountingOverflow));
    assert_eq!(recorder.append(8), Err(AccountingOverflow));
    let (events, sink) = recorder.into_parts();
    assert_eq!(events, [7, 8]);
    assert_eq!(sink.into_inner().calls, 0);
}

#[test]
fn owned_vec_preflights_sequence_overflow_before_mutation() {
    let mut recorder = AppendOnlyRecorder::with_prefix_for_tests(CountingSink::default(), u64::MAX);
    assert_eq!(recorder.append(7), Err(AccountingOverflow));
    assert_eq!(recorder.events(), <[u32; 0]>::default());
    let (_, sink) = recorder.into_parts();
    assert_eq!(sink.into_inner().calls, 0);
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "fixed wire KAT failures are test defects"
)]
fn accounting_has_a_stable_serde_wire() {
    let accounting =
        SinkAccounting::try_from_counts(3, 1, 2, SinkDisposition::IncompleteRejected).expect("sum");
    let encoded = serde_json::to_string(&accounting).expect("serialize");
    assert_eq!(
        encoded,
        r#"{"observed":3,"retained":1,"omitted":2,"disposition":"incomplete-rejected"}"#
    );
    let decoded: SinkAccounting = serde_json::from_str(&encoded).expect("deserialize");
    assert_eq!(decoded, accounting);
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "the malformed wire must surface the typed constructor error"
)]
fn malformed_wire_is_rejected() {
    let result: Result<SinkAccounting, _> =
        serde_json::from_str(r#"{"observed":4,"retained":3,"omitted":1,"disposition":"complete"}"#);
    let error = result.expect_err("inconsistent accounting must be rejected");
    assert!(
        error
            .to_string()
            .contains("complete accounting cannot contain omissions")
    );
}

#[test]
#[expect(
    clippy::expect_used,
    reason = "unknown wire fields must be rejected by the deserializer"
)]
fn unknown_wire_fields_are_rejected() {
    let result: Result<SinkAccounting, _> = serde_json::from_str(
        r#"{"observed":0,"retained":0,"omitted":0,"disposition":"complete","extra":true}"#,
    );
    let error = result.expect_err("unknown accounting fields must be rejected");
    assert!(error.to_string().contains("unknown field"));
}

#[test]
fn canonical_writer_assigns_ordinals_and_finishes() {
    let mut writer = CanonicalWriter::new(
        RecordingCanonical {
            events: Vec::new(),
            fail_at: None,
            fail_finish: false,
        },
        BoundedSink::new(SecondaryCalls::default(), 8),
    );
    assert_eq!(writer.append(&11), AppendStatus::Open);
    assert_eq!(writer.append(&22), AppendStatus::Open);
    let terminal = writer.finish();
    assert!(matches!(terminal, TerminalReceipt::Complete(_)));
    let TerminalReceipt::Complete(receipt) = terminal else {
        return;
    };
    assert_eq!(receipt.attempted(), 2);
    assert_eq!(receipt.written(), 2);
    assert_eq!(receipt.projection().accounting().retained(), 2);
    let (canonical, projection) = receipt.into_parts();
    assert_eq!(canonical, [(0, 11), (1, 22)]);
    assert_eq!(projection.into_inner().calls, 2);
}

#[test]
fn secondary_loss_does_not_change_canonical_completeness() {
    let mut writer = CanonicalWriter::new(
        RecordingCanonical {
            events: Vec::new(),
            fail_at: None,
            fail_finish: false,
        },
        BoundedSink::new(
            Collector {
                rejected: true,
                ..Collector::default()
            },
            8,
        ),
    );
    assert_eq!(writer.append(&11), AppendStatus::Open);
    let terminal = writer.finish();
    let TerminalReceipt::Complete(receipt) = terminal else {
        return;
    };
    assert_eq!(receipt.written(), 1);
    assert_eq!(
        receipt.projection().accounting().disposition(),
        SinkDisposition::IncompleteRejected
    );
    let (canonical, projection) = receipt.into_parts();
    assert_eq!(canonical, [(0, 11)]);
    assert_eq!(projection.accounting().retained(), 0);
}

#[test]
fn canonical_failure_is_stored_and_blocks_secondary_and_later_appends() {
    let mut writer = CanonicalWriter::new(
        RecordingCanonical {
            events: Vec::new(),
            fail_at: Some(1),
            fail_finish: false,
        },
        BoundedSink::new(SecondaryCalls::default(), 8),
    );
    assert_eq!(writer.append(&11), AppendStatus::Open);
    assert_eq!(writer.append(&22), AppendStatus::Closed);
    assert_eq!(writer.append(&33), AppendStatus::Closed);
    let terminal = writer.finish();
    assert!(matches!(terminal, TerminalReceipt::Incomplete(_)));
    let TerminalReceipt::Incomplete(receipt) = terminal else {
        return;
    };
    assert_eq!(receipt.attempted(), 2);
    assert_eq!(receipt.written(), 1);
    assert_eq!(receipt.first_unwritten_ordinal(), Some(1));
    assert_eq!(receipt.canonical(), &[(0, 11)]);
    assert_eq!(
        receipt.failure(),
        &CanonicalFailure::Append(CanonicalError(22))
    );
    assert_eq!(receipt.projection().accounting().observed(), 1);
}

#[test]
fn canonical_finalization_failure_cannot_claim_complete() {
    let mut writer = CanonicalWriter::new(
        RecordingCanonical {
            events: Vec::new(),
            fail_at: None,
            fail_finish: true,
        },
        BoundedSink::new(SecondaryCalls::default(), 8),
    );
    assert_eq!(writer.append(&11), AppendStatus::Open);
    let terminal = writer.finish();
    assert!(matches!(terminal, TerminalReceipt::Incomplete(_)));
    let TerminalReceipt::Incomplete(receipt) = terminal else {
        return;
    };
    assert_eq!(receipt.attempted(), 1);
    assert_eq!(receipt.written(), 1);
    assert_eq!(receipt.first_unwritten_ordinal(), None);
    assert_eq!(receipt.canonical(), &[(0, 11)]);
    let (canonical, projection, failure) = receipt.into_parts();
    assert_eq!(canonical, [(0, 11)]);
    assert_eq!(projection.into_inner().calls, 1);
    assert_eq!(failure, CanonicalFailure::Finalize(CanonicalError(99)));
}

#[test]
fn canonical_failure_does_not_change_producer_result() {
    let mut writer = CanonicalWriter::new(
        RecordingCanonical {
            events: Vec::new(),
            fail_at: Some(0),
            fail_finish: false,
        },
        BoundedSink::new(SecondaryCalls::default(), 8),
    );
    let mut producer_sum = 0;
    for event in [3, 5, 7] {
        producer_sum += event;
        let _status: AppendStatus = writer.append(&event);
    }
    assert_eq!(producer_sum, 15);
    let terminal = writer.finish();
    assert!(matches!(terminal, TerminalReceipt::Incomplete(_)));
    let TerminalReceipt::Incomplete(receipt) = terminal else {
        return;
    };
    assert_eq!(receipt.attempted(), 1);
    assert_eq!(receipt.written(), 0);
}

#[path = "tests_laws.rs"]
mod laws;
