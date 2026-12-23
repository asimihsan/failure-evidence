// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! A naked `String` inside an evidence payload. The payload *position* was
//! already guarded -- `String` is not `Evidence` -- but a `String` FIELD was
//! not, which is how free text kept reaching an operand's place.

use evidence_schema::{Evidence, Operand};

#[derive(Debug, Operand)]
struct TerminalId(u32);

#[derive(Debug, Evidence)]
struct Found {
    terminal: TerminalId,
    subject: String,
    causes: Vec<String>,
}

/// An alias is the same type, so naming it does not launder it.
type NodeId = String;

/// Nor does a newtype. Wrapping the spelling still ships it on every record;
/// the destination is `Symbol`, an interned slot with a table beside it.
#[derive(Debug, Evidence, Operand)]
struct SubjectId(String);

#[derive(Debug, Evidence)]
struct Aliased {
    node: NodeId,
}

fn main() {}
