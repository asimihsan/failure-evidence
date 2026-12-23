// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The recorded form of a failure, with no place to put a hand-written string.
//!
//! # The defect this exists to retire
//!
//! [`evidence_schema`] makes a failure's operands **exist**: an operand-free
//! variant is a compile error unless justified in writing. That is only half a
//! guarantee, because a failure *travels*. It is produced where it happened and
//! read somewhere else entirely, and every boundary it crosses is a chance to
//! throw the operands away.
//!
//! A transport that copies only selected fields can lose relevant operands.
//! Several distinct failures can then produce identical records.
//! Preserving the typed payload lets the reader distinguish them.
//!
//!
//!
//!
//! The two halves are different guarantees and it is easy to believe one covers
//! the other:
//!
//! | Guarantee | Bought by |
//! | --- | --- |
//! | operands **exist** | `#[derive(FailureCause)]` rejecting an operand-free variant |
//! | operands **survive** | this crate: a sealed transport with one typed constructor |
//!
//! A producer-side FailureCause bound ensures the cause has a schema.
//! A transport that keeps only a Display string still discards its structure.
//!
//!
//!
//! # The four layers
//!
//! | Layer | Is | Produced by |
//! | --- | --- | --- |
//! | Cause | the typed enum owning the operands | the crate where the failure happens |
//! | Identity | `code`, `class` | derived from the cause, never written |
//! | Evidence | the operands, serialized | [`serde`], never a hand-written projection |
//! | Presentation | message, suggestion, spans | rendered at the UI edge, keyed by `code` |
//!
//! [`Diagnostic`] holds the first three. It deliberately has **no message
//! field**: a stored sentence is a second copy of a fact the evidence already
//! carries, and two copies of one fact are what drift. Render at the edge.
//! [`SerializedDiagnostic`] is the producer-only serialized view, while
//! [`DecodedDiagnostic`] is the separate reader view; keeping those types
//! distinct prevents deserialized input from being mistaken for producer
//! authority.
//!
//! # Why evidence is serialized rather than projected
//!
//! A hand-written projection compiles when it drops a field. No test fails, no
//! gate goes red, and the reader silently receives a classification where a
//! diagnosis existed. Serializing the cause inverts that: omitting a field
//! requires writing `#[serde(skip)]` at the *definition* site, where review sees
//! it and has to agree.
//!
//! # The forcing function is an absence
//!
//! [`Diagnostic`]'s fields are private and [`Diagnostic::of`] is the only
//! constructor. Adding a typed constructor *beside* a public struct literal
//! would change nothing, because every existing call site would keep compiling.
//! Sealing it means `cargo check` enumerates the sites for you, and the
//! migration list is complete by construction rather than by grep.

use std::fmt::{self, Debug};

use evidence_schema::{FailureCause, FailureClass as _, FailureKind};
use serde::ser::SerializeStruct as _;
use serde::{Deserialize, Serialize};

/// Why a cause's operands could not be captured.
///
/// Mirrors [`serde_json::error::Category`] rather than carrying the message,
/// because the classification is what a reader can act on and the message is
/// presentation. A capture failure is a defect in the cause's `Serialize`
/// implementation, not a runtime condition to be handled.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptureFailure {
    /// The cause's `Serialize` implementation rejected the value — for example
    /// a map with non-string keys, which JSON cannot represent.
    UnrepresentableData,
    /// Serialization produced syntactically invalid output.
    MalformedOutput,
    /// The writer failed, or ended early.
    WriterFailed,
}

impl fmt::Display for CaptureFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match *self {
            Self::UnrepresentableData => "the cause's Serialize implementation rejected the value",
            Self::MalformedOutput => "serialization produced invalid output",
            Self::WriterFailed => "the writer failed or ended early",
        };
        f.write_str(text)
    }
}

impl CaptureFailure {
    fn classify(error: &serde_json::Error) -> Self {
        match error.classify() {
            serde_json::error::Category::Data => Self::UnrepresentableData,
            serde_json::error::Category::Syntax => Self::MalformedOutput,
            serde_json::error::Category::Io | serde_json::error::Category::Eof => {
                Self::WriterFailed
            }
        }
    }
}

/// The operands, or the reason there are none.
///
/// Not an `Option`. "This cause carries no operands" and "this cause carries
/// operands that could not be captured" are different facts with different
/// fixes, and `None` would collapse them into the absence that reads like
/// nothing went wrong.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    deny_unknown_fields,
    tag = "availability",
    content = "operands",
    rename_all = "camelCase"
)]
pub enum CapturedEvidence {
    /// The cause serialized; these are its operands.
    Captured(serde_json::Value),
    /// The cause did not serialize, for this reason.
    Uncapturable(CaptureFailure),
}

impl CapturedEvidence {
    /// The operands when they were captured.
    #[must_use]
    pub const fn operands(&self) -> Option<&serde_json::Value> {
        match self {
            Self::Captured(value) => Some(value),
            Self::Uncapturable(_) => None,
        }
    }

    /// Why the operands are absent, when they are.
    #[must_use]
    pub const fn failure(&self) -> Option<CaptureFailure> {
        match self {
            Self::Captured(_) => None,
            Self::Uncapturable(failure) => Some(*failure),
        }
    }
}

/// One recorded failure: what it was, what it was about, and its operands.
///
/// `S` is the **subject** — what the failure is about. Use `()` when the
/// failure is about the run itself, and a typed subject when it is about a
/// specific object, so that identity stays a field rather than becoming part of
/// a sentence. For example, use a typed cache key as the subject.
/// A reader can resolve and display it without parsing a message.
///
/// There is no `message` field, and that is the design. See the crate docs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic<S, K> {
    kind: K,
    subject: S,
    evidence: CapturedEvidence,
}

impl<S, K: FailureKind> Diagnostic<S, K> {
    /// Record `cause` as a diagnostic about `subject`.
    ///
    /// The only constructor. Identity comes from the cause's own
    /// `#[evidence(..)]` attributes and the operands come from its `Serialize`
    /// implementation, so neither can be restated — or omitted — here.
    pub fn of<C>(subject: S, cause: &C) -> Self
    where
        C: FailureCause<Kind = K> + Serialize + ?Sized,
    {
        Self {
            kind: cause.kind(),
            subject,
            evidence: match serde_json::to_value(cause) {
                Ok(value) => CapturedEvidence::Captured(value),
                Err(error) => CapturedEvidence::Uncapturable(CaptureFailure::classify(&error)),
            },
        }
    }

    /// This failure's identity, without its operands.
    #[must_use]
    pub const fn kind(&self) -> K {
        self.kind
    }

    /// The stable wire identifier. Presentation is keyed by this.
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.kind.code()
    }

    /// The class this failure belongs to.
    #[must_use]
    pub fn class(&self) -> K::Class {
        self.kind.class()
    }

    /// What the failure is about.
    #[must_use]
    pub const fn subject(&self) -> &S {
        &self.subject
    }

    /// The operands, or why there are none.
    #[must_use]
    pub const fn evidence(&self) -> &CapturedEvidence {
        &self.evidence
    }
}

/// Wire form: `code`, `class`, `subject`, `evidence`.
///
/// `class` is written even though it is a function of `code`, because a
/// consumer filtering by class should not need the code table to do it. It is
/// derived here rather than stored on the struct, so the two cannot disagree.
impl<S: Serialize, K: FailureKind> Serialize for Diagnostic<S, K> {
    fn serialize<Z: serde::Serializer>(&self, serializer: Z) -> Result<Z::Ok, Z::Error> {
        let mut record = serializer.serialize_struct("Diagnostic", 4)?;
        record.serialize_field("code", self.code())?;
        record.serialize_field("class", self.class().code())?;
        record.serialize_field("subject", &self.subject)?;
        record.serialize_field("evidence", &self.evidence)?;
        record.end()
    }
}

/// A complete diagnostic record ready to cross a serialization boundary.
///
/// The payload is private and the only producer is [`Self::from_diagnostic`],
/// which accepts an already sealed [`Diagnostic::of`] value. This matters even
/// though the value is serializable: a public payload or a convenience
/// constructor would let a caller write a classification, subject, or partial
/// evidence record by hand. The transport deliberately does not deserialize a
/// typed cause; a reader gets the recorded wire facts and chooses its own
/// presentation vocabulary.
///
/// The private payload makes direct construction fail at compile time:
///
/// ```compile_fail
/// use evidence_sink::SerializedDiagnostic;
///
/// let _forged = SerializedDiagnostic {};
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SerializedDiagnostic {
    wire: SerializedDiagnosticWire,
}

/// The sole wire shape emitted by [`SerializedDiagnostic`] and accepted by
/// [`DecodedDiagnostic`].
///
/// Keeping this type private prevents a caller from bypassing the transport's
/// constructor while `deny_unknown_fields` makes an accidental second record
/// shape fail at the boundary instead of being silently ignored.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct SerializedDiagnosticWire {
    code: String,
    class: String,
    subject: serde_json::Value,
    evidence: CapturedEvidence,
}

impl SerializedDiagnostic {
    /// Serializes a complete [`Diagnostic::of`] record into transport form.
    ///
    /// The diagnostic's subject must itself be serializable. Cause capture has
    /// already happened inside [`Diagnostic::of`], so all cause operands remain
    /// present in the resulting `evidence` field, including an explicit
    /// capture-failure state when the cause rejected serialization.
    #[must_use = "a serialized diagnostic must be handled or transported"]
    pub fn from_diagnostic<S, K>(diagnostic: &Diagnostic<S, K>) -> Result<Self, serde_json::Error>
    where
        S: Serialize,
        K: FailureKind,
    {
        serde_json::from_value(serde_json::to_value(diagnostic)?).map(|wire| Self { wire })
    }

    /// Returns the recorded wire code.
    #[must_use]
    pub fn code(&self) -> &str {
        &self.wire.code
    }

    /// Returns the recorded wire class.
    #[must_use]
    pub fn class(&self) -> &str {
        &self.wire.class
    }

    /// Returns the serialized subject without turning it into presentation.
    #[must_use]
    pub const fn subject(&self) -> &serde_json::Value {
        &self.wire.subject
    }

    /// Returns the captured evidence and its explicit availability state.
    #[must_use]
    pub const fn evidence(&self) -> &CapturedEvidence {
        &self.wire.evidence
    }
}

impl Serialize for SerializedDiagnostic {
    fn serialize<Z: serde::Serializer>(&self, serializer: Z) -> Result<Z::Ok, Z::Error> {
        self.wire.serialize(serializer)
    }
}

/// A decoded diagnostic received from a serialized transport boundary.
///
/// This is deliberately a different type from [`SerializedDiagnostic`]. A
/// producer may only create `SerializedDiagnostic` from a sealed diagnostic;
/// a reader may deserialize `DecodedDiagnostic` from bytes without gaining a
/// way to forge a producer value or accidentally feed reader data back into a
/// producer-only API.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedDiagnostic {
    wire: SerializedDiagnosticWire,
}

impl DecodedDiagnostic {
    /// Returns the recorded wire code.
    #[must_use]
    pub fn code(&self) -> &str {
        &self.wire.code
    }

    /// Returns the recorded wire class.
    #[must_use]
    pub fn class(&self) -> &str {
        &self.wire.class
    }

    /// Returns the serialized subject without turning it into presentation.
    #[must_use]
    pub const fn subject(&self) -> &serde_json::Value {
        &self.wire.subject
    }

    /// Returns the captured evidence and its explicit availability state.
    #[must_use]
    pub const fn evidence(&self) -> &CapturedEvidence {
        &self.wire.evidence
    }
}

impl Serialize for DecodedDiagnostic {
    fn serialize<Z: serde::Serializer>(&self, serializer: Z) -> Result<Z::Ok, Z::Error> {
        self.wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for DecodedDiagnostic {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        SerializedDiagnosticWire::deserialize(deserializer).map(|wire| Self { wire })
    }
}
