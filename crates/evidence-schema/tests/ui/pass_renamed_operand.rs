// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The negative control for `fail_skipped_operand`: the same payload, with the
//! same `serde` attributes minus the skip family. Renaming and casing are
//! presentation of an operand rather than its removal, so they must still
//! compile -- otherwise the refusal would be "the derive dislikes serde
//! attributes" rather than the invariant under test.

use evidence_schema::{Evidence, Operand};
use serde::Serialize;

#[derive(Debug, Serialize, Operand)]
struct TerminalId(u32);

#[derive(Debug, Serialize, Operand)]
struct RejectionCause(u32);

#[derive(Debug, Serialize, Evidence)]
#[serde(rename_all = "camelCase")]
struct Found {
    terminal: TerminalId,
    #[serde(rename = "tried")]
    attempted: u64,
    #[serde(default)]
    evaluated: u64,
    causes: Vec<RejectionCause>,
}

fn main() {}
