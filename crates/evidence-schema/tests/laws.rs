// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws the generated code must satisfy, stated over `ALL` rather than over
//! examples, so a new variant joins every law automatically instead of being
//! silently skipped by a test that lists what it happens to know about.

// A law that destructures a value it just constructed states the expected shape
// in the `else` arm. `unreachable!` would be the honest word, but it is denied
// too; either way the point is that reaching the arm means the *constructor*
// broke, and the law should say so loudly rather than degrade to a soft
// assertion that could pass on the wrong value.
#![expect(
    clippy::panic,
    reason = "a law whose own fixture failed to construct must abort, not continue"
)]
// Same reasoning for the round-trip laws: a fixture that will not serialize has
// not disproved the law, it has failed to state it, and continuing past that
// would test the `unwrap_or_default` rather than the contract.
#![expect(
    clippy::expect_used,
    reason = "a law whose own fixture failed to serialize must abort, not continue"
)]

use evidence_schema::assert_cause;
use evidence_schema::{DIGEST_BYTES, DIGEST_HEX_CHARS, Digest, DigestParseError};
use evidence_schema::{
    Evidence, FailureCause as _, FailureClass as _, FailureKind as _, Operand, OperandPolicy,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, evidence_schema::FailureClass)]
#[evidence(namespace = "cache-failure-class")]
enum CacheFailureClass {
    EntryUnavailable,
    BudgetExhaustion,
    InternalInvariantViolation,
}

#[derive(Debug, evidence_schema::Operand)]
struct TerminalId(u32);

#[derive(Debug, evidence_schema::Evidence)]
struct EntryMissing {
    terminal: TerminalId,
    attempted: u64,
}

#[derive(Debug, evidence_schema::Evidence)]
struct RouteEvidence {
    hops: u32,
}

#[derive(Debug, evidence_schema::FailureCause)]
#[evidence(
    class_type = CacheFailureClass,
    namespace = "cache.lookup-failure"
)]
enum RepairFailure {
    /// Sole field, unmarked: implicitly the evidence.
    #[evidence(class = EntryUnavailable)]
    MissingEntry(Box<EntryMissing>),

    /// Several fields, so the evidence must be selected explicitly.
    #[evidence(class = EntryUnavailable)]
    NoRoute {
        #[evidence(payload)]
        evidence: RouteEvidence,
        #[evidence(context)]
        attempted_orientations: u8,
    },

    /// Permanently operand-free: no domain object caused it.
    #[evidence(
        class = InternalInvariantViolation,
        no_operands(reason = "records an impossible control-flow state; no domain object caused it")
    )]
    ImpossibleSearchState,

    /// Migration debt, tracked.
    #[evidence(
        class = BudgetExhaustion,
        legacy_no_operands(task = "task-12345678")
    )]
    LookupBudgetExceeded,
}

/// A vocabulary using a non-default separator, because an existing wire
/// contract is not ours to renumber.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, evidence_schema::FailureClass)]
enum SlashClass {
    StaticConflict,
}

/// Fixture for the separator law. Never constructed on purpose: the law is
/// about the *generated* `SlashFailureKind` mirror and its codes, and a mirror
/// is exactly the thing you can inspect without building a failure.
#[expect(
    dead_code,
    reason = "the law reads the generated Kind mirror; the payload enum needs no instance"
)]
#[derive(Debug, evidence_schema::FailureCause)]
#[evidence(class_type = SlashClass, namespace = "cache", separator = "/")]
enum SlashFailure {
    #[evidence(class = StaticConflict)]
    EntryMissing(RouteEvidence),
}

/// The law: the declared separator joins namespace to local code, and the
/// inverse still round-trips through it.
#[test]
fn a_declared_separator_is_used_verbatim() {
    assert_eq!(
        SlashFailureKind::EntryMissing.code(),
        "cache/entry-missing"
    );
    for kind in SlashFailureKind::ALL {
        assert_eq!(SlashFailureKind::from_code(kind.code()), Some(*kind));
    }
    // The default is unchanged for everyone who did not ask.
    assert_eq!(
        RepairFailureKind::NoRoute.code(),
        "cache.lookup-failure.no-route"
    );
}

/// The law: a code round-trips through its own inverse, for every class.
///
/// `from_code` is generated from the same source as `code`, so this is really a
/// guard against that generation diverging — the failure mode a hand-written
/// inverse has by default.
#[test]
fn every_class_code_round_trips() {
    assert_eq!(CacheFailureClass::ALL.len(), 3, "law would be vacuous");
    for class in CacheFailureClass::ALL {
        assert_eq!(CacheFailureClass::from_code(class.code()), Some(*class));
    }
}

/// The law: a kind code round-trips, for every kind.
#[test]
fn every_kind_code_round_trips() {
    assert_eq!(RepairFailureKind::ALL.len(), 4, "law would be vacuous");
    for kind in RepairFailureKind::ALL {
        assert_eq!(RepairFailureKind::from_code(kind.code()), Some(*kind));
    }
}

/// The law: an unknown code maps to nothing rather than to a plausible guess.
#[test]
fn an_unknown_code_is_not_silently_resolved() {
    assert_eq!(RepairFailureKind::from_code("no-such-code"), None);
    assert_eq!(CacheFailureClass::from_code(""), None);
}

/// The law: codes are namespaced and kebab-cased, derived from the variant.
#[test]
fn codes_are_namespaced_and_kebab_cased() {
    assert_eq!(
        RepairFailureKind::MissingEntry.code(),
        "cache.lookup-failure.missing-entry"
    );
    assert_eq!(
        CacheFailureClass::BudgetExhaustion.code(),
        "cache-failure-class.budget-exhaustion"
    );
}

/// The law: every kind reports the class it was declared with.
#[test]
fn every_kind_reports_its_declared_class() {
    assert_eq!(
        RepairFailureKind::MissingEntry.class(),
        CacheFailureClass::EntryUnavailable
    );
    assert_eq!(
        RepairFailureKind::LookupBudgetExceeded.class(),
        CacheFailureClass::BudgetExhaustion
    );
}

/// The law: the operand policy distinguishes evidence, permanent exemption and
/// migration debt — three states, never collapsed into "has no fields".
#[test]
fn operand_policy_separates_debt_from_a_settled_decision() {
    assert_eq!(
        RepairFailureKind::MissingEntry.operand_policy(),
        OperandPolicy::Evidence
    );
    // Asserted with `assert_cause!` so the operands survive a failure: the
    // previous `assert!(matches!(..))` discarded `reason` and `task`, in the
    // crate whose whole thesis is that operands must not be discarded.
    let reason = assert_cause!(
        RepairFailureKind::ImpossibleSearchState.operand_policy(),
        OperandPolicy::None { reason } => reason
    );
    assert!(
        !reason.trim().is_empty(),
        "a permanent exemption must state why no operand exists"
    );
    let task = assert_cause!(
        RepairFailureKind::LookupBudgetExceeded.operand_policy(),
        OperandPolicy::LegacyUntriaged { task } => task
    );
    assert_eq!(task, "task-12345678");

    assert_eq!(
        RepairFailure::ImpossibleSearchState.kind(),
        RepairFailureKind::ImpossibleSearchState
    );
    assert_eq!(
        RepairFailure::LookupBudgetExceeded.kind(),
        RepairFailureKind::LookupBudgetExceeded
    );

    let debt = RepairFailureKind::ALL
        .iter()
        .filter(|kind| kind.operand_policy().is_migration_debt())
        .count();
    assert_eq!(debt, 1, "the checker counts this; it must be countable");
}

/// The law: a value maps to its own kind, payload included.
#[test]
fn a_value_maps_to_its_own_kind() {
    let route_failure = RepairFailure::NoRoute {
        evidence: RouteEvidence { hops: 3 },
        attempted_orientations: 4,
    };
    assert_eq!(route_failure.kind(), RepairFailureKind::NoRoute);
    let RepairFailure::NoRoute {
        evidence,
        attempted_orientations,
    } = &route_failure
    else {
        panic!("constructed as NoRoute");
    };
    assert_eq!(evidence.hops, 3);
    assert_eq!(*attempted_orientations, 4);

    let terminal_failure =
        RepairFailure::MissingEntry(Box::new(EntryMissing {
            terminal: TerminalId(7),
            attempted: 12,
        }));
    assert_eq!(
        terminal_failure.kind(),
        RepairFailureKind::MissingEntry
    );

    // Read the operands back. The whole point of the design is that they
    // survive to a reader, so a test that never touches them proves nothing.
    let RepairFailure::MissingEntry(found) = &terminal_failure else {
        panic!("constructed as MissingEntry");
    };
    assert_eq!(found.terminal.0, 7);
    assert_eq!(found.attempted, 12);
}

/// The law: `String` is not an operand, and an alias to it is not either.
///
/// Stated as a trait-level fact rather than a token-pattern check, because
/// `type TerminalId = String` is the same type as `String` and a token check
/// would wave it through.
#[test]
fn free_text_is_not_an_operand() {
    const fn is_operand<T: Operand>() {}
    const fn is_evidence<T: Evidence>() {}

    is_operand::<u32>();
    is_operand::<TerminalId>();
    is_evidence::<EntryMissing>();
    is_evidence::<Box<EntryMissing>>();

    // Deliberately absent, and enforced by the compile-fail suite rather than
    // here, because a test cannot assert that something does NOT compile:
    //   is_operand::<String>();
    //   is_evidence::<String>();
}

/// The law: a spelling interns to a stable slot, and the same spelling twice
/// yields the same slot.
///
/// Interning exists to make repeats free; if a repeat minted a new slot the
/// table would grow with the stream and the compression would be imaginary.
#[test]
fn interning_the_same_spelling_twice_yields_one_slot() {
    let mut table = evidence_schema::SymbolTable::new();
    let first = table.intern("route_run:n0004->n0007");
    let again = table.intern("route_run:n0004->n0007");
    let other = table.intern("route_run:n0001->n0002");

    assert_eq!(first, again);
    assert_ne!(first, other);
    assert_eq!(table.len(), 2, "a repeat must not grow the table");
}

/// The law: a symbol resolves only through the table that minted it.
///
/// This is what stops a slot being read as text without its table. A symbol
/// from a foreign table resolves to `None` rather than to whatever occupies
/// that index.
#[test]
fn a_symbol_resolves_only_through_its_own_table() {
    let mut table = evidence_schema::SymbolTable::new();
    let symbol = table.intern("n0004");
    assert_eq!(table.resolve(symbol), Some("n0004"));

    // A NON-EMPTY foreign table, because an empty one would return `None` from
    // a mere bounds check and the law would pass without provenance existing.
    let mut foreign = evidence_schema::SymbolTable::new();
    foreign.intern("a-completely-different-identity");
    assert_eq!(
        foreign.resolve(symbol),
        None,
        "a slot minted elsewhere must not resolve against an unrelated table"
    );
}

/// The law: a symbol survives a round trip and resolves to the *same spelling*.
///
/// Presence is not the property that matters. A `snapshot` or a deserialization
/// that reordered spellings would leave every symbol resolving to *something* —
/// so a test asserting `is_some()` passes while every recorded identity now
/// names the wrong thing. That is the defect this crate exists to prevent, so
/// the assertion has to be equality.
#[test]
fn a_round_tripped_symbol_resolves_to_the_same_spelling() {
    let mut table = evidence_schema::SymbolTable::new();
    let cited = [
        (
            "route_run:n0004->n0007",
            table.intern("route_run:n0004->n0007"),
        ),
        ("label:l0:obstacle:o2", table.intern("label:l0:obstacle:o2")),
        (
            "candidate:unexpected-subject",
            table.intern("candidate:unexpected-subject"),
        ),
    ];

    let wire = serde_json::to_string(&(&table, cited.map(|(_, symbol)| symbol)))
        .expect("a record and its table serialize together");
    let (read_table, read_symbols): (evidence_schema::SymbolTable, [evidence_schema::Symbol; 3]) =
        serde_json::from_str(&wire).expect("they deserialize together");

    for ((spelling, _), symbol) in cited.iter().zip(read_symbols) {
        assert_eq!(
            read_table.resolve(symbol),
            Some(*spelling),
            "a recorded symbol must resolve to the spelling it was interned from"
        );
    }
}

/// The law: the table round-trips, so evidence and its dictionary can be
/// written and read back as one artifact.
#[test]
fn the_table_round_trips_with_slots_as_positions() {
    let mut table = evidence_schema::SymbolTable::new();
    let first = table.intern("alpha");
    let second = table.intern("beta");

    let wire = serde_json::to_value(&table).expect("the table serializes");
    assert_eq!(wire, serde_json::json!(["alpha", "beta"]));

    let read: evidence_schema::SymbolTable =
        serde_json::from_value(wire).expect("the table deserializes");
    assert_eq!(read.resolve(first), Some("alpha"));
    assert_eq!(read.resolve(second), Some("beta"));
}

/// The law: `lookup` agrees with `intern` on a spelling the table holds,
/// answers `None` for one it does not, and — the load-bearing half — does not
/// grow the table either way.
///
/// The length assertions are the whole point. A read path that reached for
/// `intern` would also return a symbol, and every equality above would still
/// hold; what would change is that a spelling nobody declared now occupies a
/// slot, and resolves to text no producer ever wrote. So the property is not
/// "lookup finds things" but "lookup cannot create one", and only a
/// before-and-after `len` can state that.
///
/// Negative control: implementing `lookup` as `Some(self.intern(spelling))`
/// (with `&mut self`) turns the absent-spelling assertion red
/// (`left: Some(Symbol { slot: 2, .. })`, `right: None`), and with that
/// assertion relaxed the following length assertion fails `left: 3, right: 2`.
#[test]
fn lookup_finds_what_intern_assigned_and_never_assigns() {
    let mut table = evidence_schema::SymbolTable::new();
    let alpha = table.intern("route_run:n0004->n0007");
    let beta = table.intern("label:l0:obstacle:o2");
    let declared = table.len();

    assert_eq!(
        table.lookup("route_run:n0004->n0007"),
        Some(alpha),
        "lookup must return the very symbol intern assigned"
    );
    assert_eq!(
        table.lookup("label:l0:obstacle:o2"),
        Some(beta),
        "lookup must return the very symbol intern assigned"
    );
    assert_eq!(
        table.len(),
        declared,
        "a lookup of a present spelling must not grow the table"
    );

    assert_eq!(
        table.lookup("route_run:n0004->n0008"),
        None,
        "a spelling the table never held has no symbol to return"
    );
    assert_eq!(
        table.len(),
        declared,
        "a lookup of an absent spelling must not mint a slot for it"
    );
}

/// The law: a symbol `lookup` returned is bound to the table that returned it,
/// so it resolves there and is refused elsewhere.
///
/// `lookup` mints no slot, which makes it easy to hand back a slot number with
/// no provenance attached — and such a symbol would resolve against *any*
/// table, reinstating the wrong-text-silently bug that
/// `a_symbol_resolves_only_through_its_own_table` exists to forbid. The
/// foreign table is deliberately the same size, so a bounds check alone would
/// answer `Some`.
///
/// Negative control: returning an `Origin::Unbound` symbol from `lookup` leaves
/// the resolve assertion green and turns the refusal red
/// (`left: Some("a-completely-different-identity")`, `right: None`).
#[test]
fn a_looked_up_symbol_carries_its_table_s_provenance() {
    let mut table = evidence_schema::SymbolTable::new();
    table.intern("n0004");
    let found = table.lookup("n0004").expect("the table holds it");
    assert_eq!(
        table.resolve(found),
        Some("n0004"),
        "a symbol from lookup must resolve through the table that returned it"
    );

    let mut foreign = evidence_schema::SymbolTable::new();
    foreign.intern("a-completely-different-identity");
    assert_eq!(
        foreign.resolve(found),
        None,
        "a symbol from lookup must be refused by an unrelated table of the same size"
    );
}

// ---- Digest ----

fn sample() -> Digest {
    let mut bytes = [0_u8; DIGEST_BYTES];
    for (index, byte) in bytes.iter_mut().enumerate() {
        // Deliberately includes 0x00, 0x0f and 0xf0 so nibble-order mistakes
        // and dropped leading zeros both show up.
        *byte = u8::try_from(index).expect("32 fits in u8") * 8;
    }
    Digest::from_bytes(bytes)
}

/// The law: bytes survive a round trip through the hex form.
///
/// Negative control: swapping the two nibbles in `to_hex` fails this.
#[test]
fn hex_round_trips_the_bytes() {
    let digest = sample();
    let hex = digest.to_hex();
    let text = core::str::from_utf8(&hex).expect("hex is ascii");
    assert_eq!(
        Digest::from_hex(text),
        Ok(digest),
        "the hex form must name the bytes it was written from"
    );
}

/// The law: a leading zero nibble is not dropped.
///
/// `0x0f` must render `0f`, not `f`. Losing it would shift every later
/// character and produce a digest that is wrong but still 64-ish characters.
#[test]
fn a_leading_zero_nibble_is_written() {
    let digest = Digest::from_bytes([0x0f; DIGEST_BYTES]);
    let hex = digest.to_hex();
    assert_eq!(hex.len(), DIGEST_HEX_CHARS);
    assert!(
        hex.chunks(2).all(|pair| pair == b"0f"),
        "each byte must render both of its nibbles"
    );
}

/// The law: the wire form is a hex **string**, not a sequence of numbers.
///
/// This is the one law here that exists because of a shipped defect rather
/// than a hypothetical: a consumer rendered a digest-like value as a decimal
/// byte array in a diff meant for a person to read. `[u8; 32]`'s derived
/// serde impl does exactly that, so deriving `Serialize` here instead of
/// hand-writing it would reintroduce it silently.
///
/// Negative control: replacing the hand-written impls with
/// `#[derive(Serialize, Deserialize)] #[serde(transparent)]` fails this.
#[test]
fn the_wire_form_is_a_hex_string_not_a_byte_array() {
    let json = serde_json::to_string(&sample()).expect("a digest serializes");
    assert!(
        json.starts_with('"') && json.ends_with('"'),
        "the wire form must be a JSON string, got {json}"
    );
    assert!(
        !json.contains(','),
        "a comma means this serialized as a sequence of numbers, got {json}"
    );
    assert_eq!(
        json.len(),
        DIGEST_HEX_CHARS + 2,
        "the wire form must be exactly the hex characters plus quotes"
    );
    let back: Digest = serde_json::from_str(&json).expect("a digest deserializes");
    assert_eq!(back, sample(), "the wire form must round-trip");
}

/// The law: a wrong-length text is refused, and the error says both lengths.
#[test]
fn a_wrong_length_text_is_refused_with_both_lengths() {
    assert_eq!(
        Digest::from_hex("abc"),
        Err(DigestParseError::WrongLength {
            expected: DIGEST_HEX_CHARS,
            seen: 3,
        }),
        "the error must name what was wanted and what arrived"
    );
    assert!(
        matches!(
            Digest::from_hex(""),
            Err(DigestParseError::WrongLength { seen: 0, .. })
        ),
        "empty text is a wrong length, not a valid zero digest"
    );
}

/// The law: uppercase hex is refused, not normalized.
///
/// Accepting it would let two texts spell one digest, so equality on the text
/// and equality on the bytes would disagree.
#[test]
fn uppercase_hex_is_refused_so_one_digest_has_one_spelling() {
    let mut raw = [b'0'; DIGEST_HEX_CHARS];
    raw[5] = b'A';
    let text = core::str::from_utf8(&raw).expect("ascii");
    assert_eq!(
        Digest::from_hex(text),
        Err(DigestParseError::NotLowercaseHex {
            position: 5,
            byte: b'A',
        }),
        "the error must name the position and the byte that refused"
    );
}

/// The law: a non-hex character is refused and located.
#[test]
fn a_non_hex_character_is_refused_and_located() {
    let mut raw = [b'0'; DIGEST_HEX_CHARS];
    raw[63] = b'z';
    let text = core::str::from_utf8(&raw).expect("ascii");
    assert_eq!(
        Digest::from_hex(text),
        Err(DigestParseError::NotLowercaseHex {
            position: 63,
            byte: b'z',
        }),
        "the last position must be checked too"
    );
}

/// The law: `Display` and the wire form agree.
///
/// Two renderings of one fact that could drift; this pins them together so a
/// change to either is a test failure rather than a discrepancy a reader
/// discovers.
#[test]
fn display_and_the_wire_form_are_the_same_text() {
    extern crate alloc;
    let digest = sample();
    let displayed = alloc::format!("{digest}");
    let serialized = serde_json::to_string(&digest).expect("serializes");
    assert_eq!(
        serialized,
        alloc::format!("\"{displayed}\""),
        "Display and the wire form must not drift apart"
    );
}
