# Hacash base libraries

This workspace builds independently. `hacash-field` provides general codecs and `hacash-sys` supplies errors, shared buffers and utilities. The sibling [protocol workspace](../protocol/README.md) defines addresses, amounts and transactions. It also owns the crate imported as `base::types`.

[hacash-api](api/src/lib.rs) provides query parsing and response pagination. Its default `http` feature adds transport-neutral routing, request deadlines and response handling. Hosts supply a `Server` and use `Service::dispatch` with their own `Executor`. The mainnet host uses [http-axum](../fullnodenext/http-axum/src/lib.rs). Consumers that only need data types can disable default features.

Use `Routes::with_policy` and [ResponsePolicy](api/src/http/response.rs) to
customize error bodies, HTTP statuses, submission timeouts and continuation
headers. The generic data response uses `x-next-cursor`. For pagination, pass
the initial JSON envelope to `Page::with_response` so its fields count toward
the response budget. The chain-specific `Page::new(height, size)` constructor
lives in `kit/api-service`.

## Follow a two-byte field

The [runnable example](field/src/lib.rs) encodes `{"count":42}` as `[0, 42]` and reads it back.

1. [The codec traits](field/src/codec.rs) define binary and JSON conversions. `Decode::decode` reports the bytes consumed so the next field starts at the right offset. Use `field::decode_exact` for a single value and supply a closure that turns a length mismatch into the caller's error.
2. [Uint2](field/src/types/uint.rs) sets the integer width and byte order. [Reader](field/src/reader.rs) checks remaining space before advancing.
3. [FieldCodec](field/field-derive/src/lib.rs) parses field attributes and [generates codecs](field/field-derive/src/expand.rs) in declaration order.
4. For JSON behavior, follow the [format options](field/src/json/mod.rs), [scalar fields](field/src/json/scalars.rs), [bytes](field/src/json/binary.rs), [lists](field/src/json/lists.rs), [object keys](field/src/json/object.rs), [string escapes](field/src/json/strings.rs), [parser](field/src/json/parser.rs), [field decoding](field/src/json/decode.rs), [writer](field/src/json/writer.rs) and [equivalence tests](../fullnodetest/base-tests/field/src/json/tests/mod.rs).

| Topic | Source |
| --- | --- |
| Byte sequences | [Fixed bytes](field/src/types/fixed.rs) · [Length-prefixed bytes](field/src/types/bytes_w.rs) · [Lists](field/src/types/list.rs) |
| Faults and reverts | [Error](sys/src/error/mod.rs) · [Codes and origins](sys/src/error/catalog.rs) · [Classification](sys/src/error/classification.rs) · [Tests](../fullnodetest/base-tests/sys/src/error/tests.rs) |
| Ordered key-value storage | [Snapshot reads, atomic batches and storage error classes](sys/src/kv.rs) |
| Text encodings | [Traits](sys/src/encoding/mod.rs) · [Hex](sys/src/encoding/hex.rs) · [Base64](sys/src/encoding/base64.rs) · [ASCII](sys/src/encoding/ascii.rs) |
| Hash functions | [Shared helpers](sys/src/hash.rs) · [X16RS round selection](x16rs/src/pure/mod.rs) |

For unprefixed hexadecimal input, `sys::fixed_from_hex::<32>(text.as_bytes())` decodes directly into a 32-byte array. Use `sys::bytes_from_hex` when the length is known at runtime.

## Using the codecs

For a sibling checkout, use the dependency names expected by the derive under `[dependencies]`.

```toml
field = { package = "hacash-field", path = "../base/field" }
sys = { package = "hacash-sys", path = "../base/sys" }
```

The standalone `FieldCodec` omits protocol schema generation by default. An explicit `schema = false` also works. Use the sibling protocol `field` crate when a type needs its field layout for tooling.

```rust
use field::{Decode, Encode, FieldCodec, FromJSON, ToJSON, Uint2};

#[derive(Clone, FieldCodec)]
struct Record {
    count: Uint2,
}

fn main() {
    let mut record = Record::default();
    record.from_json(r#"{"count":42}"#, ()).unwrap();
    assert_eq!(record.encode(), [0, 42]);
    let (decoded, used) = Record::decode(&record.encode(), ()).unwrap();
    assert_eq!(used, 2);
    assert_eq!(decoded.to_json(), r#"{"count":42}"#);
}
```

Run `python3 ../fullnodetest/scripts/test-workspace.py base test --locked -p hacash-field --doc` for the example or `python3 ../fullnodetest/scripts/test-workspace.py base test --workspace --locked` for all packages.
