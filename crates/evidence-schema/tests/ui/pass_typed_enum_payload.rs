// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The negative control for `fail_string_operand_in_enum_variant`: the same
//! enum payload with every variant field typed. The pairing is what proves the
//! refusal comes from the `Operand` obligation and not from the shape.

use evidence_schema::{Evidence, Operand, Symbol};

#[derive(Debug, Operand)]
struct TerminalId(u32);

#[derive(Debug, Evidence)]
enum Reason {
    /// A variant may carry nothing at all; there is then no operand to obligate.
    Absent,
    /// Named fields.
    Rejected { terminal: TerminalId, subject: Symbol },
    /// A positional field.
    Missing(Symbol),
    /// A container of operands.
    Unstamped { references: Vec<Symbol> },
}

fn main() {}
