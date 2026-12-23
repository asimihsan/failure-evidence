// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! `#[evidence(context)]` inside a variant, honoured exactly as it is on a
//! struct. Without this, widening the guard to enums would make genuine prose
//! unrepresentable in the shape causes are actually written in -- which would
//! trade one silent gap for a wall the author can only get past by lying.

use evidence_schema::{Evidence, Operand, Symbol};

#[derive(Debug, Operand)]
struct TerminalId(u32);

#[derive(Debug, Evidence)]
enum Reason {
    /// Prose beside an operand, in a named-field variant.
    Rejected {
        terminal: TerminalId,
        #[evidence(context)]
        explanation: String,
    },
    /// Prose beside an operand, in a positional variant.
    Missing(Symbol, #[evidence(context)] String),
}

fn main() {}
