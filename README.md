# post

The letters module of i3cm: a book of incoming letters, a book of outgoing letters, and the
correspondence with each person or company.

- **Incoming letters.** Every scanned letter gets a line with a number and the day it arrived.
  Filing it to a correspondence moves the letter there; the line stays in the book.
- **Correspondences.** One per person or company, with a room of its own. Only its correspondents
  read the letters.
- **Outgoing letters.** Any module can hand in a letter. Whoever handles the post prints it, sends
  it and records it as sent.

It needs kernel 0.13, `tasks`, and `dms` 0.6 or later (the `dms` 0.5 that comes with the kernel image
has no channels: the module does not install with it).

**State:** work in progress, nothing is released. The module holds the types, profiles, rooms,
filters and views, and the code for correspondences: opening one with its room, its group and its
readers, changing the readers, the settings, and the counters behind the numbers of the books.
Nothing files, sends or scans letters yet, so the books stay empty and the module is of no use on
its own. The code has unit tests, and
opening correspondences and changing readers was tried on kernel 0.13.0-alpha.1 with `tasks`
0.8.0-alpha.1 and `dms` 0.7.0-alpha.3.

## Operations

| Operation | Parameters | Who | Answer |
|---|---|---|---|
| `openCorrespondence` | `withPerson` or `withCompany`, `topic?`, `members?` | profile `postOffice` | `{id, created}` |
| `changeMembers` | `correspondence`, `add?`, `remove?` | members of the correspondence and profile `manager`; only a person | `{members}` |

An existing correspondence is found, not changed: `members` counts only for a new one. Without
`members` the default members of the settings read it. They are empty after activation; the manager
names them. The module's own refusals carry an error ID `post.…` and a hint with the next step;
those of the kernel, such as `rights.denied` or `order.retry`, come through unchanged. An invited
agent finds correspondences but cannot open one: the kernel lets it grant nothing.

## Code

| Directory | Content |
|---|---|
| `ops/logic/` | operations and hooks in plain Rust behind a small host trait, with all unit tests |
| `ops/component/` | the WebAssembly component that implements the trait with the kernel's interface; builds only for `wasm32-wasip2` |
| `ops/wit/` | the kernel's interface `i3cm:module` 0.12.0, copied from kernel 0.13.0-alpha.1 |

The module has two accounts. `system` keeps correspondences, settings and counters and grants
nothing. `access` makes rooms, groups and assignments; only the hook `onCorrespondence` acts as it.

## Building and testing

With Rust 1.88 or later and the target `wasm32-wasip2`, in `ops/`:

```sh
cargo test --locked -p post-logic
cargo fmt --check
cargo clippy --locked -p post-logic --all-targets -- -D warnings
cargo clippy --locked -p post-ops --target wasm32-wasip2 -- -D warnings
cargo build --locked --release --target wasm32-wasip2 -p post-ops
```

The tests run against an in-memory stand-in for the kernel that takes the profiles, hooks and
accounts from `i3cm/module.ts`, so a right missing there fails a test. What only a kernel
can show (activation, the placement rule, orders that really run side by side) is tried by hand.

## Checking

With checkouts of the base, `tasks` and `dms`, in the base:

```sh
node tools/typecat/typecat.mjs check types --module <this directory> \
     --module <tasks checkout> --module <dms checkout>
```

`partOf.rights_widened` is reported for `Filing` and `Proof` and is intended: whoever reads a line
reads its filings and proofs. Neither holds the letter itself.

## License

Apache-2.0, see [LICENSE](LICENSE).
