// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! What the derive refuses, and — just as importantly — what it still accepts.
//!
//! Every `fail_*` fixture is paired with a `pass_*` fixture that differs by as
//! little as possible: one added `no_operands(..)`, one field marked
//! `#[evidence(payload)]`, one `String` swapped for a typed struct. The pairing
//! *is* the negative control. Without it, a `fail_*` case only proves the file
//! does not compile, which any syntax error would also prove; with it, the pair
//! proves the refusal comes from the invariant under test and nothing else.
//!
//! The `.stderr` files are part of the contract. A change to a message is a
//! change to what a developer hitting this at 2am has to work with, so it
//! should show up in review as a diff rather than sliding through.

#[test]
fn the_derive_refuses_what_it_should_and_accepts_what_it_should() {
    let harness = trybuild::TestCases::new();
    harness.compile_fail("tests/ui/fail_*.rs");
    harness.pass("tests/ui/pass_*.rs");
}
