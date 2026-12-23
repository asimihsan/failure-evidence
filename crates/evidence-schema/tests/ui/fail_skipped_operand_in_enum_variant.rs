// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! `fail_skipped_operand`, in a variant. The serde-suppression refusal had the
//! same blind spot as the `Operand` obligation, from the same cause: the walk
//! read a struct's fields and returned success for every other shape.

use evidence_schema::{Evidence, Operand};
use serde::Serialize;

#[derive(Debug, Serialize, Operand)]
struct TerminalId(u32);

#[derive(Debug, Serialize, Evidence)]
enum Reason {
    Rejected {
        terminal: TerminalId,
        #[serde(skip)]
        attempted: u64,
    },
}

fn main() {}
