// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Interned identities: the only way to carry a textual identity as an operand.
//!
//! # Why a slot rather than a string
//!
//! An identity on a warm path — per-decision, per-candidate, per-iteration
//! evidence — is serialized thousands of times per run and compared for
//! equality in loops. Repeating each spelling can dominate the size of a
//! stream when many records reuse the same identity. A [`Symbol`] is a `u32`
//! and its spelling is emitted once.
//!
//! # Why the table is not optional
//!
//! A slot without its table is worse than the string it replaced: the reader
//! receives a number that resolves to nothing. So a [`Symbol`] is only readable
//! through the [`SymbolTable`] that minted it, and [`SymbolTable::resolve`] is
//! the only way to get a spelling back. There is no `Display` for `Symbol` and
//! no way to recover text from one alone — an evidence record that ships
//! symbols must ship its table, and code that forgets cannot compile a reader.
//!
//! # Why not an arena
//!
//! Interning already collapses the repeats, so the table allocates once per
//! *distinct* spelling and that set is small. A bump arena would optimize the
//! small set while forcing a lifetime parameter through every evidence type and
//! into serialization, which is the wrong trade at this size.

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

use serde::{Deserialize, Deserializer, Serialize};

use crate::Operand;

/// Which table minted a [`Symbol`].
///
/// In-memory provenance only. It is deliberately **not** serialized: pairing a
/// record with its table on the wire is done by co-location, and putting an id
/// beside every slot would pay, per symbol, the cost interning exists to avoid.
/// A deserialized symbol is therefore *unbound* and resolves against
/// whatever table it travelled with — which is the only table it could mean.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Origin {
    /// Minted by the table holding this id.
    Table(u64),
    /// Read back from a record, where provenance is co-location.
    #[default]
    Unbound,
}

/// An interned identity.
///
/// Deliberately opaque: no `Display`, no `as_str`, no `From<&str>`. The only
/// way in is [`SymbolTable::intern`] and the only way out is
/// [`SymbolTable::resolve`], which is what stops a symbol being read without
/// the table that gives it meaning.
///
/// Serializes as a bare slot, so the wire form is one integer.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Symbol {
    slot: u32,
    /// Excluded from equality and ordering on purpose: two symbols naming the
    /// same slot of the same run are the same identity whether one of them has
    /// been through a serialization round trip.
    #[serde(skip)]
    origin: Origin,
}

impl PartialEq for Symbol {
    fn eq(&self, other: &Self) -> bool {
        self.slot == other.slot
    }
}

impl Eq for Symbol {}

impl PartialOrd for Symbol {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Symbol {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.slot.cmp(&other.slot)
    }
}

impl core::hash::Hash for Symbol {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.slot.hash(state);
    }
}

impl Operand for Symbol {}

impl Symbol {
    /// The raw slot, for use as a dense array index.
    ///
    /// This is the *storage* view, not a spelling. Resolving to text still
    /// requires the table.
    #[must_use]
    pub const fn slot(self) -> u32 {
        self.slot
    }
}

/// The spellings a run's [`Symbol`]s resolve to.
///
/// Serializes as a plain array whose position *is* the slot, so the wire form
/// carries no redundant index that could disagree with the order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SymbolTable {
    spellings: Vec<Box<str>>,
    /// Excluded from the wire form and from equality: it identifies the *table
    /// object*, not the run's spellings, so two tables holding the same
    /// spellings are equal and a round trip does not change what a table means.
    #[serde(skip)]
    id: Origin,
}

impl Default for SymbolTable {
    fn default() -> Self {
        Self::new()
    }
}

impl SymbolTable {
    /// An empty table.
    ///
    /// Each call mints a distinct in-memory identity, which is what lets
    /// [`Self::resolve`] refuse a symbol another table minted.
    #[must_use]
    pub fn new() -> Self {
        // Relaxed is sufficient: the only requirement is that no two tables in
        // this process receive the same value, which a fetch_add guarantees
        // without any ordering relative to other memory.
        static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
        Self {
            spellings: Vec::new(),
            id: Origin::Table(NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed)),
        }
    }

    /// This spelling's symbol, assigning one on first sight.
    ///
    /// Linear in the number of *distinct* spellings. A table large enough for
    /// that to matter wants a memo beside it; at the sizes an evidence record
    /// reaches, the scan beats the hash map's allocation.
    pub fn intern(&mut self, spelling: &str) -> Symbol {
        // The already-present case IS `lookup`, so it is called rather than
        // rewritten: two scans over the same spellings are two chances to
        // disagree about which slot a position names, and one of them would keep
        // compiling while the other stopped recognising a name.
        if let Some(existing) = self.lookup(spelling) {
            return existing;
        }
        // A `Symbol` is a `u32` slot, so slots `0..=u32::MAX` are nameable and
        // this fires only on the attempt to add the 4_294_967_297th spelling.
        // That is 68 GB of `Box<str>` pointers before counting a byte of text,
        // and `intern` is linear in the count, so the scan above would not return
        // within any run that got there. The `(0_u32..)` range in that scan has
        // the same terminus one step earlier -- it panics on overflow in debug --
        // so this guard is the second of two, not the only one. On `wasm32` it is
        // unreachable outright, because `usize::MAX == u32::MAX`.
        //
        // Making it fallible would put a `Result` on every caller for a state no
        // caller can reach, so the panic is the honest terminus.
        #[expect(
            clippy::panic,
            reason = "a table that cannot name its own contents has no correct value to return"
        )]
        let slot = u32::try_from(self.spellings.len()).unwrap_or_else(|_| {
            panic!("a symbol table cannot hold more than u32::MAX + 1 spellings")
        });
        self.spellings.push(Box::from(spelling));
        self.symbol(slot)
    }

    /// This spelling's symbol if the table already holds it, without assigning
    /// one.
    ///
    /// The absence is the point. A reader that parses a rendered identity back
    /// has no authority to create entities: a spelling the record never
    /// declared is a defect to report, not a name to mint. Reaching for
    /// [`Self::intern`] there would succeed on a typo and hand back a symbol
    /// that resolves to text no producer ever wrote, which is the failure this
    /// module is built to refuse — so the read direction has to be able to say
    /// `None`.
    ///
    /// The returned symbol is bound to this table exactly as an interned one
    /// is, so [`Self::resolve`] accepts it.
    ///
    /// Linear, for the reason [`Self::intern`] is: the scan is over *distinct*
    /// spellings, and a table large enough for the difference to be measurable
    /// wants a memo built beside it rather than one hash map per table.
    #[must_use]
    pub fn lookup(&self, spelling: &str) -> Option<Symbol> {
        // Counting in `u32` rather than converting a `usize` position: there is
        // then no fallback value to invent for a case that cannot happen, and no
        // `as` to lose the top bits if it ever did.
        (0_u32..)
            .zip(self.spellings.iter())
            .find(|&(_, existing)| &**existing == spelling)
            .map(|(slot, _)| self.symbol(slot))
    }

    const fn symbol(&self, slot: u32) -> Symbol {
        Symbol {
            slot,
            origin: self.id,
        }
    }

    /// This symbol's spelling, or `None` if it came from another table.
    ///
    /// The `None` is load-bearing, and a *range* check does not deliver it: two
    /// unrelated tables both holding a slot 3 would each resolve the other's
    /// symbol to whatever occupies that index — the wrong text, silently, which
    /// is strictly worse than the string a slot replaced. So provenance is
    /// checked, not just bounds.
    ///
    /// A symbol read back from a record is *unbound* and resolves
    /// against any table, because on the wire a record and its table are paired
    /// by co-location and there is no other table it could have meant.
    #[must_use]
    pub fn resolve(&self, symbol: Symbol) -> Option<&str> {
        // Reject only when BOTH sides are bound and disagree. Either side may be
        // unbound: a deserialized table has no minting identity, and a
        // deserialized symbol has none either, so requiring a match would refuse
        // the very case the wire form exists to serve.
        if let (Origin::Table(minted), Origin::Table(mine)) = (symbol.origin, self.id)
            && minted != mine
        {
            return None;
        }
        self.spellings
            .get(usize::try_from(symbol.slot()).unwrap_or(usize::MAX))
            .map(|spelling| &**spelling)
    }

    /// How many distinct spellings the table holds.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.spellings.len()
    }

    /// Whether the table is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.spellings.is_empty()
    }
}

/// One interned identity travelling with the table that resolves it.
///
/// [`Symbol`] is deliberately opaque and table-bound, which is right for a warm
/// path where thousands of slots share one table. It is awkward for the other
/// common case: a **single** identity inside a cold failure record, where there is
/// no ambient table to resolve against and the record must be self-describing.
/// Consumers hit this immediately and reached for the thing this crate refuses —
/// a newtype over `String` — because it was the only shape that carried its own
/// meaning.
///
/// So this is that shape, done correctly: the slot and its table in one value, so
/// the identity is an [`Operand`] *and* resolvable by whoever reads the record.
///
/// # When not to use it
///
/// Not on a warm path. A table per identity defeats the point of interning — the
/// spelling is stored once per value rather than once per run. Use [`SymbolTable`]
/// directly and share it whenever many identities travel together; use this when a
/// record carries one identity and must stand alone.
#[derive(Debug, Clone, Serialize)]
pub struct NamedSymbol {
    symbols: Arc<SymbolTable>,
    symbol: Symbol,
}

/// Reading a [`NamedSymbol`] off the wire failed.
///
/// The variant carries what was actually seen, so a reader can act without
/// reproducing: a bare "invalid named symbol" would leave them diffing
/// payloads by eye.
///
/// Crate-private, and that is a decision rather than an oversight. Serde erases
/// every cause to `D::Error`, so the only way out of the decode path is this
/// type's `Display` — the presentation layer, computed from the operands it
/// holds. Exporting the enum without a public producer would publish an API no
/// caller can obtain a value of. A public checked admission
/// (`try_bind(Arc<SymbolTable>, Symbol)`) would give it one and is the
/// constructor this type will eventually want for *shared* tables, but that is
/// a second constructor with its own design question — see [`NamedSymbol::new`]
/// — and not this change's subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the visibility is the contract: crate-private because serde erases \
              the cause to D::Error, so there is no public producer to match on"
)]
pub(crate) enum NamedSymbolWireError {
    /// The slot does not name an entry of the table it travelled with.
    UnresolvableSlot {
        /// The slot the payload claimed.
        slot: u32,
        /// How many spellings the table that travelled with it holds, so the
        /// valid range (`0..spellings`) is readable from the error alone.
        spellings: usize,
    },
}

impl core::fmt::Display for NamedSymbolWireError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnresolvableSlot { slot, spellings } => write!(
                f,
                "slot {slot} does not resolve in the table it travelled with, \
                 which holds {spellings} spellings"
            ),
        }
    }
}

impl core::error::Error for NamedSymbolWireError {}

/// Validating deserialization: the wire form is refused before a value exists.
///
/// The derived implementation was a second constructor. [`NamedSymbol::new`]
/// interns into the table it stores, which is what makes [`NamedSymbol::spelling`]
/// total — but a derive reads `symbols` and `symbol` independently, so the
/// payload `{"symbols":[],"symbol":0}` built a value whose every read
/// (`Display`, `PartialEq`, `Ord`, `Hash` all route through `spelling`)
/// panicked. The invariant is therefore checked here, where the typed error can
/// still name the offending slot and the table size, instead of downstream,
/// where only a panic message could.
impl<'de> Deserialize<'de> for NamedSymbol {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        // `rename` is not cosmetic. A derived `Deserialize` asks the format for a
        // struct by name, and the derived `Serialize` above writes `NamedSymbol`,
        // so a helper named `Wire` would ask for a struct no producer ever wrote.
        // Self-describing formats discard the name and never notice; a
        // name-sensitive one refuses a perfectly valid payload before validation
        // is even reached. The name is part of the wire form, so it travels with
        // the wire struct.
        //
        // `deny_unknown_fields` tightens the contract the derive had, and that
        // is deliberate: an unrecognised key means the producer and this reader
        // disagree about the schema, and the derived behaviour -- ignore it and
        // build a value anyway -- is how a record silently loses the field that
        // answered the reader's question. Refusing is the same call
        // `SinkAccounting` makes (evidence-stream), and this repository carries
        // no backward-compatibility obligation to the looser shape. The cost is
        // real and named: a forward-extended payload is refused rather than
        // partially read, so extending this wire form means versioning it.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename = "NamedSymbol")]
        struct Wire {
            symbols: Arc<SymbolTable>,
            symbol: Symbol,
        }

        let wire = Wire::deserialize(deserializer)?;
        Self::try_from_wire(wire.symbols, wire.symbol).map_err(serde::de::Error::custom)
    }
}

/// Equality, ordering and hashing all follow the **spelling**, never the storage.
///
/// Derived implementations are wrong here, and a law caught it rather than review:
/// a [`SymbolTable`] carries a provenance id that is minted per table, so two
/// `NamedSymbol::new("node-a")` values compared unequal, and a serialization round
/// trip flipped that id to `Unbound` and made a value unequal to itself. Both are
/// nonsense for a type whose entire purpose is to name one identity and stay
/// readable off the wire.
impl PartialEq for NamedSymbol {
    fn eq(&self, other: &Self) -> bool {
        self.spelling() == other.spelling()
    }
}

impl Eq for NamedSymbol {}

impl PartialOrd for NamedSymbol {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for NamedSymbol {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.spelling().cmp(other.spelling())
    }
}

impl core::hash::Hash for NamedSymbol {
    /// Consistent with [`PartialEq`] by construction: both read the spelling and
    /// nothing else, so equal values hash equally even across a round trip.
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.spelling().hash(state);
    }
}

impl Operand for NamedSymbol {}

impl NamedSymbol {
    /// Interns `spelling` into a fresh table and names its slot.
    ///
    /// One table per value. That is deliberate for now and it is not free: this type
    /// pays a `Vec` allocation per identity, and interning collapses nothing because
    /// no two values share a table to collapse into. What the `Arc` buys is *size* --
    /// the struct is a pointer plus a slot rather than an inline table, which is what
    /// keeps an error enum carrying several identities under clippy's
    /// `result_large_err` threshold -- and a cheap `Clone`.
    ///
    /// Actual sharing needs a constructor that hands out symbols from one table and
    /// then seals it, so that a caller cannot intern into a table other values are
    /// already reading. Adding a `NamedSymbol::interned(&Arc<SymbolTable>, &str)` here
    /// would not be that: it could only clone the table to intern into it, which
    /// allocates *more* than this does while looking like it shares.
    #[must_use]
    pub fn new(spelling: &str) -> Self {
        let mut symbols = SymbolTable::new();
        let symbol = symbols.intern(spelling);
        Self {
            symbols: Arc::new(symbols),
            symbol,
        }
    }

    /// The wire pair, admitted only when the slot resolves in the table.
    ///
    /// Private on purpose: [`Self::new`] stays the sole public constructor, and
    /// this is the deserializer's way of proving the invariant `new` establishes
    /// by interning. The check *is* [`SymbolTable::resolve`] rather than a bounds
    /// comparison, so there is one statement of what "resolvable" means — a
    /// second `slot < len` here could drift from it. Provenance cannot refuse on
    /// this path: both sides of a deserialized pair are unbound, so the only
    /// `None` `resolve` can return is an out-of-range slot.
    fn try_from_wire(
        symbols: Arc<SymbolTable>,
        symbol: Symbol,
    ) -> Result<Self, NamedSymbolWireError> {
        if symbols.resolve(symbol).is_none() {
            return Err(NamedSymbolWireError::UnresolvableSlot {
                slot: symbol.slot(),
                spellings: symbols.len(),
            });
        }
        Ok(Self { symbols, symbol })
    }

    /// The spelling this names.
    ///
    /// Total rather than `Option`, unlike [`SymbolTable::resolve`]: the only
    /// constructor interns into the table it stores, and the deserializer admits
    /// a wire pair only after resolving it, so the slot is always resolvable.
    /// That is the whole reason this type exists.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "both admission paths guarantee resolvability -- `new` interns into the \
                  table it stores, and deserialization refuses an unresolvable slot before \
                  a value exists -- so there is no unresolvable state to return a value \
                  for; a sentinel string here would be a plausible lie in the one type \
                  whose job is to be resolvable"
    )]
    pub fn spelling(&self) -> &str {
        self.symbols
            .resolve(self.symbol)
            .expect("every admission path resolves the slot in the table it stores")
    }
}

impl core::fmt::Display for NamedSymbol {
    /// Presentation, computed from the slot and its table, stored nowhere.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.spelling())
    }
}

#[cfg(test)]
mod named_symbol_wire_tests {
    use alloc::string::ToString as _;
    use alloc::sync::Arc;

    use super::{NamedSymbol, NamedSymbolWireError, Symbol, SymbolTable};

    /// The raw wire pair with the derived, non-validating deserializer.
    ///
    /// This is the shape `NamedSymbol` itself had before validation landed. It
    /// exists so every rejection law below carries its negative control: a
    /// payload the raw shape *accepts* and the real type refuses is refused by
    /// the validation, not by serde failing to parse the shape.
    #[derive(serde::Deserialize)]
    struct RawWire {
        symbols: Arc<SymbolTable>,
        symbol: Symbol,
    }

    /// The law: **an out-of-range slot is a deserialization error, not a value.**
    ///
    /// Pinned to the exact payload from the defect report: the derived
    /// deserializer built this value, and its first `spelling()` — reached by
    /// `Display`, `PartialEq`, `Ord` and `Hash` alike — panicked.
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "the malformed wire must surface the typed constructor error"
    )]
    fn an_empty_table_with_any_slot_is_rejected() {
        let payload = r#"{"symbols":[],"symbol":0}"#;
        let error = serde_json::from_str::<NamedSymbol>(payload)
            .expect_err("an empty table cannot resolve any slot");
        let rendered = error.to_string();
        assert!(
            rendered.contains("slot 0") && rendered.contains("0 spellings"),
            "the error must name the offending slot and the table size, got: {rendered}"
        );

        let raw: RawWire = serde_json::from_str(payload).expect(
            "negative control: the raw derived shape \
                                                  accepts the payload the validation refuses",
        );
        assert!(raw.symbols.resolve(raw.symbol).is_none());
    }

    /// The law: **a slot one past the end is a deserialization error**, so the
    /// boundary is `slot < spellings`, not `slot <= spellings`.
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "the malformed wire must surface the typed constructor error"
    )]
    fn a_slot_one_past_the_end_is_rejected() {
        let payload = r#"{"symbols":["a"],"symbol":1}"#;
        let error = serde_json::from_str::<NamedSymbol>(payload)
            .expect_err("slot 1 in a one-entry table must be refused");
        let rendered = error.to_string();
        assert!(
            rendered.contains("slot 1") && rendered.contains("1 spellings"),
            "the error must name the offending slot and the table size, got: {rendered}"
        );

        let raw: RawWire = serde_json::from_str(payload).expect(
            "negative control: the raw derived shape \
                                                  accepts the payload the validation refuses",
        );
        assert!(raw.symbols.resolve(raw.symbol).is_none());
    }

    /// The law: **the typed error carries its operands**, matched as a variant
    /// rather than as prose, through the same constructor the deserializer uses.
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "fixed wire fixtures failing to parse are test defects"
    )]
    fn the_typed_error_names_the_slot_and_the_table_size() {
        let symbols: Arc<SymbolTable> =
            serde_json::from_str(r#"["a","b"]"#).expect("a two-entry table");
        let symbol: Symbol = serde_json::from_str("7").expect("a bare slot");
        assert_eq!(
            NamedSymbol::try_from_wire(Arc::clone(&symbols), symbol),
            Err(NamedSymbolWireError::UnresolvableSlot {
                slot: 7,
                spellings: 2,
            })
        );

        let resolvable: Symbol = serde_json::from_str("1").expect("a bare slot");
        let admitted = NamedSymbol::try_from_wire(symbols, resolvable)
            .expect("negative control: an in-range slot is admitted");
        assert_eq!(admitted.spelling(), "b");
    }

    use alloc::vec::Vec;

    use serde::Deserialize as _;
    use serde::Serialize as _;
    use serde::de::{Error as _, Visitor};
    use serde::ser::Impossible;

    /// The serde struct shape one side of the contract states.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Shape {
        name: Option<&'static str>,
        fields: Vec<&'static str>,
    }

    /// Records the struct a `Deserialize` implementation asks for, then
    /// refuses, so no value is built and only the request is observed.
    struct CaptureRequested<'capture>(&'capture mut Shape);

    /// Records the struct a `Serialize` implementation writes.
    struct CaptureWritten<'capture>(&'capture mut Shape);

    /// A differently shaped struct, so the assertions below observe the
    /// two sides rather than a constant.
    #[derive(serde::Deserialize)]
    #[expect(dead_code, reason = "only the requested struct shape is observed")]
    struct OtherName {
        symbol: Symbol,
    }

    impl<'de> serde::Deserializer<'de> for CaptureRequested<'_> {
        type Error = serde::de::value::Error;

        fn deserialize_struct<V: Visitor<'de>>(
            self,
            name: &'static str,
            fields: &'static [&'static str],
            _visitor: V,
        ) -> Result<V::Value, Self::Error> {
            self.0.name = Some(name);
            self.0.fields.extend_from_slice(fields);
            Err(Self::Error::custom("request captured"))
        }

        fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
            Err(Self::Error::custom(
                "a named-symbol payload must be requested as a struct",
            ))
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
            bytes byte_buf option unit unit_struct newtype_struct seq tuple
            tuple_struct map enum identifier ignored_any
        }
    }

    impl serde::ser::SerializeStruct for CaptureWritten<'_> {
        type Error = serde_json::Error;
        type Ok = ();

        fn serialize_field<T: serde::Serialize + ?Sized>(
            &mut self,
            key: &'static str,
            _value: &T,
        ) -> Result<(), Self::Error> {
            self.0.fields.push(key);
            Ok(())
        }

        fn end(self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    /// Every non-struct entry point: this serializer exists to observe one
    /// struct header, so anything else is the value having changed shape.
    macro_rules! refuse {
        ($($method:ident($($argument:ty),*);)*) => {
            $(fn $method(self, $(_: $argument),*) -> Result<Self::Ok, Self::Error> {
                Err(serde::ser::Error::custom("expected a struct"))
            })*
        };
    }

    impl serde::Serializer for CaptureWritten<'_> {
        type Error = serde_json::Error;
        type Ok = ();
        type SerializeMap = Impossible<(), serde_json::Error>;
        type SerializeSeq = Impossible<(), serde_json::Error>;
        type SerializeStruct = Self;
        type SerializeStructVariant = Impossible<(), serde_json::Error>;
        type SerializeTuple = Impossible<(), serde_json::Error>;
        type SerializeTupleStruct = Impossible<(), serde_json::Error>;
        type SerializeTupleVariant = Impossible<(), serde_json::Error>;

        fn serialize_struct(
            self,
            name: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeStruct, Self::Error> {
            self.0.name = Some(name);
            Ok(self)
        }

        fn serialize_some<T: serde::Serialize + ?Sized>(
            self,
            _value: &T,
        ) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        fn serialize_newtype_struct<T: serde::Serialize + ?Sized>(
            self,
            _name: &'static str,
            _value: &T,
        ) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        fn serialize_newtype_variant<T: serde::Serialize + ?Sized>(
            self,
            _name: &'static str,
            _index: u32,
            _variant: &'static str,
            _value: &T,
        ) -> Result<Self::Ok, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        fn serialize_tuple_struct(
            self,
            _name: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeTupleStruct, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        fn serialize_tuple_variant(
            self,
            _name: &'static str,
            _index: u32,
            _variant: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeTupleVariant, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        fn serialize_struct_variant(
            self,
            _name: &'static str,
            _index: u32,
            _variant: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeStructVariant, Self::Error> {
            Err(serde::ser::Error::custom("expected a struct"))
        }

        refuse! {
            serialize_bool(bool);
            serialize_i8(i8);
            serialize_i16(i16);
            serialize_i32(i32);
            serialize_i64(i64);
            serialize_u8(u8);
            serialize_u16(u16);
            serialize_u32(u32);
            serialize_u64(u64);
            serialize_f32(f32);
            serialize_f64(f64);
            serialize_char(char);
            serialize_str(&str);
            serialize_bytes(&[u8]);
            serialize_none();
            serialize_unit();
            serialize_unit_struct(&'static str);
            serialize_unit_variant(&'static str, u32, &'static str);
        }
    }

    /// The law: **the decoder asks for exactly the struct the encoder writes** —
    /// same name, same field keys, same order.
    ///
    /// JSON discards struct names, so every other law here is blind to half of
    /// this: the validating implementation delegates to a private helper
    /// struct, and a helper whose serde shape drifts from the derived
    /// `Serialize` would make a name-sensitive format refuse a *valid* payload
    /// before validation is reached.
    ///
    /// Both sides are observed rather than compared to a literal. Pinning one
    /// side to a written-down name would leave the law green after a
    /// producer-side rename, reorder or field rename — the exact drift it
    /// exists to catch — so the encoder's shape is captured from a real value
    /// and the decoder's request is captured from a real decode, and the two
    /// are compared to each other. The written-down `"NamedSymbol"` is asserted
    /// too, but only as a wire KAT on top of the pair.
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "a fixed valid payload failing to deserialize is the law failing"
    )]
    fn the_decoder_asks_for_exactly_the_struct_the_encoder_writes() {
        let mut written = Shape::default();
        NamedSymbol::new("azure-event-hubs")
            .serialize(CaptureWritten(&mut written))
            .expect("the encoder writes a struct");

        let mut requested = Shape::default();
        let outcome = NamedSymbol::deserialize(CaptureRequested(&mut requested));
        assert!(outcome.is_err(), "the capturing decoder builds nothing");

        assert_eq!(
            requested, written,
            "the decoder must ask for exactly the struct the encoder writes"
        );

        // A wire KAT on top of the pair: the shape is not merely self-consistent,
        // it is the one already published.
        assert_eq!(written.name, Some("NamedSymbol"));
        assert_eq!(written.fields, ["symbols", "symbol"]);

        // Vacuity guard: the same capturing decoder reports a different shape for
        // a differently shaped struct, so the agreement above is an observation
        // rather than a constant.
        let mut other = Shape::default();
        let other_outcome = OtherName::deserialize(CaptureRequested(&mut other));
        assert!(other_outcome.is_err(), "the control builds nothing either");
        assert_ne!(other, written);
        assert_eq!(other.name, Some("OtherName"));

        // And the ordinary path still round-trips, so the rename did not swap
        // one broken name for another: an in-range payload deserializes.
        let admitted: NamedSymbol = serde_json::from_str(r#"{"symbols":["a"],"symbol":0}"#)
            .expect("a valid payload must deserialize under the renamed helper");
        assert_eq!(admitted.spelling(), "a");
    }

    /// The law: **unknown wire fields are rejected**, so a misspelled key fails
    /// loudly instead of deserializing half a value.
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "unknown wire fields must be rejected by the deserializer"
    )]
    fn unknown_wire_fields_are_rejected() {
        let error =
            serde_json::from_str::<NamedSymbol>(r#"{"symbols":["a"],"symbol":0,"extra":true}"#)
                .expect_err("unknown fields must be rejected");
        assert!(error.to_string().contains("unknown field"));
    }
}

#[cfg(test)]
mod named_symbol_tests {
    use super::NamedSymbol;

    /// The law: **a `NamedSymbol` resolves its own spelling, including after a
    /// serialization round trip.**
    ///
    /// The round trip is the point rather than a flourish. `Symbol` deliberately
    /// drops its `Origin` on the wire, so a deserialized slot is `Unbound` and
    /// resolves against whatever table it travelled with. This type's guarantee is
    /// that the table it travelled with is *its own*, so a record read back from
    /// disk is still readable.
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "a serde failure here is the law failing, and the panic names which half"
    )]
    fn a_named_symbol_resolves_its_own_spelling_across_a_round_trip() {
        let named = NamedSymbol::new("azure-event-hubs");
        assert_eq!(named.spelling(), "azure-event-hubs");

        let json = serde_json::to_string(&named).expect("serialize");
        let read_back: NamedSymbol = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(read_back.spelling(), "azure-event-hubs");
        assert_eq!(read_back, named);
    }

    /// The law: **two `NamedSymbol`s are equal exactly when they name the same
    /// spelling**, so a consumer can compare identities without reaching inside.
    #[test]
    fn equality_follows_the_spelling_not_the_slot() {
        assert_eq!(NamedSymbol::new("node-a"), NamedSymbol::new("node-a"));
        assert_ne!(NamedSymbol::new("node-a"), NamedSymbol::new("node-b"));
    }

    /// The law: **hashing agrees with equality**, including across a round trip.
    ///
    /// Stated separately because the derived `Hash` would have read the table's
    /// provenance id, so two equal values could land in different buckets — a
    /// defect that shows up only as a missing map entry, never as a failed compare.
    #[test]
    #[expect(
        clippy::expect_used,
        reason = "a serde failure here is the law failing, and the panic names which half"
    )]
    fn hashing_agrees_with_equality_across_a_round_trip() {
        use core::hash::{Hash as _, Hasher};

        // A concrete hasher written here because this crate is `no_std`, so there is
        // no `DefaultHasher` and no `HashSet` to observe bucketing with. Any
        // deterministic hasher proves the property, which is that two equal values
        // feed the hasher identical bytes.
        #[derive(Default)]
        struct CountingHasher(u64);

        impl Hasher for CountingHasher {
            fn finish(&self) -> u64 {
                self.0
            }

            fn write(&mut self, bytes: &[u8]) {
                for byte in bytes {
                    self.0 = self.0.rotate_left(8) ^ u64::from(*byte);
                }
            }
        }

        fn digest_of(value: &NamedSymbol) -> u64 {
            let mut hasher = CountingHasher::default();
            value.hash(&mut hasher);
            hasher.finish()
        }

        let named = NamedSymbol::new("azure-event-hubs");
        let json = serde_json::to_string(&named).expect("serialize");
        let read_back: NamedSymbol = serde_json::from_str(&json).expect("deserialize");

        assert_eq!(named, read_back, "the round trip must preserve equality");
        assert_eq!(
            digest_of(&named),
            digest_of(&read_back),
            "equal values must hash equally, or one of them is unfindable in a map"
        );
        assert_ne!(
            digest_of(&named),
            digest_of(&NamedSymbol::new("something-else")),
            "law would be vacuous if every value hashed alike"
        );
    }
}
