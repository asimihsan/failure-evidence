// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! An operand kept off the wire by `serde`. The derive guarantees operands
//! exist; this is how they stop surviving, so it is refused at the definition
//! site rather than observed later by a law.

use evidence_schema::{Evidence, Operand};
use serde::Serialize;

#[derive(Debug, Serialize, Operand)]
struct TerminalId(u32);

#[derive(Debug, Serialize, Operand)]
struct RejectionCause(u32);

#[derive(Debug, Serialize, Evidence)]
struct Found {
    terminal: TerminalId,
    #[serde(skip)]
    attempted: u64,
    #[serde(skip_serializing)]
    evaluated: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    causes: Vec<RejectionCause>,
}

fn main() {}
