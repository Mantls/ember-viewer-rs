# ember-viewer

An Ember+ consumer/viewer written in Rust with **tokio** (networking) and **egui/eframe** (UI).
99.99% LLM-written!

- Browse the provider tree lazily (getDirectory when a node is expanded), with filter and go-to-path
- Read and write parameters: integer/real (slider when min/max are known), boolean, enum
  (`enumeration` and `enumMap`, `~` entries hidden), string, octets (hex), trigger; also
  factor, format strings, read-only meters, stream subscription and stream decoding (`streamDescriptor`)
- Matrices: crosspoint grid for oneToN / oneToOne / nToN, linear and non-linear addressing,
  tally with disposition (modified/pending/locked), connect/disconnect/absolute
- Matrix extensions: **labels** (`labels` → `basePath.1.<t>` / `basePath.2.<s>`) and
  **inline / base-path parameters** (`parametersLocation`): target (`.1.<t>`), source (`.2.<s>`)
  and connection (`.3.<t>.<s>`) parameters, including `gainParameterNumber`
- Functions: argument form, invoke, invocation results
- Qualified requests (default) or nested requests for older providers
- S101 framing with escaping, CRC, multi-packet messages and keep-alive; BER with
  definite and indefinite lengths

## Run

```sh
cargo run --release                      # then enter host/port
cargo run --release -- 10.0.0.5:9000     # connect immediately
cargo run --release -- 10.0.0.5:9000 1.3 # connect and open path 1.3
```

A demo provider (nodes, all parameter types, a streamed meter, a function, a linear
oneToN matrix with inline parameters and labels, and a non-linear nToN matrix with
base-path parameters):

```sh
cargo run --example demo_provider 9000
cargo run --release -- 127.0.0.1:9000
```

## Layout

| Module | Purpose |
| --- | --- |
| `src/ember/ber.rs` | BER TLV encoder/decoder (INTEGER, REAL, UTF8String, RELATIVE-OID …) |
| `src/ember/s101.rs` | S101 framing, CRC-CCITT, multi-packet reassembly, keep-alive |
| `src/ember/glow.rs` | Glow DTD types with encoding and decoding |
| `src/model.rs` | Path-indexed tree that merges updates (qualified and nested) |
| `src/client.rs` | tokio connection task; UI → network request channel |
| `src/ui/` | egui app: tree, parameter editors, matrix grid, functions, log |
| `src/demo_provider.rs` | In-memory provider for demos and the end-to-end tests |

## Tests

`cargo test` runs the codec unit tests plus `tests/e2e.rs`, which drives the real client
against the demo provider (browse, set, streams, matrix connect, inline parameters,
labels, function invoke) in both qualified and nested request modes.
