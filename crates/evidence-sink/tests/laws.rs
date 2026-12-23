// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! What a recorded diagnostic must guarantee.
//!
//! The laws are stated over the *shape* of the record rather than over one
//! example, because the defect being retired was not a wrong value — it was a
//! field that quietly stopped being there.
#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a law whose own fixture failed to construct must abort loudly, not degrade into a weaker assertion"
)]

use evidence_schema::assert_cause;
use evidence_schema::{FailureCause as _, FailureClass as _, FailureKind as _};
use evidence_sink::{CapturedEvidence, DecodedDiagnostic, Diagnostic, SerializedDiagnostic};
use serde::{Serialize, Serializer};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, evidence_schema::FailureClass)]
#[evidence(namespace = "cache-failure-class")]
enum CacheFailureClass {
    EntryUnavailable,
    InternalInvariantViolation,
}

#[derive(Debug, Serialize, evidence_schema::Operand)]
struct TerminalId(u32);

/// A rejection reason as a dense code rather than free text: `Operand` is not
/// implemented for `String`, so a stringly census no longer type-checks.
#[derive(Debug, Serialize, evidence_schema::Operand)]
struct RejectionCause(u32);

/// A payload with several operands, so "some evidence survived" and "all of it
/// survived" can be told apart. Checking the count distinguishes these cases.
#[derive(Debug, Serialize, evidence_schema::Evidence)]
struct MissingEntry {
    terminal: TerminalId,
    attempted: u64,
    evaluated: u64,
    causes: Vec<RejectionCause>,
}

#[derive(Debug, Serialize, evidence_schema::FailureCause)]
#[serde(rename_all = "camelCase", tag = "cause", content = "operands")]
#[evidence(class_type = CacheFailureClass, namespace = "cache", separator = "/")]
enum RepairFailure {
    #[evidence(class = EntryUnavailable)]
    MissingEntry(Box<MissingEntry>),

    #[evidence(
        class = InternalInvariantViolation,
        no_operands(reason = "records an impossible control-flow state; no domain object caused it")
    )]
    ImpossibleSearchState,
}

#[derive(Debug, evidence_schema::FailureCause)]
#[evidence(class_type = CacheFailureClass, namespace = "cache", separator = "/")]
enum UnserializableFailure {
    #[evidence(
        class = InternalInvariantViolation,
        no_operands(reason = "the fixture exists only to exercise capture failure")
    )]
    Rejected,
}

impl Serialize for UnserializableFailure {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        Err(serde::ser::Error::custom("fixture serialization refusal"))
    }
}

struct UnserializableSubject;

impl Serialize for UnserializableSubject {
    fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        Err(serde::ser::Error::custom("fixture subject refusal"))
    }
}

fn refusal() -> RepairFailure {
    RepairFailure::MissingEntry(Box::new(MissingEntry {
        terminal: TerminalId(7),
        attempted: 12,
        evaluated: 9,
        causes: vec![RejectionCause(11), RejectionCause(4)],
    }))
}

/// The law: **every** operand of the cause reaches the record.
///
/// Stated as an equality against the cause's own serialization rather than by
/// spot-checking fields. A field-by-field assertion is the same construction as
/// the field-by-field projection that caused the defect: both stop mentioning a
/// field on the day somebody removes it, and neither notices.
#[test]
fn every_operand_of_the_cause_reaches_the_record() {
    let cause = refusal();
    let record: Diagnostic<(), _> = Diagnostic::of((), &cause);

    let expected = serde_json::to_value(&cause).expect("the fixture serializes");
    assert_eq!(
        record.evidence().operands(),
        Some(&expected),
        "the record must carry the cause's serialization, not a projection of it"
    );

    // The equality above pins the design -- evidence IS the serialization --
    // but on its own it is close to a tautology: it compares the record against
    // the very call the constructor makes, so a field that vanished from both
    // sides at once would not disturb it. `#[serde(skip)]` is now refused by
    // the derive, so that particular route is a compile error; what the derive
    // structurally cannot see is a field whose own *type* serializes lossily,
    // since no macro on the outer type can read another type's `Serialize`.
    // These assertions name the operands, and are the layer that covers it.
    let operands = record
        .evidence()
        .operands()
        .and_then(|value| value.get("operands"))
        .expect("the refusal variant carries operands");
    assert_eq!(operands["terminal"], serde_json::Value::from(7_u32));
    assert_eq!(operands["attempted"], serde_json::Value::from(12_u64));
    assert_eq!(operands["evaluated"], serde_json::Value::from(9_u64));
    assert_eq!(
        operands["causes"]
            .as_array()
            .expect("the rejection census is a list")
            .len(),
        2,
        "the census must arrive whole; dropping it would lose typed evidence"
    );
}

/// The law: identity is derived, so the record and the cause cannot disagree
/// about what happened.
#[test]
fn identity_comes_from_the_cause_and_is_never_restated() {
    let cause = refusal();
    let record: Diagnostic<(), _> = Diagnostic::of((), &cause);

    assert_eq!(record.kind(), cause.kind());
    assert_eq!(record.code(), cause.kind().code());
    assert_eq!(record.class(), cause.kind().class());
    assert_eq!(record.code(), "cache/missing-entry");
}

/// The law: a cause with no operands still records, and its absence of evidence
/// is a captured empty payload rather than a capture failure.
///
/// The distinction matters: "this failure genuinely has nothing to say" and
/// "this failure had something to say and we lost it" must not look alike.
#[test]
fn an_operand_free_cause_records_a_capture_rather_than_a_failure() {
    let record: Diagnostic<(), _> = Diagnostic::of((), &RepairFailure::ImpossibleSearchState);
    assert_cause!(
        record.evidence(),
        CapturedEvidence::Captured(_),
        "an operand-free cause captured nothing successfully; that is not a capture failure"
    );
    assert_eq!(record.evidence().failure(), None);
}

/// The law: the subject is a field, never part of a sentence.
///
/// This fixture carries an object id as a typed field *and* interpolated
/// it into a message, so one fact had two representations at one boundary.
#[test]
fn the_subject_is_carried_as_a_field() {
    #[derive(Debug, PartialEq, Eq, Serialize)]
    struct IntentSubject {
        object_id: &'static str,
    }

    let subject = IntentSubject { object_id: "n0004" };
    let record = Diagnostic::of(subject, &refusal());
    assert_eq!(record.subject().object_id, "n0004");

    let wire = serde_json::to_value(&record).expect("the record serializes");
    assert_eq!(wire["subject"]["object_id"], "n0004");
}

/// The law: the wire form carries identity, subject and operands — and **no
/// message**.
///
/// A stored sentence is a second copy of what the evidence already says, and
/// two copies of one fact are what drift. Presentation is rendered at the edge
/// from `code`. This law is what stops a well-meaning change adding the field
/// back "for convenience".
#[test]
fn the_wire_form_has_no_message_field() {
    let record: Diagnostic<(), _> = Diagnostic::of((), &refusal());
    let wire = serde_json::to_value(&record).expect("the record serializes");

    let object = wire.as_object().expect("a diagnostic is a JSON object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["class", "code", "evidence", "subject"],
        "the record's key set is the contract; a message field is not part of it"
    );
}

/// The law: `class` on the wire is a function of `code`, computed at write
/// time, so the two cannot be set independently and drift apart.
#[test]
fn the_serialized_class_agrees_with_the_serialized_code() {
    for cause in [refusal(), RepairFailure::ImpossibleSearchState] {
        let record: Diagnostic<(), _> = Diagnostic::of((), &cause);
        let wire = serde_json::to_value(&record).expect("the record serializes");
        let code = wire["code"].as_str().expect("code is a string");
        let kind = <RepairFailure as evidence_schema::FailureCause>::Kind::from_code(code)
            .expect("a written code round-trips");
        assert_eq!(wire["class"], kind.class().code());
    }
}

/// The law: transport serialization is exactly the complete diagnostic wire,
/// and serde round-tripping does not alter any field.
#[test]
fn serialized_transport_is_exact_and_round_trips() {
    let diagnostic: Diagnostic<(), _> = Diagnostic::of((), &refusal());
    let transport = SerializedDiagnostic::from_diagnostic(&diagnostic)
        .expect("the complete diagnostic has a serializable subject");
    let expected = serde_json::to_value(&diagnostic).expect("the diagnostic serializes");
    let encoded = serde_json::to_value(&transport).expect("the transport serializes");
    assert_eq!(
        encoded, expected,
        "transport must not project or rewrite evidence"
    );

    let decoded: DecodedDiagnostic =
        serde_json::from_value(encoded).expect("the complete transport deserializes");
    assert_eq!(
        serde_json::to_value(&decoded).expect("decoded serializes"),
        expected
    );
    assert_eq!(decoded.code(), "cache/missing-entry");
    assert_eq!(
        decoded.class(),
        "cache-failure-class.entry-unavailable"
    );
    assert_eq!(decoded.subject(), &serde_json::Value::Null);
    assert!(decoded.evidence().operands().is_some());
}

/// The law: the transport accepts no partial or extended record shape.
#[test]
fn serialized_transport_rejects_partial_or_unknown_wire() {
    for wire in [
        serde_json::json!({
            "code": "cache/missing-entry",
            "class": "entry-unavailable",
            "subject": null,
        }),
        serde_json::json!({
            "code": "cache/missing-entry",
            "class": "entry-unavailable",
            "subject": null,
            "evidence": {"availability": "captured", "operands": {}},
            "message": "classification is not a diagnostic",
        }),
        serde_json::json!({
            "code": "cache/missing-entry",
            "class": "entry-unavailable",
            "subject": null,
            "evidence": {
                "availability": "captured",
                "operands": {},
                "extra": "not part of captured evidence"
            },
        }),
        serde_json::json!({
            "code": "cache/missing-entry",
            "class": "cache-failure-class.internal-invariant-violation",
            "subject": null,
            "evidence": {
                "availability": "uncapturable",
                "operands": "unrepresentableData",
                "extra": "not part of unavailable evidence"
            },
        }),
    ] {
        let result = serde_json::from_value::<DecodedDiagnostic>(wire);
        assert!(
            result.is_err(),
            "incomplete or extended wire must be rejected"
        );
    }
}

#[test]
fn capture_failure_is_explicit_and_round_trips() {
    let diagnostic: Diagnostic<(), _> = Diagnostic::of((), &UnserializableFailure::Rejected);
    let transport = SerializedDiagnostic::from_diagnostic(&diagnostic)
        .expect("capture failure itself is serializable");
    assert_eq!(
        transport.evidence().failure(),
        Some(evidence_sink::CaptureFailure::UnrepresentableData),
        "producer evidence retains the explicit capture failure"
    );

    let encoded = serde_json::to_value(&transport).expect("transport serializes");
    let decoded: DecodedDiagnostic =
        serde_json::from_value(encoded).expect("capture failure transport deserializes");
    assert_eq!(
        decoded.evidence().failure(),
        Some(evidence_sink::CaptureFailure::UnrepresentableData)
    );
}

#[test]
fn subject_serialization_refusal_stops_transport_construction() {
    let diagnostic: Diagnostic<_, _> =
        Diagnostic::of(UnserializableSubject, &RepairFailure::ImpossibleSearchState);
    assert!(
        SerializedDiagnostic::from_diagnostic(&diagnostic).is_err(),
        "a transport cannot be complete when its subject cannot be serialized"
    );
}
