# Contract-only calls: obligations stored in mutable inputs

Status: historical discussion, withdrawn as an implementation blocker. The user
rejected treating this example as a reason to change the current rules and
directed resuming ownership work. No new contract rule or syntax is selected.
The proposed blanket retain restriction was removed before any publication.
The diagnostic test introduced solely to motivate this discussion is withdrawn;
existing constructor, sequence and restitution regressions remain unchanged.
The remainder preserves the discussion, not authoritative language decisions.

The requested general contract-only cutover is not complete. The production
analyzer and the frozen full hex fixtures are unchanged. No new performance
measurement is claimed from adding this regression.

## Source-driven evidence

The normal grammar-to-type-to-ownership pipeline accepts these declarations:

```corbo
struct Item {
    counter: i64;
    new(counter: i64)
    #(return: counter) {
        self.counter := counter;
    }
}

struct Store {
    items: [Item];
    new() {}
}
```

Consider two possible implementations of the same header:

```corbo
fn accept(items: [Item], item: retain Item) {
    // Finalization destroys item and restitutes its counter.
}
```

```corbo
fn accept(items: [Item], item: retain Item) {
    items.push(item);
    // The new item remains in items; its counter acquisition remains live.
}
```

The caller is:

```corbo
fn main() {
    let counter = 0;
    {
        let store = Store::new();
        let item = Item::new(counter);
        accept(store.items, item);
        let observed = counter;
    }
    let restored = counter;
}
```

The empty implementation permits observed. The append implementation rejects
observed with Inactive, because the stored Item still possesses counter.
Removing observed makes the append implementation pass: collection finalization
restitutes counter before restored. All three are assertions in
`same_signature_append_or_destroy_has_different_contained_restitution_effects`
in `src/ownership/integration_tests.rs`.

This example uses the approved push(retain item) contract and appends a new cell.
It does not replace an already acquired element, make a permanent move out of an
element, or cancel an existing restitution obligation. The earlier withdrawn
field-replacement example in OWN-064 is not being reinstated as valid language
design. Retain applies to the Item root; it does not erase the existing temporary
possession stored inside that Item.

## Missing interface information

The return annotation describes relationships carried by the returned value.
accept has no returned value, so that annotation cannot describe the new
relationship between items and item's existing temporary possessions. Parameter
types and read/retain/send qualifiers alone do not distinguish these two
implementations.

Applying either exact result based only on the current header is unsupported:

- Always settling the contained debt would accept the invalid observed read
  after append.
- Always destroying the retained Item would discard its real stored identity,
  cleanup responsibility and restitution links in the append implementation.
- Keeping the debt possibly live in mutable inputs can be sound, but introduces
  a conservative public-contract interpretation that was not selected. It would
  also reject the currently valid observed read after the empty implementation
  when the caller uses only that header.
- Reading/replaying the callee graph to decide recreates the path being removed.

Isolated body identities, deferred call proof bindings and later conformance
checks remain approved implementation work. They do not specify which ownership
state the caller may assume immediately after accept. A later body proof cannot
silently strengthen a signature-only public interface.

## Decision needed

Two possible policies require user validation before implementation:

1. Conservatively allow mutable inputs to store retained arguments and their
   contained obligations under the ordinary header. Caller availability must
   account for that possibility until those obligations are settled.
2. Require an explicit declaration of that input-to-input storage relationship,
   using a syntax and default-conformance rule to be discussed. The existing
   return annotation alone is insufficient.

No choice is made here. No fresh prototype, hidden graph fallback, dropped proof,
or special rule for the hex client is implemented. Full hex uses retained byte
scalars rather than this composite contained-debt example, so the example does
not establish that hex itself is invalid. It blocks claiming completion of the
general contract-only approach while preserving existing checks and obligations.

Existing gaps in general independent-result application and call/body physical
proof substitution still require implementation after the interface policy is
settled. This regression does not establish their completion.

## Verification

```sh
cargo test --lib same_signature_append_or_destroy_has_different_contained_restitution_effects -- --nocapture
```

The historical source-driven regression passed all three assertions on the
unchanged production validator before being withdrawn. It verifies the obligation distinction, not a successful
contract-only implementation or a native execution/performance claim.
