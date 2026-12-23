// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The missing negative control, and the reason the guard survived: an evidence
//! payload that is an **enum**. `fail_string_operand_field` pinned the struct
//! case only, so the shape a cause actually uses -- a sum of the ways one thing
//! failed -- had no fixture, and the derive emitted no obligation for it at all.

use evidence_schema::{Evidence, Operand};

#[derive(Debug, Operand)]
struct TerminalId(u32);

/// An alias is the same type inside a variant too.
type NodeId = String;

#[derive(Debug, Evidence)]
enum Reason {
    /// A named field in a variant is an operand.
    Rejected { terminal: TerminalId, subject: String },
    /// So is a positional one.
    Missing(NodeId),
    /// And so is one behind a container.
    Unstamped { references: Vec<String> },
}

fn main() {}
