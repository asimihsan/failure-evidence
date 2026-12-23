// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Content digests that travel in evidence.
//!
//! A digest names *what was measured* rather than *where it came from*, which is
//! why it belongs beside [`crate::Symbol`] rather than being one: there is no
//! table to resolve it against and no run it is scoped to. It is its own value.
//!
//! # Bytes, not hex
//!
//! Consumers reached here carrying `digest: String` holding 64 hex characters.
//! Storing the bytes instead buys four things, in descending order of importance:
//!
//! 1. **A malformed digest becomes unconstructible.** A `String` field admits
//!    `""`, `"digest"`, and a 63-character truncation, so consumers grew
//!    assertions like `assert!(!digest.is_empty())` and
//!    `assert_eq!(digest.len(), 64)` — runtime checks standing in for a type.
//! 2. `[u8; 32]` is an [`Operand`](crate::Operand) via the existing array impl,
//!    so a digest can sit in an evidence payload without the derive refusing it.
//!    A newtype over `String` cannot, by design.
//! 3. Comparison is a 32-byte compare rather than a 64-character one, and
//!    digests are compared on warm paths.
//! 4. Half the size in memory and on the wire.
//!
//! Hex is **presentation**: computed at the edge by [`Digest`]'s `Display`, never
//! stored beside the bytes. That is directive 3's rule for messages, and a digest
//! is the same shape of fact.
//!
//! # But the wire form is still hex
//!
//! `[u8; 32]` serializes through serde as a **32-element sequence of numbers**,
//! and a consumer already paid for that once: a baseline diff rendered as a
//! decimal byte array, unreadable to the person the diff existed for. So the wire
//! form here is deliberately a lowercase hex *string*, and
//! [`tests::the_wire_form_is_a_hex_string_not_a_byte_array`] is the law that keeps
//! it one. Encoding runs through a stack buffer, so this stays allocation-free
//! and `no_std`.
//!
//! # Lowercase only
//!
//! [`Digest::from_hex`] refuses uppercase. Accepting both would make two byte
//! sequences spell one digest, so equality on the text form and equality on the
//! bytes would disagree — the duplication class, in the type whose whole job is
//! to be a stable identity.

use core::fmt;
use core::fmt::Write as _;

use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Operand;

/// The number of bytes in a digest.
///
/// Fixed at SHA-256's width. A digest whose width is a parameter would mean the
/// type could no longer answer "are these the same digest" without also carrying
/// which algorithm produced it, and no consumer needs that yet.
pub const DIGEST_BYTES: usize = 32;

/// The number of characters in a digest's hex form.
pub const DIGEST_HEX_CHARS: usize = DIGEST_BYTES * 2;

/// A content digest.
///
/// See the module docs for why this holds bytes and renders hex.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest {
    bytes: [u8; DIGEST_BYTES],
}

impl Operand for Digest {}

impl Digest {
    /// The digest these bytes are.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; DIGEST_BYTES]) -> Self {
        Self { bytes }
    }

    /// The raw bytes, for hashing further or comparing.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; DIGEST_BYTES] {
        &self.bytes
    }

    /// The digest this lowercase hex text names.
    ///
    /// # Errors
    ///
    /// Returns [`DigestParseError::WrongLength`] when the text is not exactly
    /// [`DIGEST_HEX_CHARS`] characters, and [`DigestParseError::NotLowercaseHex`]
    /// when any character is outside `0-9a-f` — including uppercase, which is
    /// refused rather than normalized so that one digest has one spelling.
    pub fn from_hex(text: &str) -> Result<Self, DigestParseError> {
        let raw = text.as_bytes();
        if raw.len() != DIGEST_HEX_CHARS {
            return Err(DigestParseError::WrongLength {
                expected: DIGEST_HEX_CHARS,
                seen: raw.len(),
            });
        }
        let mut bytes = [0_u8; DIGEST_BYTES];
        for (index, byte) in bytes.iter_mut().enumerate() {
            let high = hex_value(raw[index * 2], index * 2)?;
            let low = hex_value(raw[index * 2 + 1], index * 2 + 1)?;
            *byte = (high << 4_u8) | low;
        }
        Ok(Self { bytes })
    }

    /// The lowercase hex form, written into a stack buffer.
    ///
    /// Returned as bytes rather than a `str` so this stays allocation-free; every
    /// byte written is ASCII, so the caller may treat it as UTF-8 without
    /// checking.
    #[must_use]
    pub fn to_hex(&self) -> [u8; DIGEST_HEX_CHARS] {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        let mut out = [0_u8; DIGEST_HEX_CHARS];
        for (index, byte) in self.bytes.iter().enumerate() {
            out[index * 2] = DIGITS[usize::from(byte >> 4_u8)];
            out[index * 2 + 1] = DIGITS[usize::from(byte & 0x0f_u8)];
        }
        out
    }
}

/// One hex character's value, or which position refused.
const fn hex_value(byte: u8, position: usize) -> Result<u8, DigestParseError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10_u8),
        _ => Err(DigestParseError::NotLowercaseHex { position, byte }),
    }
}

impl fmt::Display for Digest {
    /// Presentation, computed here and stored nowhere.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Written as chars rather than via `from_utf8`, so there is no fallible
        // conversion to either discard or propagate: every byte `to_hex` produces
        // is an ASCII hex digit by construction.
        for byte in self.to_hex() {
            f.write_char(char::from(byte))?;
        }
        Ok(())
    }
}

/// Reading a digest from text failed.
///
/// Each variant carries what was actually seen, so a reader can act without
/// reproducing: a bare "invalid digest" would leave them counting characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestParseError {
    /// The text was not the right number of characters.
    WrongLength {
        /// How many characters a digest has.
        expected: usize,
        /// How many arrived.
        seen: usize,
    },
    /// A character was not lowercase hex.
    NotLowercaseHex {
        /// Which character position refused, zero-based.
        position: usize,
        /// The byte at that position.
        byte: u8,
    },
}

impl fmt::Display for DigestParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength { expected, seen } => write!(
                f,
                "a digest is {expected} hex characters, but {seen} were given"
            ),
            Self::NotLowercaseHex { position, byte } => write!(
                f,
                "byte {byte:#04x} at position {position} is not lowercase hex; \
                 uppercase is refused so one digest has one spelling"
            ),
        }
    }
}

impl core::error::Error for DigestParseError {}

impl Serialize for Digest {
    /// Serializes as a lowercase hex string.
    ///
    /// Not as `[u8; 32]`: serde would render that as 32 decimal numbers, which a
    /// consumer already shipped once in a diff meant for a human to read.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let hex = self.to_hex();
        let text = core::str::from_utf8(&hex).map_err(serde::ser::Error::custom)?;
        serializer.serialize_str(text)
    }
}

impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct HexVisitor;

        impl Visitor<'_> for HexVisitor {
            type Value = Digest;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    formatter,
                    "a {DIGEST_HEX_CHARS}-character lowercase hex digest"
                )
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Digest, E> {
                Digest::from_hex(v).map_err(E::custom)
            }
        }

        deserializer.deserialize_str(HexVisitor)
    }
}

/// A digest must stay an [`Operand`], or it cannot sit in an evidence payload —
/// which is the entire reason this type exists rather than a `String`.
const _: fn() = || {
    const fn assert_operand<T: Operand>() {}
    assert_operand::<Digest>();
};
