// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the presentation-licensing rule, over synthetic witness multisets.
//!
//! The witness is a bare `u16` on purpose: the rule is generic over any
//! ordered witness, and exercising it with a non-domain type is what keeps a
//! domain assumption from hiding in the arithmetic. Every law carries its
//! negative control in the same test, so a law that could not fail would be
//! caught by its own control rather than passing vacuously.
//!
//! The named laws state properties — invariance, monotone withdrawal of the
//! licence, the boundaries. On their own a property suite is satisfiable by a
//! wrong function that is wrong *symmetrically*, so
//! [`the_judgement_matches_its_oracle`] pins the arithmetic pointwise against
//! an oracle written from the specification rather than from the
//! implementation, over a small witness alphabet that makes duplicates, ties
//! and universal multisets common instead of astronomically rare.

use evidence_schema::{Attempt, Presentation};
use proptest::prelude::*;

/// `None` is an inconclusive attempt; `Some(w)` is an attempt proved blocked
/// by witness `w`.
fn attempts_from(outcomes: &[Option<u16>]) -> Vec<Attempt<u16>> {
    outcomes
        .iter()
        .map(|outcome| outcome.map_or(Attempt::Inconclusive, Attempt::Proved))
        .collect()
}

/// The witness the judgement carries, whatever its licensing state. The
/// representative is not public — it is only ever reachable through a variant
/// that names what it means — so this is how the laws observe it.
fn carried(attempts: &[Attempt<u16>]) -> Option<u16> {
    match Attempt::presentation(attempts) {
        Presentation::Licensed(witness) | Presentation::RepresentativeOnly(witness) => {
            Some(*witness)
        }
        Presentation::NothingProved => None,
    }
}

/// The witness the judgement *licenses as the identity*, or `None`.
fn licensed(attempts: &[Attempt<u16>]) -> Option<u16> {
    match Attempt::presentation(attempts) {
        Presentation::Licensed(witness) => Some(*witness),
        Presentation::RepresentativeOnly(_) | Presentation::NothingProved => None,
    }
}

proptest! {
    /// The law: **the judgement is exactly its specification.** Not a property
    /// the arithmetic happens to have, but the arithmetic itself, computed a
    /// second time from the rule as written -- a licence iff the attempts are
    /// non-empty and every one of them proved the same witness, and a carried
    /// operand that is the minimum proved witness. The alphabet is `0..6` and
    /// the vectors are short, so duplicate witnesses, ties and wholly
    /// universal multisets are ordinary generated cases rather than accidents.
    #[test]
    fn the_judgement_matches_its_oracle(
        outcomes in prop::collection::vec(prop::option::of(0_u16..6), 0..12),
    ) {
        let attempts = attempts_from(&outcomes);

        // The oracle, read off the rule and not off the implementation.
        let proved: Vec<u16> = outcomes.iter().flatten().copied().collect();
        let every_attempt_proved = proved.len() == outcomes.len();
        let universal_oracle = proved
            .first()
            .copied()
            .filter(|first| every_attempt_proved && proved.iter().all(|witness| witness == first));
        let representative_oracle = proved.iter().copied().min();

        prop_assert_eq!(Attempt::universal(&attempts).copied(), universal_oracle);
        prop_assert_eq!(licensed(&attempts), universal_oracle);
        prop_assert_eq!(carried(&attempts), representative_oracle);
    }

    /// The law: **the universal witness is invariant in the attempt count.**
    /// However many attempts there were, all proved blocked by the same
    /// witness licenses that witness -- and one attempt proved blocked by a
    /// different witness withdraws the licence at any count.
    #[test]
    fn the_universal_witness_is_attempt_count_invariant(
        witness in any::<u16>(),
        count in 1_usize..40,
        divergent in any::<u16>(),
    ) {
        let attempts = vec![Attempt::Proved(witness); count];
        prop_assert_eq!(Attempt::universal(&attempts), Some(&witness));

        // Negative control: one divergent proof, anywhere, withdraws the
        // licence regardless of how many agreeing proofs surround it.
        prop_assume!(divergent != witness);
        for position in 0..=count {
            let mut split = attempts.clone();
            split.insert(position, Attempt::Proved(divergent));
            prop_assert_eq!(Attempt::universal(&split), None);
        }
    }

    /// The law: **one inconclusive attempt withdraws the licence.** An attempt
    /// that proved nothing cannot corroborate a witness. It refutes nothing
    /// either -- but the licence is to present a claim the evidence
    /// establishes, and its mere presence means the evidence no longer does.
    #[test]
    fn one_inconclusive_attempt_withdraws_the_licence(
        witness in any::<u16>(),
        count in 1_usize..40,
        position_seed in any::<prop::sample::Index>(),
    ) {
        let attempts = vec![Attempt::Proved(witness); count];
        // Vacuity guard: without the inconclusive attempt the witness IS
        // universal, so the `None` below is the insertion's doing.
        prop_assert_eq!(Attempt::universal(&attempts), Some(&witness));

        let mut broken = attempts;
        broken.insert(position_seed.index(count + 1), Attempt::Inconclusive);
        prop_assert_eq!(Attempt::universal(&broken), None);
        // The witness survives as an operand; only the licence is gone.
        prop_assert_eq!(licensed(&broken), None);
        prop_assert_eq!(carried(&broken), Some(witness));
    }

    /// The law: **the judgement is permutation-invariant.** The same attempt
    /// multiset yields the same licence and the same operand whatever order
    /// the attempts were made in, because universality is order-blind and the
    /// operand is the minimum under the witness's total order.
    #[test]
    fn the_judgement_is_permutation_invariant(
        (original, shuffled) in prop::collection::vec(any::<Option<u16>>(), 0..40)
            .prop_flat_map(|outcomes| (Just(outcomes.clone()), Just(outcomes).prop_shuffle())),
    ) {
        let in_order = attempts_from(&original);
        let permuted = attempts_from(&shuffled);
        prop_assert_eq!(licensed(&in_order), licensed(&permuted));
        prop_assert_eq!(carried(&in_order), carried(&permuted));
    }

    /// The law: **a universal witness is its own representative.** When the
    /// licence to present a specific identity is granted, the operand agrees
    /// with it -- the two judgements cannot name different witnesses.
    #[test]
    fn a_universal_witness_is_its_own_representative(
        outcomes in prop::collection::vec(any::<Option<u16>>(), 0..40),
    ) {
        let attempts = attempts_from(&outcomes);
        if let Some(witness) = Attempt::universal(&attempts) {
            prop_assert_eq!(carried(&attempts), Some(*witness));
        }
        // Vacuity guard for the generated case: the conditional above fires
        // on the deterministic control below even if generation never
        // produces a universal multiset.
        let controlled = [Attempt::Proved(7_u16), Attempt::Proved(7)];
        prop_assert_eq!(Attempt::universal(&controlled), Some(&7));
        prop_assert_eq!(licensed(&controlled), Some(7));
        prop_assert_eq!(carried(&controlled), Some(7));
    }
}

/// The law: **empty attempts yield neither judgement.** No attempt is not
/// evidence of anything: nothing was proved, so nothing may be presented and
/// nothing can represent.
#[test]
fn empty_attempts_yield_neither() {
    assert_eq!(Attempt::<u16>::universal(&[]), None);
    assert_eq!(
        Attempt::<u16>::presentation(&[]),
        Presentation::NothingProved
    );

    // Negative control: a single proved attempt grants both, so the `None`s
    // above are the emptiness's doing, not a constant function.
    let one = [Attempt::Proved(3_u16)];
    assert_eq!(Attempt::universal(&one), Some(&3));
    assert_eq!(Attempt::presentation(&one), Presentation::Licensed(&3));
}

/// The law: **all-inconclusive attempts yield neither judgement**, however
/// many there were — a thousand budget stops prove exactly as much as none.
#[test]
fn all_inconclusive_attempts_yield_neither() {
    let attempts = [Attempt::<u16>::Inconclusive; 12];
    assert_eq!(Attempt::universal(&attempts), None);
    assert_eq!(
        Attempt::presentation(&attempts),
        Presentation::NothingProved
    );

    // Negative control: one proof among the inconclusive attempts restores an
    // operand (though never the licence).
    let mut with_proof = attempts.to_vec();
    with_proof.push(Attempt::Proved(9));
    assert_eq!(Attempt::universal(&with_proof), None);
    assert_eq!(
        Attempt::presentation(&with_proof),
        Presentation::RepresentativeOnly(&9)
    );
}

/// The law: **the representative is the minimum witness**, so it depends on
/// the multiset — this is the vacuity guard proving permutation invariance is
/// not satisfied by a constant function.
#[test]
fn the_representative_follows_the_minimum() {
    let low = [Attempt::Proved(2_u16), Attempt::Proved(1)];
    let high = [Attempt::Proved(2_u16), Attempt::Proved(3)];
    assert_eq!(carried(&low), Some(1));
    assert_eq!(carried(&high), Some(2));
}
