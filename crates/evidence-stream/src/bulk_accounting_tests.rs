// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
#[expect(
    clippy::expect_used,
    reason = "the conservation fixtures and multiplicities are fixed and valid"
)]
fn bulk_accounting_matches_repeated_single_observations() {
    let starting_states = [
        SinkAccounting::new(),
        SinkAccounting::try_from_counts(3, 1, 2, SinkDisposition::IncompleteCapacity)
            .expect("capacity fixture conserves observations"),
        SinkAccounting::try_from_counts(3, 1, 2, SinkDisposition::IncompleteRejected)
            .expect("rejection fixture conserves observations"),
        SinkAccounting::try_from_counts(4, 2, 2, SinkDisposition::IncompleteCapacityAndRejected)
            .expect("mixed fixture conserves observations"),
        SinkAccounting::try_from_counts(u64::MAX - 2, u64::MAX - 2, 0, SinkDisposition::Complete)
            .expect("near-limit complete fixture conserves observations"),
        SinkAccounting::try_from_counts(
            u64::MAX - 2,
            0,
            u64::MAX - 2,
            SinkDisposition::IncompleteCapacity,
        )
        .expect("near-limit capacity fixture conserves observations"),
        SinkAccounting::try_from_counts(
            u64::MAX - 2,
            0,
            u64::MAX - 2,
            SinkDisposition::IncompleteRejected,
        )
        .expect("near-limit rejection fixture conserves observations"),
        SinkAccounting::try_from_counts(
            u64::MAX - 2,
            0,
            u64::MAX - 2,
            SinkDisposition::IncompleteCapacityAndRejected,
        )
        .expect("near-limit mixed fixture conserves observations"),
    ];
    let outcomes = [
        RetentionOutcome::Retained,
        RetentionOutcome::CapacityExhausted,
        RetentionOutcome::Rejected,
    ];

    for initial in starting_states {
        for outcome in outcomes {
            for count in [1_u64, 2, 4] {
                let mut repeated = initial;
                let mut repeated_result = Ok(());
                for _ in 0_u64..count {
                    repeated_result = repeated.record(outcome);
                }

                let mut batched = initial;
                let batch_result = batched.record_many(
                    outcome,
                    NonZeroU64::new(count).expect("fixed multiplicity is positive"),
                );
                assert_eq!(batched, repeated);
                assert_eq!(batch_result, repeated_result);
            }
        }
    }
}
