// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use evidence_schema::{Evidence, FailureCause, FailureClass, Operand};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, FailureClass)]
enum Class {
    GeometricInfeasibility,
    BudgetExhaustion,
}

#[derive(Debug, Operand)]
struct TerminalId(u32);

#[derive(Debug, Evidence)]
struct Found {
    terminal: TerminalId,
}

#[derive(Debug, FailureCause)]
#[evidence(class_type = Class, namespace = "demo.repair")]
enum Failure {
    #[evidence(
        class = BudgetExhaustion,
        no_operands(reason = "permanent"),
        legacy_no_operands(task = "task-12345678")
    )]
    BudgetExceeded,
}

fn main() {}
