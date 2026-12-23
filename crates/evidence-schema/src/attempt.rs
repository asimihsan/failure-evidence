// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The presentation-licensing rule for a set of blocked attempts.
//!
//! # The rule
//!
//! When several attempts at one goal all fail, the reporter faces a choice of
//! identity: *which* failure does the reader see? Presenting a specific typed
//! witness claims that removing it would have changed the outcome — a claim
//! the evidence only supports when the **same** witness blocked **every**
//! attempt. An attempt blocked by a *different* witness refutes that claim
//! outright; an attempt that stopped on a budget refutes nothing but leaves it
//! unproved. Either withdraws the licence, and the honest identity is then the
//! budget-classed failure itself, carrying a *canonical representative*
//! witness as an operand without reclassifying.
//!
//! [`Attempt::presentation`] is that judgement, stated once. Its three
//! variants are the only three outcomes there are, which is what keeps the
//! rule from decaying into a convention: a caller cannot reach the
//! representative witness without first having matched
//! [`Presentation::RepresentativeOnly`] and thereby seen that presenting it as
//! *the* identity is exactly what the evidence does not license.
//!
//! The witness carried by either variant is the minimum under the witness's
//! own order, so the same attempt multiset always yields an equal operand
//! however the attempts were ordered — a report must not change identity
//! because a scheduler reordered its inputs.
//!
//! # The comparison contract
//!
//! `W`'s [`Ord`] must agree with its [`Eq`], which is what the standard traits
//! already require of every implementor. A hand-written order that violates it
//! is a logic error, not unsoundness, but it takes the invariants above with
//! it: the two halves of the rule can then name different witnesses, and the
//! minimum can become attempt-order sensitive. Invariance is therefore stated
//! at the level of equality — the operand returned for a permuted multiset is
//! `Eq`-equal to the original, not necessarily the same element of the slice.
//!
//! # Why here
//!
//! The rule has zero domain references: it is generic over any ordered witness
//! with a proved-or-inconclusive attempt outcome, and it governs how a failure
//! may be *presented* — which is this crate's subject. Consumers restating it
//! locally each carry a copy that can drift from the others.

/// One attempt's outcome, in the only two shapes the licensing rule reads.
///
/// `W` is the typed witness a proof resolves to — the identity that would be
/// presented if it licensed presentation. An attempt that ended without a
/// proof (a budget stop, an exhausted portfolio, a divergence) is
/// [`Inconclusive`](Self::Inconclusive) and proves nothing: it neither names
/// a witness nor counts toward universality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Attempt<W> {
    /// The attempt was blocked and the proof resolved to this witness.
    Proved(W),
    /// The attempt ended without a proof; nothing may be concluded from it.
    Inconclusive,
}

/// What a set of attempts licenses a report to present.
///
/// The three variants are exhaustive and mutually exclusive, which is the
/// point of returning them as one value: the fourth combination two
/// independent `Option` queries can express — a licensed identity with no
/// representative — does not exist, and a caller who only wanted "the witness"
/// cannot obtain one without naming which of the two meanings it has.
#[derive(Debug, PartialEq, Eq, Hash)]
#[must_use]
pub enum Presentation<'attempts, W> {
    /// This witness blocked **every** attempt, so a report may present it as
    /// the failure identity.
    Licensed(&'attempts W),
    /// No witness blocked every attempt. The failure keeps its budget-classed
    /// identity; this is the canonical representative it carries as an
    /// operand, and presenting it as the identity would overclaim.
    RepresentativeOnly(&'attempts W),
    /// No attempt proved anything, so there is neither an identity to present
    /// nor an operand to carry.
    NothingProved,
}

// Hand-written rather than derived: `derive` would demand `W: Clone` and
// `W: Copy`, which this enum does not need — it holds a shared reference to a
// witness, never a witness.
impl<W> Clone for Presentation<'_, W> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<W> Copy for Presentation<'_, W> {}

impl<W> Attempt<W> {
    /// The proved witness, or `None` for an inconclusive attempt.
    #[must_use]
    pub const fn proved(&self) -> Option<&W> {
        match self {
            Self::Proved(witness) => Some(witness),
            Self::Inconclusive => None,
        }
    }
}

impl<W: Eq> Attempt<W> {
    /// The single witness that blocked **every** attempt, or `None`.
    ///
    /// The exact arithmetic: `Some(witness)` iff `attempts` is non-empty and
    /// every element is `Proved` with a witness equal to the first. A single
    /// inconclusive attempt, or a single attempt blocked by a different
    /// witness, withdraws the licence — and an empty slice proves nothing, so
    /// it also yields `None`.
    ///
    /// This is the bare predicate, on `Eq` alone, for a witness whose type
    /// carries no order. A witness that has one should ask
    /// [`Self::presentation`] instead, which answers the same question and the
    /// fallback question together, in a form that cannot be misread: reading
    /// `None` here says nothing about what may be presented in its place.
    #[must_use]
    pub fn universal(attempts: &[Self]) -> Option<&W> {
        let mut proved = attempts.iter().map(Self::proved);
        let first = proved.next()??;
        proved
            .all(|witness| witness == Some(first))
            .then_some(first)
    }
}

impl<W: Ord> Attempt<W> {
    /// What these attempts license a report to present.
    ///
    /// [`Licensed`](Presentation::Licensed) iff the same witness blocked every
    /// attempt (see [`Self::universal`]);
    /// [`RepresentativeOnly`](Presentation::RepresentativeOnly) when something
    /// was proved but not universally; [`NothingProved`] when nothing was
    /// proved at all — which includes the empty slice, since exhausting a
    /// deliberately non-exhaustive attempt set proves nothing by itself.
    ///
    /// Either witness is the minimum under `W`'s order, so it does not depend
    /// on the order the attempts were made in.
    ///
    /// [`NothingProved`]: Presentation::NothingProved
    pub fn presentation(attempts: &[Self]) -> Presentation<'_, W> {
        let Some(witness) = Self::representative(attempts) else {
            return Presentation::NothingProved;
        };
        if Self::universal(attempts).is_some() {
            Presentation::Licensed(witness)
        } else {
            Presentation::RepresentativeOnly(witness)
        }
    }

    /// The canonical representative among the proved witnesses, or `None`.
    ///
    /// Deliberately not public: returned on its own it is a witness with its
    /// licensing state stripped off, and the whole rule is that state.
    /// [`Self::presentation`] is the public form, which cannot hand it over
    /// anonymously.
    fn representative(attempts: &[Self]) -> Option<&W> {
        attempts.iter().filter_map(Self::proved).min()
    }
}
