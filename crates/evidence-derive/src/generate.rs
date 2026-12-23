// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Token generation.
//!
//! Two spans are in play and confusing them wastes the whole design:
//!
//! * tokens *interpolated* from the input keep the span they already carry, so
//!   a class identifier parsed from an attribute points back at that attribute;
//! * tokens we *invent* get whatever `quote_spanned!` is told.
//!
//! So a misspelled class produces `cannot find value BudgetExaustion` with the
//! caret on the attribute, not on the derive, and not on the enum.

use std::collections::HashMap;

use darling::{Error, FromDeriveInput as _, Result};
use evidence_syntax::{
    CauseInput, CauseVariant, ClassInput, OperandSource, PayloadInput, cause_variants,
    class_variants, reject_unserialized_operands, separator_or_default,
};
use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::spanned::Spanned as _;

/// Emit the `FailureClass` impl for a fieldless vocabulary.
pub(crate) fn class(input: &ClassInput) -> TokenStream {
    let variants = match class_variants(input) {
        Ok(variants) => variants,
        Err(error) => return error.write_errors(),
    };
    if let Err(error) = reject_empty(variants.len(), &input.ident, "class vocabulary") {
        return error.write_errors();
    }

    let namespace = input.namespace.as_ref().map(|value| value.as_str());
    let separator = separator_or_default(input.separator.as_ref());
    let codes: Vec<String> = variants
        .iter()
        .map(|variant| variant.code(namespace, &separator))
        .collect();
    if let Err(error) =
        reject_duplicate_codes(&codes, variants.iter().map(|variant| &variant.ident))
    {
        return error.write_errors();
    }

    let ident = &input.ident;
    let names: Vec<&syn::Ident> = variants.iter().map(|variant| &variant.ident).collect();

    quote! {
        #[automatically_derived]
        impl ::evidence_schema::FailureClass for #ident {
            const ALL: &'static [Self] = &[#(Self::#names),*];

            fn code(self) -> &'static str {
                match self { #(Self::#names => #codes,)* }
            }

            fn from_code(code: &str) -> ::core::option::Option<Self> {
                match code {
                    #(#codes => ::core::option::Option::Some(Self::#names),)*
                    _ => ::core::option::Option::None,
                }
            }
        }
    }
}

/// Emit the mirror enum plus the `FailureKind` and `FailureCause` impls.
pub(crate) fn cause(input: &CauseInput) -> Result<TokenStream> {
    let variants = cause_variants(input)?;
    reject_empty(variants.len(), &input.ident, "cause enum")?;

    let namespace = input.namespace.as_str();
    let separator = separator_or_default(input.separator.as_ref());
    let codes: Vec<String> = variants
        .iter()
        .map(|variant| variant.code(namespace, &separator))
        .collect();
    reject_duplicate_codes(&codes, variants.iter().map(|variant| &variant.ident))?;

    let ident = &input.ident;
    let kind_ident = format_ident!("{ident}Kind");
    let class_type = &input.class_type;
    let vis = &input.vis;
    let names: Vec<&syn::Ident> = variants.iter().map(|variant| &variant.ident).collect();

    let class_arms = variants
        .iter()
        .map(|variant| class_arm(variant, class_type));
    let policy_arms = variants.iter().map(policy_arm);
    let kind_arms = variants
        .iter()
        .map(|variant| kind_arm(variant, &kind_ident));

    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();
    let doc = format!("Payload-free identity of [`{ident}`].");
    // Each generated variant carries its own doc line. The mirror inherits the
    // cause's visibility, so under `missing_docs = "deny"` -- which an owned
    // repository should have -- an undocumented public variant fails the build
    // at the *adopter*, pointing at a line they did not write and cannot fix.
    let variant_docs: Vec<String> = names
        .iter()
        .map(|name| format!("Identity of [`{ident}::{name}`]."))
        .collect();

    Ok(quote! {
        #[doc = #doc]
        #[derive(::core::clone::Clone, ::core::marker::Copy, ::core::fmt::Debug)]
        #[derive(::core::cmp::Eq, ::core::cmp::PartialEq, ::core::hash::Hash)]
        #[automatically_derived]
        #vis enum #kind_ident { #(#[doc = #variant_docs] #names,)* }

        #[automatically_derived]
        impl ::evidence_schema::FailureKind for #kind_ident {
            type Class = #class_type;

            const ALL: &'static [Self] = &[#(Self::#names),*];

            fn code(self) -> &'static str {
                match self { #(Self::#names => #codes,)* }
            }

            fn from_code(code: &str) -> ::core::option::Option<Self> {
                match code {
                    #(#codes => ::core::option::Option::Some(Self::#names),)*
                    _ => ::core::option::Option::None,
                }
            }

            fn class(self) -> Self::Class {
                match self { #(#class_arms)* }
            }

            fn operand_policy(self) -> ::evidence_schema::OperandPolicy {
                match self { #(#policy_arms)* }
            }
        }

        #[automatically_derived]
        impl #impl_generics ::evidence_schema::FailureCause
            for #ident #type_generics #where_clause
        {
            type Kind = #kind_ident;

            fn kind(&self) -> Self::Kind {
                match self { #(#kind_arms)* }
            }
        }
    })
}

/// Emit a bare marker impl for `Evidence` / `Operand`.
pub(crate) fn marker(input: &syn::DeriveInput, marker: &syn::Ident) -> TokenStream {
    // A payload's fields are its operands, so refuse any that a `serde`
    // attribute would keep off the wire.
    let parsed = PayloadInput::from_derive_input(input).ok();
    let refusals = parsed
        .as_ref()
        .and_then(|payload| reject_unserialized_operands(payload).err())
        .map(Error::write_errors);
    // Only `Evidence` payloads carry operands; `Operand` marks a leaf.
    let operand_bounds = (marker == "Evidence").then(|| match operand_obligations(input) {
        Ok(obligations) => obligations.into_tokens(),
        Err(error) => error.write_errors(),
    });

    let ident = &input.ident;
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();
    // The marker impl is emitted even when refusing, so the author sees the one
    // error that explains the problem instead of that error plus a cascade of
    // `Evidence is not satisfied` from every use site. A missing impl is a
    // consequence of the refusal, not a second thing to fix.
    quote! {
        #refusals
        #operand_bounds

        #[automatically_derived]
        impl #impl_generics ::evidence_schema::#marker
            for #ident #type_generics #where_clause {}
    }
}

/// What the operand walk concluded, with the reason named.
///
/// This type exists because its predecessor was `Option<TokenStream>`, and
/// `None` meant three different things: exempt by design, nothing to assert,
/// and — the dangerous one — *this shape was never walked*. An enum payload took
/// the third path and the caller could not tell it from the first two, so the
/// guard was silent on the construction a cause enum actually uses.
///
/// A wrapper that returns the same value for "fine" and "didn't check" is not a
/// check. So "didn't check" has no variant here: an unwalkable shape is an
/// `Err`, not an `Ok`.
enum Obligations {
    /// The walk ran and emitted one bound per operand field.
    Emitted(TokenStream),
    /// A **generic** payload, exempt by design; see [`operand_obligations`].
    ExemptGeneric,
    /// The walk ran and found no field carrying the obligation — every field is
    /// `#[evidence(context)]`, or there are no fields at all.
    NoOperandFields,
}

impl Obligations {
    /// The tokens to splice beside the marker impl.
    ///
    /// Both exempt outcomes emit nothing, which is exactly why they must be
    /// distinguishable *before* this point rather than after it.
    fn into_tokens(self) -> TokenStream {
        match self {
            Self::Emitted(tokens) => tokens,
            Self::ExemptGeneric | Self::NoOperandFields => TokenStream::new(),
        }
    }
}

/// Require every operand field to implement `Operand`.
///
/// `Operand` has no blanket impl, and `String` deliberately does not implement
/// it, so this is what stops a payload holding free text where an identity
/// belongs. The obligation is emitted as a bound check rather than a type-name
/// match, so `type NodeId = String` -- the same type under another name -- is
/// refused too, which a syntactic check could never manage.
///
/// A field that genuinely is prose says so with `#[evidence(context)]`.
///
/// One exemption: a **generic payload**, where the assertion would have to
/// reproduce the parameters and their bounds, and the instantiations give the
/// same guarantee anyway.
///
/// There is deliberately **no newtype exemption**. `CandidateSubjectId(String)`
/// is refused like any other string, because a newtype over `String` is not the
/// destination — it is the shape that lets a warm-path identity keep carrying
/// its spelling on every one of the thousands of records a run emits. The
/// destination is `Symbol`: an interned slot whose spelling is written once,
/// into a table that travels with the evidence. That type exists, so an
/// identity that is genuinely textual has a home, and the exemption that would
/// have let it stay a string has nothing left to buy.
///
/// Both payload shapes are walked. A struct's operands are its fields; an
/// **enum's** are the fields of every variant, since which arm is inhabited is
/// not knowable at compile time. Nothing about the bound weakens inside a
/// variant: `#[evidence(context)]` is honoured per field there exactly as it is
/// on a struct, and there is still no newtype and no alias exemption.
///
/// # Errors
///
/// Returns an error for any shape the walk cannot guarantee, so the failure
/// lands at the consumer's derive site rather than becoming a silent exemption.
/// The match over [`syn::Data`] has **no `_` arm**: `syn::Data` has exactly three
/// variants today, so a fourth breaks *this crate's* build — which is the whole
/// forcing function, because Rust has no structural bound and a derive that
/// enumerates fields can always fail to enumerate a shape.
///
/// The error is a [`syn::Error`] anchored at the offending token, converted into
/// a `darling::Error` on the way out so it keeps its span and joins the same
/// reporting path as every other refusal in this crate.
fn operand_obligations(input: &syn::DeriveInput) -> Result<Obligations> {
    if !input.generics.params.is_empty() {
        return Ok(Obligations::ExemptGeneric);
    }
    match &input.data {
        syn::Data::Struct(_) | syn::Data::Enum(_) => {}
        syn::Data::Union(data) => {
            return Err(syn::Error::new(
                data.union_token.span(),
                "a union cannot be an evidence payload: its fields overlap in one allocation, so \
                 which operand a reader receives is not determined by the type. Use a struct for \
                 a product of operands, or an enum for a sum of them",
            )
            .into());
        }
    }

    let payload = PayloadInput::from_derive_input(input)?;
    let assertions: Vec<TokenStream> = payload
        .operand_fields()
        .into_iter()
        .map(|field| {
            let ty = &field.ty;
            quote_spanned! {ty.span()=>
                assert_operand::<#ty>();
            }
        })
        .collect();
    if assertions.is_empty() {
        return Ok(Obligations::NoOperandFields);
    }
    Ok(Obligations::Emitted(quote! {
        const _: () = {
            fn assert_operand<T: ::evidence_schema::Operand + ?Sized>() {}
            fn assert_every_field_is_an_operand() { #(#assertions)* }
        };
    }))
}

/// `Self::Variant => CacheFailureClass::BudgetExhaustion`.
///
/// The class identifier is interpolated with the span it was parsed with, so an
/// unresolvable class reports against the attribute. `quote_spanned!` covers
/// the surrounding path so `#class_type::#class` is attributed there too rather
/// than to the call site.
fn class_arm(variant: &CauseVariant, class_type: &syn::Path) -> TokenStream {
    let name = &variant.ident;
    let class = &variant.class;
    let span = class.span();
    quote_spanned! {span=> Self::#name => #class_type::#class, }
}

fn policy_arm(variant: &CauseVariant) -> TokenStream {
    let name = &variant.ident;
    let policy = match variant.operand_source() {
        OperandSource::Evidence(_) => quote! { ::evidence_schema::OperandPolicy::Evidence },
        OperandSource::Permanent(reason) => quote! {
            ::evidence_schema::OperandPolicy::None { reason: #reason }
        },
        OperandSource::Legacy(task) => quote! {
            ::evidence_schema::OperandPolicy::LegacyUntriaged { task: #task }
        },
    };
    quote! { Self::#name => #policy, }
}

/// `Self::Variant(evidence) => { assert_evidence(evidence); Kind::Variant }`.
///
/// The `assert_evidence` call is the whole reason this arm binds anything. It
/// does nothing at runtime; it exists so `rustc` has a concrete obligation that
/// the selected field implements `Evidence`, which is what makes
/// `NoRoute(String)` fail to compile instead of merely being unhelpful.
fn kind_arm(variant: &CauseVariant, kind_ident: &syn::Ident) -> TokenStream {
    let name = &variant.ident;
    let named = variant.fields.iter().any(|field| field.ident.is_some());
    let evidence = match variant.operand_source() {
        OperandSource::Evidence(indices) => indices,
        OperandSource::Permanent(_) | OperandSource::Legacy(_) => Vec::new(),
    };

    if variant.fields.is_empty() {
        return quote! { Self::#name => #kind_ident::#name, };
    }

    let bindings: Vec<syn::Ident> = (0..variant.fields.len())
        .map(|index| format_ident!("field_{index}"))
        .collect();
    let asserts = evidence.iter().map(|index| {
        let binding = &bindings[*index];
        let span = variant
            .fields
            .iter()
            .nth(*index)
            .map_or_else(|| variant.ident.span(), |field| field.ty.span());
        quote_spanned! {span=>
            ::evidence_schema::__private::assert_evidence(#binding);
        }
    });

    let pattern = if named {
        let names = variant.fields.iter().map(|field| field.ident.as_ref());
        quote! { Self::#name { #(#names: #bindings,)* } }
    } else {
        quote! { Self::#name(#(#bindings,)*) }
    };

    quote! {
        #pattern => {
            #(#asserts)*
            #kind_ident::#name
        }
    }
}

fn reject_empty(count: usize, ident: &syn::Ident, what: &str) -> Result<()> {
    if count == 0 {
        return Err(Error::custom(format!(
            "an empty {what} classifies nothing; give it at least one variant"
        ))
        .with_span(&ident.span()));
    }
    Ok(())
}

/// Reject two variants resolving to one wire code.
///
/// Local to this enum only. Cross-repository uniqueness is not knowable from a
/// single derive invocation — a derive compiling one crate cannot see an enum
/// in another — so that check belongs to the whole-tree checker, and this one
/// deliberately does not pretend to cover it.
fn reject_duplicate_codes<'life>(
    codes: &[String],
    idents: impl Iterator<Item = &'life syn::Ident>,
) -> Result<()> {
    let mut seen: HashMap<&str, &syn::Ident> = HashMap::new();
    let mut errors = Error::accumulator();

    for (code, ident) in codes.iter().zip(idents) {
        if let Some(first) = seen.insert(code.as_str(), ident) {
            errors.push(
                Error::custom(format!(
                    "duplicate diagnostic code {code:?}: already produced by `{first}`. Two \
                     variants sharing a code cannot be told apart on the wire"
                ))
                .with_span(&ident.span()),
            );
        }
    }

    errors.finish()
}

#[cfg(test)]
mod tests {
    use super::{Obligations, operand_obligations};

    /// The three shapes `syn::Data` can hold, and what the walk concluded for
    /// each.
    ///
    /// The match is exhaustive over [`Obligations`] with **no `_` arm**, so a
    /// new outcome cannot be added without deciding here whether it is a shape
    /// that was walked. That is the totality this whole design turns on.
    fn outcome(input: &syn::DeriveInput) -> &'static str {
        match operand_obligations(input) {
            Ok(Obligations::Emitted(_)) => "emitted",
            Ok(Obligations::ExemptGeneric) => "exempt-generic",
            Ok(Obligations::NoOperandFields) => "no-operand-fields",
            Err(_) => "refused",
        }
    }

    /// How many `Operand` bounds the walk emitted.
    fn assertions(input: &syn::DeriveInput) -> usize {
        match operand_obligations(input) {
            Ok(Obligations::Emitted(tokens)) => tokens
                .to_string()
                .replace(' ', "")
                .matches("assert_operand::<")
                .count(),
            Ok(Obligations::ExemptGeneric | Obligations::NoOperandFields) | Err(_) => 0,
        }
    }

    #[test]
    fn a_struct_payload_obligates_every_operand_field() {
        let input: syn::DeriveInput = syn::parse_quote! {
            struct Found { terminal: TerminalId, attempts: u32 }
        };
        assert_eq!(outcome(&input), "emitted");
        assert_eq!(assertions(&input), 2);
    }

    /// The law: an enum payload obligates the fields of *every* variant.
    ///
    /// This is the case that had no fixture and no test, and therefore no
    /// obligation at all: `operand_obligations` returned `None` for it, which
    /// the caller could not distinguish from "exempt".
    #[test]
    fn an_enum_payload_obligates_every_field_of_every_variant() {
        let input: syn::DeriveInput = syn::parse_quote! {
            enum Reason {
                Absent,
                Rejected(TerminalId),
                Overran { configured: u64, terminal: TerminalId },
            }
        };
        assert_eq!(outcome(&input), "emitted");
        assert_eq!(assertions(&input), 3);
    }

    /// The law: `#[evidence(context)]` is honoured per field inside a variant,
    /// exactly as it is on a struct. Without it, genuine prose in a sum-shaped
    /// payload would be unrepresentable.
    #[test]
    fn a_context_field_inside_a_variant_is_exempt() {
        let input: syn::DeriveInput = syn::parse_quote! {
            enum Reason {
                Rejected {
                    terminal: TerminalId,
                    #[evidence(context)]
                    explanation: String,
                },
            }
        };
        assert_eq!(outcome(&input), "emitted");
        assert_eq!(assertions(&input), 1);
    }

    #[test]
    fn an_enum_of_unit_variants_has_no_operand_field_to_obligate() {
        let input: syn::DeriveInput = syn::parse_quote! {
            enum Stage { Before, After }
        };
        assert_eq!(outcome(&input), "no-operand-fields");
    }

    #[test]
    fn a_generic_payload_stays_exempt_by_design() {
        let input: syn::DeriveInput = syn::parse_quote! {
            struct Found<T> { terminal: T }
        };
        assert_eq!(outcome(&input), "exempt-generic");
    }

    /// The law: a shape the walk cannot guarantee is refused at the derive site
    /// rather than exempted in silence.
    #[test]
    fn a_union_payload_is_refused_with_a_reason() {
        let input: syn::DeriveInput = syn::parse_quote! {
            union Overlapping { attempts: u32, evaluated: u32 }
        };
        assert_eq!(outcome(&input), "refused");
        let refusal = operand_obligations(&input)
            .err()
            .map_or_else(|| "no error at all".to_owned(), |error| error.to_string());
        assert!(
            refusal.contains("union"),
            "the refusal must name the shape it refused: {refusal}"
        );
    }

    /// The law that closes the class: **every** payload shape is either walked or
    /// refused. None of them may reach an exempt outcome without being generic.
    ///
    /// `syn::Data` has exactly three variants, so this list is complete today,
    /// and `operand_obligations`'s own exhaustive match makes a fourth a
    /// compile error there.
    #[test]
    fn every_payload_shape_is_walked_or_refused() {
        let shapes: [(&str, syn::DeriveInput); 3] = [
            (
                "struct",
                syn::parse_quote! { struct Found { terminal: TerminalId } },
            ),
            (
                "enum",
                syn::parse_quote! { enum Reason { Rejected(TerminalId) } },
            ),
            (
                "union",
                syn::parse_quote! { union Overlapping { attempts: u32 } },
            ),
        ];
        for (shape, input) in shapes {
            let observed = outcome(&input);
            assert!(
                observed == "emitted" || observed == "refused",
                "the {shape} shape reached `{observed}`, which means the guard is silent on it"
            );
        }
    }
}
