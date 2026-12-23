// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The `Operand` contract: which types may carry a fact inside typed failure
//! evidence.
//!
//! # Why this is its own crate
//!
//! [`Operand`] is a **contract**. `Symbol`, `SymbolTable` and `Digest` — over in
//! `evidence-schema` — are a **vocabulary**: the growing set of types that satisfy
//! it. They were one crate, and that coupled every consumer of the contract to the
//! vocabulary's rate of change.
//!
//! A consumer that needs only the trait can import it without the larger
//! vocabulary crate. Schema types still implement the same trait.
//!
//!
//!
//!
//!
//! # What the split does and does not buy
//!
//! It does not, on its own, stop that: a git dependency is pinned per
//! *repository*, and `evidence-schema` reaches this crate by path inside that same
//! repository, so both still move together. Saying otherwise would be the
//! comfortable version of this comment rather than the true one.
//!
//! What it buys is the decomposition that makes the real fix expressible. Once the
//! contract is a crate that essentially never changes, it can be **published with
//! a semantic version**, and cargo can then unify compatible versions across a
//! dependency graph instead of demanding byte-identical revisions. That is the
//! only mechanism that removes the lockstep rather than reducing how often it
//! bites, and it is not available to an item buried inside a churning crate.
//!
//! # The absence is the mechanism
//!
//! There is deliberately **no blanket impl**. Every implementation is either
//! written out here, written beside a type that satisfies the contract, or emitted
//! by `#[derive(evidence_schema::Operand)]` for an id newtype. That absence is the
//! whole design: it is what makes a `String` in an evidence payload a compile error
//! rather than a review comment.
//!
//! Note what the derive is and is not. It emits a bare marker impl and does not
//! inspect the wrapped type, so it is the author's explicit claim that a leaf is an
//! operand — the third rung of the correctness ladder (constructing the bad state
//! requires naming and justifying it), not the first. What it removes is the
//! *accidental* `String`; a deliberate `#[derive(Operand)] struct Id(String)` is
//! still writable, and is still wrong for the reason on [`Operand`] itself.
//!
//! Consumers should keep importing `evidence_schema::Operand`, which re-exports
//! this trait. It is the same trait — a re-export is not a copy — so an impl
//! written against either path satisfies a bound written against the other.

#![no_std]

/// A type usable as a single operand inside typed failure evidence.
///
/// Implemented for the primitives that are already self-describing. **Not**
/// implemented for `String`, `&str`, or any other free-text type: prose is
/// context, not an operand, and belongs in a `#[evidence(context)]` field where it
/// cannot be mistaken for one.
///
/// There is also deliberately no newtype exemption. A `CandidateSubjectId(String)`
/// is a `String` wearing a type name: it still carries text a reader cannot act on
/// programmatically, and admitting it would launder exactly what this contract
/// exists to refuse. Carry an interned `Symbol` and ship its table.
pub trait Operand {}

macro_rules! operand_for {
    ($($ty:ty),* $(,)?) => {
        $(impl Operand for $ty {})*
    };
}

operand_for!(
    bool, char, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64,
);

impl<T: Operand> Operand for Option<T> {}
impl<T: Operand, const N: usize> Operand for [T; N] {}

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "alloc")]
impl<T: Operand> Operand for alloc::vec::Vec<T> {}

// The smart pointers forward the contract because they are transparent. Boxing a
// cause to keep an enum small is a layout decision and must not change whether the
// payload counts as an operand — `evidence-schema` already forwarded `Evidence`
// through all three, while `Operand` forwarded through none, so a consumer that
// boxed a large typed cause was refused with no way to comply short of unboxing.
//
// These live here rather than beside the `Evidence` impls because the orphan rule
// requires it once the trait moved: `Box` and `Operand` would otherwise both be
// foreign to `evidence-schema`. Splitting a trait out relocates every impl for a
// foreign type along with it.
#[cfg(feature = "alloc")]
impl<T: Operand + ?Sized> Operand for alloc::boxed::Box<T> {}

#[cfg(feature = "alloc")]
impl<T: Operand + ?Sized> Operand for alloc::rc::Rc<T> {}

#[cfg(feature = "alloc")]
impl<T: Operand + ?Sized> Operand for alloc::sync::Arc<T> {}

#[cfg(test)]
mod tests {
    use super::Operand;

    /// The law: **the primitives are operands and free text is not.**
    ///
    /// Asserted by compilation rather than by a runtime check — the bound either
    /// resolves or the test does not build — because that is the guarantee the
    /// contract actually makes. A negative control cannot live here for the same
    /// reason: "`String` is refused" is a *compile* failure, so it is proved by the
    /// trybuild fixtures in `evidence-schema`, where the derive that reads this
    /// contract also lives.
    #[test]
    fn the_self_describing_primitives_satisfy_the_contract() {
        const fn assert_operand<T: Operand>() {}
        assert_operand::<bool>();
        assert_operand::<u32>();
        assert_operand::<i64>();
        assert_operand::<f64>();
        assert_operand::<char>();
        assert_operand::<usize>();
        assert_operand::<Option<u32>>();
        assert_operand::<[u8; 32]>();
        assert_operand::<Option<[i16; 4]>>();
    }
}
