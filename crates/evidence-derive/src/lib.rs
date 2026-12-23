// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Derives for `evidence-schema`.
//!
//! The entry points are deliberately thin. Parsing lives in
//! `evidence-syntax` so the whole-tree checker runs the *same*
//! grammar, and code generation lives in the private `generate` module.
//! Everything a caller
//! writes is validated in one of two places and never in both:
//!
//! * the attribute grammar, here, via `darling`;
//! * everything requiring types — does this class exist, is this payload really
//!   evidence — by `rustc`, against the tokens we emit.
//!
//! The second half is why a derive can enforce more than it can see. It never
//! resolves `CacheFailureClass::BudgetExhaustion`; it emits it, spanned to the
//! attribute the author wrote, and lets name resolution fail there.

use darling::FromDeriveInput as _;
use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

// `redundant_pub_crate` wants `pub` on items in a private module; `unreachable_pub`
// wants `pub(crate)` on items not reachable outside the crate. They cannot both be
// satisfied here, and `pub(crate)` is the one that states the truth.
#[expect(
    clippy::redundant_pub_crate,
    reason = "conflicts with unreachable_pub; see above"
)]
mod generate;

/// Derive a vocabulary of failure classes on a fieldless enum.
///
/// Generates `ALL`, `code()` and `from_code()`. The inverse is generated from
/// the same source as the forward mapping, never written twice — a hand-written
/// inverse is how a vocabulary quietly acquires two spellings of one class.
#[proc_macro_derive(FailureClass, attributes(evidence))]
pub fn derive_diagnostic_class(input: TokenStream) -> TokenStream {
    let parsed_input = parse_macro_input!(input as DeriveInput);
    match evidence_syntax::ClassInput::from_derive_input(&parsed_input) {
        Ok(parsed) => generate::class(&parsed).into(),
        Err(error) => error.write_errors().into(),
    }
}

/// Derive typed identity for a payload-carrying failure enum.
///
/// Generates a fieldless mirror (`<Name>Kind`) carrying `ALL`, `code()`,
/// `from_code()`, `class()` and `operand_policy()`, plus the mapping from a
/// value to its kind.
///
/// An operand-free variant is a compile error unless justified in writing with
/// `no_operands(reason = "..")` or `legacy_no_operands(task = "task-########")`.
#[proc_macro_derive(FailureCause, attributes(evidence))]
pub fn derive_diagnostic_cause(input: TokenStream) -> TokenStream {
    let parsed_input = parse_macro_input!(input as DeriveInput);
    match evidence_syntax::CauseInput::from_derive_input(&parsed_input) {
        Ok(parsed) => match generate::cause(&parsed) {
            Ok(tokens) => tokens.into(),
            Err(error) => error.write_errors().into(),
        },
        Err(error) => error.write_errors().into(),
    }
}

/// Mark a type as usable as the evidence payload of a cause variant.
#[proc_macro_derive(Evidence, attributes(evidence))]
pub fn derive_diagnostic_evidence(input: TokenStream) -> TokenStream {
    let parsed_input = parse_macro_input!(input as DeriveInput);
    generate::marker(&parsed_input, &syn::parse_quote!(Evidence)).into()
}

/// Mark a type as usable as a single operand within evidence.
///
/// Implement this on id newtypes rather than reaching for `String`. `String`
/// does not implement it, and neither does an alias to `String`, which is what
/// makes "carry the operand" a type obligation instead of a code-review note.
#[proc_macro_derive(Operand, attributes(evidence))]
pub fn derive_diagnostic_operand(input: TokenStream) -> TokenStream {
    let parsed_input = parse_macro_input!(input as DeriveInput);
    generate::marker(&parsed_input, &syn::parse_quote!(Operand)).into()
}
