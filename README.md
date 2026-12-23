# Failure Evidence

Rust crates for typed failure causes, JSON serialization and bounded record streams.

- `evidence-operand` defines which values can appear as operands.
- `evidence-schema`, `evidence-derive` and `evidence-syntax` define declared operands and validate cause definitions.
- `evidence-sink` records identities and operands for serialization.
- `evidence-stream` records bounded streams and supports an optional JSON projection.

```sh
cargo test --locked --workspace --all-features
```

Licensed under MPL-2.0.
