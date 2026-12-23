// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The one statement of the diagnostic attribute grammar.
//!
//! # Why this crate exists separately from the derive
//!
//! Two consumers need to read `#[evidence(..)]`: the derive, which sees a
//! `DeriveInput` during compilation, and the whole-tree checker, which parses
//! source files without compiling them. If each stated the grammar, they would
//! be two statements of one rule — the dominant bug class in the codebase this
//! crate was built to clean up. Building a tool to eliminate that class, which
//! itself contained it, would be a poor advertisement.
//!
//! So the grammar lives here once, as `darling` receivers, and both consumers
//! call [`CauseInput::from_derive_input`] / [`ClassInput::from_derive_input`].
//! The checker reaches them by rebuilding a [`syn::DeriveInput`] from a parsed
//! [`syn::ItemEnum`]; see [`derive_input_from_enum`].
//!
//! # Reporting
//!
//! Errors are `darling::Error`, which is a guaranteed-non-empty *collection*
//! with span and location information. Report with `Error::write_errors()`.
//! Never flatten to `syn::Error` on the way out: that discards spans and child
//! diagnostics, and produces exactly the operand-free message this project is
//! trying to stop shipping.

// `darling`'s derives expand to code that trips two `restriction` lints we
// otherwise want on: single-character bindings and a trailing `continue` in its
// generated field loops. Neither is reachable from anything written here, and
// silencing them at the item level would mean one `allow` per receiver struct.
#![expect(
    clippy::min_ident_chars,
    clippy::needless_continue,
    reason = "both fire only inside darling's derive expansion, never in code written here"
)]

use darling::{
    Error, FromDeriveInput, FromField, FromMeta, FromVariant, Result,
    ast::{Data, Fields},
    util::{Flag, Ignored, SpannedValue},
};
use heck::ToKebabCase as _;
use proc_macro2::Span;

/// An error anchored to an exact source position.
///
/// `darling::Error::with_span` needs a `Spanned`, which `SpannedValue<T>` is
/// not, so route through `syn::Error`: darling's `From<syn::Error>` preserves
/// the span. Anchoring matters more than it looks -- an unanchored macro error
/// points at the derive rather than at the attribute the author actually wrote.
fn at(span: Span, message: impl core::fmt::Display) -> Error {
    syn::Error::new(span, message).into()
}

/// A `#[derive(FailureClass)]` input: a fieldless vocabulary of classes.
#[derive(Debug, FromDeriveInput)]
#[darling(attributes(evidence), supports(enum_unit))]
pub struct ClassInput {
    /// The vocabulary type's name.
    pub ident: syn::Ident,
    /// The classes. `Ignored` because a class variant may not carry fields, a
    /// constraint `supports(enum_unit)` enforces before we get here.
    pub data: Data<ClassVariant, Ignored>,
    /// Prefix for every class code, e.g. `"cache-failure-class"`.
    pub namespace: Option<SpannedValue<String>>,
    /// What joins the namespace to the local code. Defaults to `"."`.
    pub separator: Option<SpannedValue<String>>,
}

/// One class in a vocabulary.
#[derive(Debug, FromVariant)]
#[darling(attributes(evidence))]
pub struct ClassVariant {
    /// The class name.
    pub ident: syn::Ident,
    /// An explicit wire code, pinning it against a future Rust rename.
    pub code: Option<SpannedValue<String>>,
}

/// A `#[derive(FailureCause)]` input: a payload-carrying failure enum.
#[derive(Debug, FromDeriveInput)]
#[darling(attributes(evidence), supports(enum_any))]
pub struct CauseInput {
    /// The cause enum's name.
    pub ident: syn::Ident,
    /// The cause enum's visibility.
    ///
    /// The generated mirror inherits it. Hardcoding `pub` would leak a private
    /// cause enum's identity type into a public interface, which `rustc`
    /// rejects — correctly, since the mirror is only as nameable as the enum it
    /// mirrors.
    pub vis: syn::Visibility,
    /// Generics, reproduced onto the generated impls.
    pub generics: syn::Generics,
    /// The variants.
    pub data: Data<CauseVariant, Ignored>,
    /// The vocabulary every variant classifies into.
    ///
    /// Declared once, at enum level. That is what makes it impossible for one
    /// variant to silently select a different vocabulary from its siblings.
    pub class_type: syn::Path,
    /// Prefix for every code, e.g. `"cache.lookup-failure"`.
    pub namespace: SpannedValue<String>,
    /// What joins the namespace to the local code. Defaults to `"."`.
    ///
    /// Use a custom separator to preserve existing wire codes.
    /// For example, a producer might already emit `cache/entry-missing`.
    /// The separator lets the derive generate that form directly from
    /// the namespace and each variant's local code, with the same
    /// naming rule for all variants.
    pub separator: Option<SpannedValue<String>>,
}

/// One failure in a cause enum.
#[derive(Debug, FromVariant)]
#[darling(attributes(evidence), and_then = "CauseVariant::validate")]
pub struct CauseVariant {
    /// The variant name.
    pub ident: syn::Ident,
    /// Its fields, if any.
    pub fields: Fields<CauseField>,
    /// The class, as a bare identifier.
    ///
    /// An `Ident` and never a `Path`, so `class = Other::Thing` is a syntax
    /// error rather than a silent second vocabulary. The generated code
    /// prefixes it with [`CauseInput::class_type`].
    pub class: syn::Ident,
    /// An explicit wire code, pinning it against a future Rust rename.
    pub code: Option<SpannedValue<String>>,
    /// Permanently operand-free, with a reason.
    pub no_operands: Option<PermanentExemption>,
    /// Operand-free migration debt, with a task.
    pub legacy_no_operands: Option<LegacyExemption>,
}

/// `no_operands(reason = "...")`.
#[derive(Debug, FromMeta)]
pub struct PermanentExemption {
    /// Why no operand exists.
    pub reason: SpannedValue<String>,
}

/// `legacy_no_operands(task = "task-########")`.
#[derive(Debug, FromMeta)]
pub struct LegacyExemption {
    /// The task tracking enrichment.
    pub task: SpannedValue<String>,
}

/// One field of a cause variant.
#[derive(Debug, FromField)]
#[darling(attributes(evidence))]
pub struct CauseField {
    /// The field name, absent for tuple variants.
    pub ident: Option<syn::Ident>,
    /// The field type; the evidence obligation is emitted against it.
    pub ty: syn::Type,
    /// Marks this field as the evidence payload.
    pub payload: Flag,
    /// Marks this field as context: useful to a reader, not an operand.
    pub context: Flag,
}

/// How a variant satisfies the operand requirement.
#[derive(Debug)]
pub enum OperandSource {
    /// Indices into the variant's fields that carry evidence.
    Evidence(Vec<usize>),
    /// Permanently exempt, with the reason.
    Permanent(String),
    /// Migration debt, with the task.
    Legacy(String),
}

impl CauseVariant {
    /// Reject the states the grammar can express but the design forbids.
    ///
    /// Runs inside `darling`'s pipeline via `and_then`, so failures land in the
    /// same accumulator with the same spans as parse errors, and the author
    /// sees every problem in one compilation rather than one per rebuild.
    fn validate(self) -> Result<Self> {
        let mut errors = Error::accumulator();

        if let (Some(_), Some(legacy)) = (&self.no_operands, &self.legacy_no_operands) {
            errors.push(at(
                legacy.task.span(),
                "`no_operands` and `legacy_no_operands` are mutually exclusive: a variant is \
                 either permanently operand-free with a reason, or untriaged debt with a task",
            ));
        }

        for exemption in self.exemption_texts() {
            if exemption.trim().is_empty() {
                errors.push(Error::custom(
                    "an exemption must say something; a blank justification is the operand-free \
                     variant it is meant to justify",
                ));
            }
        }

        if let Some(legacy) = &self.legacy_no_operands
            && !is_task_reference(&legacy.task)
        {
            errors.push(at(
                legacy.task.span(),
                format!(
                    "`task` must be a task reference like `task-12345678`, not {:?}",
                    legacy.task.as_str()
                ),
            ));
        }

        errors.handle(self.check_field_selection());
        errors.finish_with(self)
    }

    fn exemption_texts(&self) -> impl Iterator<Item = &str> {
        self.no_operands
            .iter()
            .map(|permanent| permanent.reason.as_str())
            .chain(self.legacy_no_operands.iter().map(|l| l.task.as_str()))
    }

    fn check_field_selection(&self) -> Result<()> {
        let exempt = self.no_operands.is_some() || self.legacy_no_operands.is_some();
        let marked: Vec<usize> = self.evidence_field_indices();

        if exempt && !marked.is_empty() {
            return Err(Error::custom(
                "this variant selects evidence AND claims to be operand-free; the exemption is \
                 the lie, remove it",
            )
            .with_span(&self.ident));
        }

        if exempt {
            return Ok(());
        }

        if self.fields.is_empty() {
            return Err(Error::custom(
                "operand-free failure: a reader cannot act on this without reproducing it. Carry \
                 the operands that made it fire, or justify the absence with \
                 `no_operands(reason = \"..\")` for a permanent marker, or \
                 `legacy_no_operands(task = \"task-########\")` for untriaged debt",
            )
            .with_span(&self.ident));
        }

        if marked.is_empty() && self.fields.len() > 1 {
            return Err(Error::custom(
                "this variant has several fields, so which one is the evidence is a guess. Mark \
                 the operand-bearing one `#[evidence(payload)]`, and any field that is background \
                 for a reader rather than a cause `#[evidence(context)]`",
            )
            .with_span(&self.ident));
        }

        Ok(())
    }

    fn evidence_field_indices(&self) -> Vec<usize> {
        self.fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.payload.is_present())
            .map(|(index, _)| index)
            .collect()
    }

    /// How this variant satisfies the operand requirement, after validation.
    #[must_use]
    pub fn operand_source(&self) -> OperandSource {
        if let Some(permanent) = &self.no_operands {
            return OperandSource::Permanent(permanent.reason.as_str().to_owned());
        }
        if let Some(legacy) = &self.legacy_no_operands {
            return OperandSource::Legacy(legacy.task.as_str().to_owned());
        }

        let marked = self.evidence_field_indices();
        // A sole unmarked field is the evidence unless it says otherwise; the
        // ceremony of marking it would be noise on the common case.
        if marked.is_empty()
            && self.fields.len() == 1
            && !self.fields.iter().any(|f| f.context.is_present())
        {
            return OperandSource::Evidence(vec![0]);
        }
        OperandSource::Evidence(marked)
    }

    /// This variant's wire code, explicit if pinned and derived otherwise.
    #[must_use]
    pub fn code(&self, namespace: &str, separator: &str) -> String {
        let local = self
            .code
            .as_ref()
            .map_or_else(|| kebab(&self.ident), |code| code.as_str().to_owned());
        format!("{namespace}{separator}{local}")
    }
}

impl ClassVariant {
    /// This class's wire code, explicit if pinned and derived otherwise.
    #[must_use]
    pub fn code(&self, namespace: Option<&str>, separator: &str) -> String {
        let local = self
            .code
            .as_ref()
            .map_or_else(|| kebab(&self.ident), |code| code.as_str().to_owned());
        namespace.map_or_else(
            || local.clone(),
            |prefix| format!("{prefix}{separator}{local}"),
        )
    }
}

/// The casing rule, stated once.
///
/// Shared by the derive and the checker so an upgrade to `heck` cannot silently
/// change wire identifiers on one side only. The ledger, not this function, is
/// what makes the result a stable protocol identifier.
#[must_use]
pub fn kebab(ident: &syn::Ident) -> String {
    ident.to_string().to_kebab_case()
}

/// The separator an input declared, or the default.
#[must_use]
pub fn separator_or_default(declared: Option<&SpannedValue<String>>) -> String {
    declared.map_or_else(|| ".".to_owned(), |value| value.as_str().to_owned())
}

/// Whether a string is a task reference of the form `task-` plus digits.
#[must_use]
pub fn is_task_reference(value: &str) -> bool {
    value
        .strip_prefix("task-")
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Rebuild a [`syn::DeriveInput`] from a parsed enum.
///
/// The checker reads source files it never compiles, so it has an `ItemEnum`
/// where the derive has a `DeriveInput`. Converting lets both run the *same*
/// receivers rather than each parsing the attributes their own way.
#[must_use]
pub fn derive_input_from_enum(item: syn::ItemEnum) -> syn::DeriveInput {
    syn::DeriveInput {
        attrs: item.attrs,
        vis: item.vis,
        ident: item.ident,
        generics: item.generics,
        data: syn::Data::Enum(syn::DataEnum {
            enum_token: item.enum_token,
            brace_token: item.brace_token,
            variants: item.variants,
        }),
    }
}

/// The variants of a parsed cause enum, in declaration order.
///
/// # Errors
///
/// Returns an error if the input was a struct; `supports(enum_any)` normally
/// rejects that first, so reaching this is a bug rather than user input.
pub fn cause_variants(input: &CauseInput) -> Result<&[CauseVariant]> {
    match &input.data {
        Data::Enum(variants) => Ok(variants),
        Data::Struct(_) => Err(Error::unsupported_shape("struct").with_span(&input.ident)),
    }
}

/// The variants of a parsed class vocabulary, in declaration order.
///
/// # Errors
///
/// Returns an error if the input was a struct.
pub fn class_variants(input: &ClassInput) -> Result<&[ClassVariant]> {
    match &input.data {
        Data::Enum(variants) => Ok(variants),
        Data::Struct(_) => Err(Error::unsupported_shape("struct").with_span(&input.ident)),
    }
}

/// A `#[derive(Evidence)]` / `#[derive(Operand)]` input, read for the one thing
/// that would keep an operand off the wire.
///
/// This parses the **`serde`** attribute, not `evidence`, which is the whole
/// point: the derive guarantees operands *exist*, and `#[serde(skip)]` is how
/// they stop *surviving*. Reading serde's own vocabulary here is what lets the
/// omission be refused at the definition site instead of observed later by a
/// law -- and a law that spot-checks fields stops mentioning a field on the day
/// somebody removes it, so it would not observe this one at all.
///
/// # Both shapes, deliberately
///
/// `supports(struct_any, enum_any)`, because an evidence payload is very often
/// an **enum**: a cause is a sum of the ways one thing failed, which is this
/// project's own mandated shape. When this receiver accepted only structs, the
/// derive's `Operand` obligation was emitted for none of them — not weakly, but
/// not at all — and the caller could not tell that from "nothing to assert".
///
/// # `allow_unknown_fields`, and why it is not a hole
///
/// A payload type routinely derives `FailureCause` as well, and that grammar
/// owns type-level (`class_type`, `namespace`, `separator`) and variant-level
/// (`class`, `code`, `no_operands`) keys. This receiver reads **no** key at
/// either level, so every key it sees belongs to another receiver that does
/// validate it; refusing them here would reject valid input.
#[derive(Debug, FromDeriveInput)]
#[darling(
    attributes(evidence),
    supports(struct_any, enum_any),
    allow_unknown_fields
)]
pub struct PayloadInput {
    /// The payload type's name.
    pub ident: syn::Ident,
    /// Its fields, which are its operands: a struct's directly, an enum's
    /// through its variants.
    pub data: Data<PayloadVariant, PayloadField>,
}

/// One variant of an enum evidence payload.
///
/// `allow_unknown_fields` for the reason given on [`PayloadInput`]: a variant of
/// a payload that is also a cause carries `#[evidence(class = ..)]`, which
/// [`CauseVariant`] owns and checks.
#[derive(Debug, FromVariant)]
#[darling(attributes(evidence), allow_unknown_fields)]
pub struct PayloadVariant {
    /// The variant's name.
    pub ident: syn::Ident,
    /// Its fields, which are its operands.
    pub fields: Fields<PayloadField>,
}

/// One operand within an evidence payload.
///
/// `allow_unknown_fields` is required rather than incidental: serde's attribute
/// vocabulary is large and still growing, and every key we do not name here --
/// `rename`, `default`, `with`, `borrow` -- is presentation of an operand
/// rather than its removal, so it must parse and pass. Only the skip family is
/// refused.
#[derive(Debug, FromField)]
#[darling(attributes(serde, evidence), allow_unknown_fields)]
pub struct PayloadField {
    /// The operand's name; `None` for a tuple struct's positional field.
    pub ident: Option<syn::Ident>,
    /// The declared type, checked against `evidence_schema::Operand`.
    ///
    /// Not an intra-doc link: this crate is the grammar layer and deliberately
    /// does not depend on `evidence-schema`, so the trait is not in scope here.
    pub ty: syn::Type,
    /// `#[evidence(context)]` — prose that helps a reader but is not an
    /// operand, and so is exempt from the `Operand` obligation.
    ///
    /// The exemption is the point: free text is sometimes genuinely the right
    /// thing to record, and forcing it through a newtype would make the
    /// newtype meaningless. Requiring the field to *say* it is context is what
    /// keeps a `String` from silently occupying an operand's place.
    pub context: Flag,
    /// `#[serde(skip)]` -- omits the operand in both directions.
    pub skip: Flag,
    /// `#[serde(skip_serializing)]` -- omits it on the way out, which is the
    /// direction a reader depends on.
    pub skip_serializing: Flag,
    /// `#[serde(skip_serializing_if = "..")]` -- omits it conditionally, which
    /// is worse than unconditionally: the operand is present in the cases that
    /// happen to be tested and absent in the ones that are not.
    pub skip_serializing_if: Option<SpannedValue<String>>,
}

impl PayloadInput {
    /// Every field of this payload, in declaration order.
    ///
    /// One statement of "what are this payload's fields", so a reader of either
    /// consumer cannot be looking at a shape the other silently skips. The match
    /// is exhaustive over [`Data`] with **no `_` arm** on purpose: the whole
    /// defect this method exists to retire was a shape that fell through.
    #[must_use]
    pub fn fields(&self) -> Vec<&PayloadField> {
        match &self.data {
            Data::Struct(fields) => fields.iter().collect(),
            Data::Enum(variants) => variants
                .iter()
                .flat_map(|variant| variant.fields.iter())
                .collect(),
        }
    }

    /// The fields that must implement `evidence_schema::Operand`.
    ///
    /// A variant's fields are operands exactly as a struct's are: which of the
    /// enum's arms is inhabited at runtime is not knowable at compile time, so
    /// every arm's fields carry the obligation.
    #[must_use]
    pub fn operand_fields(&self) -> Vec<&PayloadField> {
        self.fields()
            .into_iter()
            .filter(|field| field.is_operand())
            .collect()
    }
}

impl PayloadField {
    /// Whether this field must implement `evidence_schema::Operand`.
    #[must_use]
    pub fn is_operand(&self) -> bool {
        !self.context.is_present()
    }

    /// The suppressing attribute this field carries, if any, with its span.
    fn suppression(&self) -> Option<(&'static str, Span)> {
        if self.skip.is_present() {
            return Some(("skip", self.skip.span()));
        }
        if self.skip_serializing.is_present() {
            return Some(("skip_serializing", self.skip_serializing.span()));
        }
        self.skip_serializing_if
            .as_ref()
            .map(|value| ("skip_serializing_if", value.span()))
    }
}

/// Refuse any operand that a `serde` attribute would keep off the wire.
///
/// Errors accumulate across fields, so one build reports every offence rather
/// than making the author re-run to find the next.
///
/// # Errors
///
/// Returns an error naming each field whose operand would not be serialized.
pub fn reject_unserialized_operands(input: &PayloadInput) -> Result<()> {
    let refusals = input
        .fields()
        .into_iter()
        .filter_map(|field| {
            let (attribute, span) = field.suppression()?;
            let operand = field.ident.as_ref().map_or_else(
                || "this operand".to_owned(),
                |ident| format!("operand `{ident}`"),
            );
            Some(at(
                span,
                format!(
                    "`{attribute}` keeps {operand} off the wire, so a reader receives a \
                     classification where a diagnosis existed. An evidence payload's fields \
                     are its operands, and all of them are serialized. If this field is not \
                     an operand, move it off the payload rather than hiding it."
                ),
            ))
        })
        .collect::<Vec<_>>();

    if refusals.is_empty() {
        Ok(())
    } else {
        Err(Error::multiple(refusals))
    }
}
