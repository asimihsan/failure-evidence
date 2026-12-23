// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for the canonical transition and projection contracts.

use super::*;
use alloc::vec::Vec;
use proptest::prelude::*;

proptest! {
    #[test]
    fn generated_complete_stream_matches_owned_vec(events in prop::collection::vec(0_u32..100, 0..32)) {
        let mut writer = CanonicalWriter::new(
            RecordingCanonical { events: Vec::new(), fail_at: None, fail_finish: false },
            BoundedSink::new(SecondaryCalls::default(), ordinal(events.len()) + 1),
        );
        for event in &events {
            prop_assert_eq!(writer.append(event), AppendStatus::Open);
        }
        let TerminalReceipt::Complete(receipt) = writer.finish() else {
            prop_assert!(false, "a non-failing sink must finish complete");
            return Ok(());
        };
        let (canonical, projection) = receipt.into_parts();
        let expected: Vec<_> = events.iter().enumerate().map(|(index, event)| (ordinal(index), *event)).collect();
        prop_assert_eq!(canonical, expected);
        prop_assert_eq!(projection.accounting().observed(), ordinal(events.len()));

        let mut owned = AppendOnlyRecorder::new(Collector::default(), ordinal(events.len()) + 1);
        for event in events.iter().copied() {
            prop_assert_eq!(owned.append(event), Ok(()));
        }
        prop_assert_eq!(owned.events(), events.as_slice());
    }

    #[test]
    fn generated_failure_cut_preserves_each_prefix(
        events in prop::collection::vec(0_u32..100, 1..24)
    ) {
        for cut in 0..events.len() {
            let mut writer = CanonicalWriter::new(
                RecordingCanonical { events: Vec::new(), fail_at: Some(ordinal(cut)), fail_finish: false },
                RecordingProjection::default(),
            );
            for event in &events {
                let _status: AppendStatus = writer.append(event);
            }
            let TerminalReceipt::Incomplete(receipt) = writer.finish() else {
                prop_assert!(false, "an injected append failure cannot be complete");
                return Ok(());
            };
            prop_assert!(matches!(receipt.failure(), CanonicalFailure::Append(_)));
            prop_assert_eq!(receipt.attempted(), ordinal(cut + 1));
            prop_assert_eq!(receipt.written(), ordinal(cut));
            prop_assert_eq!(receipt.first_unwritten_ordinal(), Some(ordinal(cut)));
            let expected: Vec<_> = events[..cut].iter().enumerate().map(|(index, event)| (ordinal(index), *event)).collect();
            prop_assert_eq!(receipt.canonical(), expected.as_slice());
            prop_assert_eq!(receipt.projection(), &expected);
        }
    }

    #[test]
    fn generated_secondary_accounting_conserves_observations(
        events in prop::collection::vec(0_u32..100, 0..32),
        capacity in 0_u64..32,
    ) {
        let mut sink = BoundedSink::new(Collector::default(), capacity);
        for event in &events {
            prop_assert_eq!(sink.observe(event), Ok(()));
        }
        let accounting = sink.accounting();
        prop_assert_eq!(accounting.observed(), ordinal(events.len()));
        prop_assert_eq!(accounting.retained() + accounting.omitted(), accounting.observed());
    }

    #[test]
    fn generated_buffer_chunks_do_not_change_order(
        events in prop::collection::vec(0_u32..100, 0..32),
        chunk_size in 1_usize..8,
    ) {
        let mut writer = CanonicalWriter::new(
            BufferedCanonical { events: Vec::new(), pending: Vec::new(), chunk_size },
            RecordingProjection::default(),
        );
        for event in &events {
            prop_assert_eq!(writer.append(event), AppendStatus::Open);
        }
        let TerminalReceipt::Complete(receipt) = writer.finish() else {
            prop_assert!(false, "buffered canonical sink must finish complete");
            return Ok(());
        };
        let (canonical, _) = receipt.into_parts();
        let expected: Vec<_> = events.iter().enumerate().map(|(index, event)| (ordinal(index), *event)).collect();
        prop_assert_eq!(canonical, expected);
    }
}
