// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Fixed synthetic work for the private profiling pilot.

use std::io::{self, Write as _};

use evidence_sink::{DecodedDiagnostic, Diagnostic, SerializedDiagnostic};
use serde::Serialize;

const ITERATIONS: u32 = 2048;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, evidence_schema::FailureClass)]
#[evidence(namespace = "cache-failure-class")]
enum CacheFailureClass {
    EntryUnavailable,
}

#[derive(Debug, Serialize, evidence_schema::Evidence)]
struct MissingEntry {
    attempted: u32,
}

#[derive(Debug, Serialize, evidence_schema::FailureCause)]
#[serde(rename_all = "camelCase", tag = "cause", content = "operands")]
#[evidence(class_type = CacheFailureClass, namespace = "cache", separator = "/")]
enum CacheFailure {
    #[evidence(class = EntryUnavailable)]
    MissingEntry(MissingEntry),
}

#[inline(never)]
fn round_trip(index: u32) -> Result<u64, Box<dyn std::error::Error>> {
    let attempted = index % 32 + 1;
    let cause = CacheFailure::MissingEntry(MissingEntry { attempted });
    let record = Diagnostic::of(index, &cause);
    let encoded = serde_json::to_vec(&SerializedDiagnostic::from_diagnostic(&record)?)?;
    let decoded: DecodedDiagnostic = serde_json::from_slice(&encoded)?;

    let matches = decoded.code() == "cache/missing-entry"
        && decoded.class() == "cache-failure-class.entry-unavailable"
        && decoded.subject().as_u64() == Some(u64::from(index));
    let recorded = decoded
        .evidence()
        .operands()
        .and_then(|value| value.get("operands"))
        .and_then(|value| value.get("attempted"))
        .and_then(serde_json::Value::as_u64);
    if !matches || recorded != Some(u64::from(attempted)) {
        return Err("typed diagnostic changed during transport".into());
    }
    Ok(u64::from(attempted))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut attempts = 0;
    for index in 0..ITERATIONS {
        attempts += round_trip(index)?;
    }
    writeln!(
        io::stdout().lock(),
        "typed-round-trip-v1 {ITERATIONS} {attempts}"
    )?;
    Ok(())
}
