// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed diagnostic causes whose operands cannot be silently omitted.
//!
//! # The defect this exists to retire
//!
//! An error variant can identify the rule that fired while omitting which
//! operands triggered it. An exhaustive match ensures that all variants
//! are classified. It cannot require fields in a variant.
//!
//! For example, a cache might report `EntryUnavailable` without the key that
//! was missing. A diagnosis needs both the identity and the relevant operands.
//!
//!
//!
//!
//!
//!
//!
//!
//! [`FailureCause`] does, via its derive: an operand-free variant is a
//! compile error unless it is justified in writing, next to the variant.
//!
//! # What is checked, and by whom
//!
//! The derive validates its own attribute syntax and then emits ordinary Rust
//! for `rustc` to check semantically. That split matters, because a derive
//! receives tokens rather than resolved types and cannot itself know whether a
//! class exists:
//!
//! | Property | Checked by |
//! | --- | --- |
//! | attribute grammar, duplicate keys, mutually exclusive keys | the derive |
//! | the named class exists | `rustc` name resolution |
//! | the class vocabulary is a real vocabulary | `rustc` trait solving |
//! | evidence really is evidence | `rustc` trait solving |
//! | codes are unique across repositories | separate downstream tooling |
//!
//! What none of them can prove is that a *semantically* correct class was
//! chosen. Naming is still a human judgement; this crate only guarantees that
//! one was made, recorded, and typed.
//!
//! # `no_std`
//!
//! The core API is `no_std` and allocation-free. Deliberately absent: terminal
//! rendering, source spans, backtraces, and any registration framework. Those
//! are policy layers with their own consumers, and binding them into the
//! foundation would make this crate unusable in the builds that need it most.
//!
//! The one exception is [`Symbol`] and [`SymbolTable`], behind the `alloc`
//! feature, which do serialize. They earn it: a symbol is a slot whose meaning
//! lives in its table, so a table that could not travel with the evidence would
//! leave a reader holding an unresolvable number. Serialization is not a policy
//! layer there — it is what makes the type honest.

#![no_std]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "derive")]
pub use evidence_derive::{Evidence, FailureCause, FailureClass, Operand};

use core::fmt::Debug;

/// Why a cause variant carries no operands.
///
/// The two exemptions are separate on purpose. Folding migration debt into the
/// permanent form makes the debt unmeasurable at exactly the moment it needs
/// measuring — and 709 variants of it is not something to lose track of.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum OperandPolicy {
    /// At least one field is verified as [`Evidence`].
    Evidence,

    /// Permanently and intentionally operand-free, with a written reason.
    ///
    /// Reserved for markers that genuinely have no operands — an impossible
    /// control-flow state has no domain object that caused it. If a reader
    /// could act on an operand, this is the wrong variant.
    None {
        /// Why no operand exists. Not "not yet done"; that is [`Self::LegacyUntriaged`].
        reason: &'static str,
    },

    /// Migration debt: operand-free, not yet triaged, tracked by task.
    ///
    /// The checker reports the count, forbids increases, and eventually rejects
    /// this variant outright.
    LegacyUntriaged {
        /// The task tracking enrichment, e.g. `"task-12345678"`.
        task: &'static str,
    },
}

impl OperandPolicy {
    /// Whether this policy represents debt rather than a settled decision.
    #[must_use]
    pub const fn is_migration_debt(self) -> bool {
        matches!(self, Self::LegacyUntriaged { .. })
    }
}

/// A fieldless enum defining a vocabulary of failure classes.
///
/// Implemented by `#[derive(FailureClass)]`. The trait is **not sealed**, and
/// cannot be: the class enums live in consumer repositories, and a derive
/// expansion there cannot implement a private supertrait from this crate —
/// macro expansion does not bypass item visibility. The guarantee is recovered
/// by the whole-tree checker, which rejects handwritten implementations in
/// owned repositories.
pub trait FailureClass: Copy + Debug + Eq + 'static {
    /// Every class in the vocabulary.
    ///
    /// Generated, so a new class cannot be omitted from an exhaustive test.
    const ALL: &'static [Self];

    /// The stable wire identifier for this class.
    fn code(self) -> &'static str;

    /// The inverse of [`Self::code`].
    ///
    /// Generated from the same source as `code`, never written twice. Writing
    /// an inverse mapping by hand is how a vocabulary acquires two spellings.
    fn from_code(code: &str) -> Option<Self>;
}

/// The generated payload-free mirror of a cause enum.
///
/// A cause enum cannot expose `ALL` itself: a payload variant has no
/// payload-free value to put in the slice. The mirror is what carries identity,
/// so identity is available without constructing a failure.
pub trait FailureKind: Copy + Debug + Eq + 'static {
    /// The class vocabulary this kind classifies into.
    type Class: FailureClass;

    /// Every kind in the enum.
    const ALL: &'static [Self];

    /// The stable, namespaced wire identifier.
    fn code(self) -> &'static str;

    /// The inverse of [`Self::code`].
    fn from_code(code: &str) -> Option<Self>;

    /// The class this kind belongs to.
    fn class(self) -> Self::Class;

    /// Whether this kind carries evidence, and if not, why not.
    fn operand_policy(self) -> OperandPolicy;
}

/// A payload-carrying error enum with a generated identity mirror.
pub trait FailureCause {
    /// The generated fieldless mirror.
    type Kind: FailureKind;

    /// This value's identity, without its payload.
    fn kind(&self) -> Self::Kind;
}

/// A type that can serve as the evidence payload of a cause variant.
///
/// **Deliberately has no blanket implementation.** That is the entire point: a
/// `String` does not implement it, and neither does `type TerminalId = String`,
/// because an alias is the same type. A `struct TerminalId(u32)` can implement
/// it explicitly. This turns "the variant has fields" — a field count, which
/// admits `NoRoute(String)` — into a property of the type.
///
/// The `on_unimplemented` message is load-bearing twice over. It is the sentence
/// a developer meets at 2am, and rustc's default for a generated bound is a
/// `note: required by a bound in ...` block naming a path inside *this* file —
/// which made the UI fixture pin an absolute path and a line number, so any edit
/// near the top of this file, or a different compile-cache wrapper, broke an
/// unrelated test. Curating the message removes both problems at once.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be the evidence of a failure",
    label = "this variant's payload is not evidence",
    note = "evidence must be a type whose fields name the operands a reader needs. \
            free text is not evidence: a `String` (or an alias for one) says what \
            happened in prose that no reader can act on programmatically.",
    note = "give the payload a struct or enum deriving `Evidence` whose fields are \
            typed operands -- an enum's obligation covers every field of every \
            variant -- and put any prose in an `#[evidence(context)]` field."
)]
pub trait Evidence {}

// The `Operand` contract lives in its own crate and is re-exported here.
//
// Split because a contract and a vocabulary were sharing a package: this trait is
// one line that has never changed, while `Symbol`, `SymbolTable` and `Digest` grow,
// and a consumer using only `Operand` was re-pinning for every vocabulary commit.
// Re-exported rather than moved-and-renamed so that `::evidence_schema::Operand` --
// which `evidence-derive` generates, and which every consumer already imports --
// keeps resolving. A re-export is not a copy: it is the same trait, so an impl
// written against either path satisfies a bound written against the other.
pub use evidence_operand::Operand;

impl<T: Evidence + ?Sized> Evidence for &T {}

#[cfg(feature = "alloc")]
mod alloc_impls {
    use super::Evidence;

    impl<T: Evidence + ?Sized> Evidence for alloc::boxed::Box<T> {}
    impl<T: Evidence + ?Sized> Evidence for alloc::rc::Rc<T> {}
    impl<T: Evidence + ?Sized> Evidence for alloc::sync::Arc<T> {}
}

// Core-only: the presentation-licensing rule is arithmetic over a slice of
// outcomes, so it needs neither `alloc` nor `serde` and carries no feature gate.
mod attempt;

pub use attempt::{Attempt, Presentation};

// `macro_rules!` costs nothing when unused, so asserting on a cause needs no
// feature gate and no second dependency in the consumer's dev-dependencies.
// `pub` because the module documents WHY the macro exists, and a private module
// renders in no rustdoc — which would make that rationale grep-only.
pub mod assert;

// Both need `serde`, which the `alloc` feature brings in, so both carry the same
// gate. Written out per item rather than sharing one attribute: inserting a
// module between a `#[cfg]` and the item it guards silently transfers the gate to
// the new item, which is exactly how `mod symbol;` briefly lost its own.
#[cfg(feature = "alloc")]
mod digest;
#[cfg(feature = "alloc")]
mod symbol;

#[cfg(feature = "alloc")]
pub use digest::{DIGEST_BYTES, DIGEST_HEX_CHARS, Digest, DigestParseError};
#[cfg(feature = "alloc")]
pub use symbol::{NamedSymbol, Symbol, SymbolTable};

/// Items the generated code needs, which callers should not name directly.
#[doc(hidden)]
pub mod __private {
    use super::Evidence;

    /// Discharge the "this field really is evidence" obligation.
    ///
    /// The generated `kind()` calls this on each selected evidence field. It
    /// does nothing at runtime; its only job is to give `rustc` a concrete
    /// bound to prove, so a `String` payload fails to compile rather than
    /// merely being a bad idea.
    #[inline]
    pub const fn assert_evidence<T: Evidence + ?Sized>(_value: &T) {}
}
