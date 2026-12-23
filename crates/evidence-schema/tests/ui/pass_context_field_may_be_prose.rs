// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The negative control for `fail_string_operand_field`: the same `String`
//! fields, declared as context. Prose is sometimes genuinely the right thing to
//! record; requiring it to say so is what keeps it out of an operand's place.

use evidence_schema::{Evidence, Operand, Symbol};

#[derive(Debug, Operand)]
struct TerminalId(u32);

/// An identity is an interned slot, not a spelling.
#[derive(Debug, Evidence)]
struct Found {
    terminal: TerminalId,
    subject_slot: Symbol,
    #[evidence(context)]
    subject: String,
    #[evidence(context)]
    causes: Vec<String>,
}

fn main() {}
