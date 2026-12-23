// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use serde_json::value::RawValue;

use super::{InvalidJsonEventReport, JsonEventProjectionMode};

pub(super) fn validate_wire_snapshot(
    mode: JsonEventProjectionMode,
    json_array_bytes: u64,
    encoded_events: &RawValue,
) -> Result<(), InvalidJsonEventReport> {
    let snapshot = encoded_events.get();
    if !snapshot.starts_with('[') || !snapshot.ends_with(']') {
        return Err(InvalidJsonEventReport::SnapshotIsNotArray);
    }
    match mode {
        JsonEventProjectionMode::Disabled => {
            if json_array_bytes != 0 {
                return Err(InvalidJsonEventReport::DisabledHasBytes {
                    bytes: json_array_bytes,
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
            let snapshot_bytes = u64::try_from(snapshot.len()).map_err(|_conversion_error| {
                InvalidJsonEventReport::SnapshotLengthNotRepresentable {
                    bytes: snapshot.len(),
                }
            })?;
            if snapshot_bytes > max_array_bytes {
                return Err(InvalidJsonEventReport::JsonArrayExceedsLimit {
                    bytes: snapshot_bytes,
                    limit: max_array_bytes,
                });
            }
            if json_array_bytes != snapshot_bytes {
                return Err(InvalidJsonEventReport::JsonByteCountMismatch {
                    recorded: json_array_bytes,
                    measured: snapshot_bytes,
                });
            }
        }
    }
    Ok(())
}
