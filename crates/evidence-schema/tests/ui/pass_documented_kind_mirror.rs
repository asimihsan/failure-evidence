// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The generated `Kind` mirror is public when the cause is, so its variants must
//! carry docs. Without them this file fails under `deny(missing_docs)` at a line
//! the adopter did not write and cannot fix.
#![deny(missing_docs)]
#![allow(dead_code, reason = "the fixture exists to be compiled, not run")]

//! Fixture crate.

use evidence_schema::{Evidence, FailureCause, FailureClass, Operand};

/// A class vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, FailureClass)]
pub enum Class {
    /// Geometry the producer cannot read back.
    ProducerFault,
}

/// A terminal identity.
#[derive(Debug, Operand)]
pub struct TerminalId(pub u32);

/// What was found.
#[derive(Debug, Evidence)]
pub struct Found {
    /// The terminal.
    pub terminal: TerminalId,
}

/// A failure.
#[derive(Debug, FailureCause)]
#[evidence(class_type = Class, namespace = "demo")]
pub enum Failure {
    /// No route existed.
    #[evidence(class = ProducerFault)]
    NoRoute(Found),
}

fn main() {}
