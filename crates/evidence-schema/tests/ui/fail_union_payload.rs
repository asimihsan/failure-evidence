// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The third shape. `syn::Data` has exactly three variants, and a fixture per
//! shape is what makes a missing one visible: the enum case had none, which is
//! why nobody noticed the walk never looked at it.
//!
//! A union is refused rather than walked, because its fields overlap in one
//! allocation, so which operand a reader receives is not a property of the type.

use evidence_schema::Evidence;

#[derive(Evidence)]
union Overlapping {
    attempted: u32,
    evaluated: u32,
}

fn main() {}
