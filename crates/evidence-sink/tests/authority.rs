// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Compile-time authority witnesses for serialized diagnostics.

use evidence_sink::SerializedDiagnostic;
use static_assertions::assert_not_impl_any;

assert_not_impl_any!(SerializedDiagnostic: serde::de::DeserializeOwned);
