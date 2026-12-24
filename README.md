# Failure Evidence

Failure Evidence is a Rust workspace for recording typed failure causes and the values that explain them. It carries those values from the producer in JSON diagnostics or through streams with bounded outputs so a test or diagnostic reader can inspect what actually happened.

## Why use it?

A message such as “entry unavailable” can identify the rule that failed while leaving out the key or the number of attempts. That makes failures hard to distinguish once they leave the process that produced them. Failure Evidence derives stable codes from Rust types and retains the relevant fields, so tests can check the evidence and readers can explain it in context.
A transport record contains `code`, `class`, `subject`, and `evidence`.
The evidence payload explicitly indicates whether the values were captured.

## Quick start

Clone this repository and install [Rustup](https://rustup.rs/). Run the
diagnostic round-trip test from the checkout.

```sh
cargo test --locked -p evidence-sink --test laws \
  serialized_transport_is_exact_and_round_trips -- --exact
```

One test should pass. It serializes a `cache/missing-entry` diagnostic and
checks that the decoded record retains its class, subject, and evidence.
The [test source](crates/evidence-sink/tests/laws.rs) shows the producer
and reader together.

To adopt the pattern, pin the crates you need to a Git revision. Derive
your failure with `evidence-schema`, capture it with
`evidence_sink::Diagnostic::of`, and serialize the diagnostic for your
reader. Keep text rendering at the UI or log edge. Select which values
belong in the cause with the same care you use for other logged data.

## Choose a crate

| Use case | Crate |
| --- | --- |
| Define values that can appear as operands | [evidence-operand](crates/evidence-operand) |
| Describe failure classes, causes and typed operands | [evidence-schema](crates/evidence-schema) |
| Capture the failure code, class and payload for JSON | [evidence-sink](crates/evidence-sink) |
| Record events and optionally send them to a bounded JSON projection | [evidence-stream](crates/evidence-stream) |

The workspace also contains the derive macros and attribute parser used by the schema. Run `cargo test --locked --workspace --all-features` for the full suite.

## License

[Mozilla Public License 2.0](LICENSE).
