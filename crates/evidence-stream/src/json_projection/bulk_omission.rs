// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use core::fmt;

/// A stopped or disabled projection could not account a bulk omission request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JsonEventBulkOmissionError {
    /// Enabled capture has not recorded a terminal stop, so every offer must
    /// still pass through the ordinary producer transition.
    ProjectionNotStopped,
    /// The projection's mode and stop reason do not form a valid capture state.
    InvalidProjectionState,
    /// The shared checked accounting cannot represent the complete offer run.
    AccountingOverflow,
}

impl fmt::Display for JsonEventBulkOmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::ProjectionNotStopped => {
                "cannot bulk-omit offers before JSON event capture has stopped"
            }
            Self::InvalidProjectionState => {
                "JSON event projection mode and stop reason are inconsistent"
            }
            Self::AccountingOverflow => "JSON event projection accounting overflow",
        };
        f.write_str(message)
    }
}

impl core::error::Error for JsonEventBulkOmissionError {}
