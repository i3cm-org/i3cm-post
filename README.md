# post

The letters module of i3cm: a book of incoming letters, a book of outgoing letters, and the
correspondence with each person or company.

- **Incoming letters.** Every scanned letter gets a line with a number and the day it arrived.
  Filing it to a correspondence moves the letter there; the line stays in the book.
- **Correspondences.** One per person or company, with a room of its own. Only its correspondents
  read the letters.
- **Outgoing letters.** Any module can hand in a letter. Whoever handles the post prints it, sends
  it and records it as sent.

It needs kernel 0.13.0-beta.1, `tasks` 0.8.0-alpha.3 (comes with the kernel image) and `dms`
0.7.0-alpha.15 or later (the `dms` that comes with the kernel image is older: install a newer one
first).

**State:** alpha; types and operations may still change, see [CHANGELOG.md](CHANGELOG.md). Every
operation has unit tests. On kernel 0.13.0-alpha.1 with `tasks` 0.8.0-alpha.1 and `dms`
0.7.0-alpha.5 these were tried as well: opening correspondences, changing readers, post channels,
taking in scans, filing a scan and taking that back, letters that came back, numbering, correcting
and voiding lines, the book of outgoing letters, suggestions and the views. All of this was tried
on kernel 0.13.0-alpha.3 with `dms` 0.7.0-alpha.9 as well, and on kernel 0.13.0-alpha.4 with `tasks`
0.8.0-alpha.2 and `dms` 0.7.0-alpha.13, and there with `tasks` 0.8.0-alpha.3 and `dms`
0.7.0-alpha.15.

## Operations

| Operation | Parameters | Who | Answer |
|---|---|---|---|
| `openCorrespondence` | `withPerson` or `withCompany`, `topic?`, `members?` | profile `postOffice` | `{id, created}` |
| `changeMembers` | `correspondence`, `add?`, `remove?` | members of the correspondence and profile `manager`; only a person | `{members}` |
| `createChannel` | `name`, `from?`, `description?` | profile `manager` | `{id, room}` |
| `noteLetter` | `from` or `returnOf`, `receivedOn?`, `subject?`, `note?` | profile `postOffice` | `{id, number}` |
| `fileLetter` | `incoming`, and `correspondence`, `returnOf` or what `openCorrespondence` takes | profile `postOffice` | `{correspondence, opened, unconfirmed}` |
| `confirmReceipt` | `incoming`, `note?` | members of the correspondence; only a person | `{state}` |
| `undoFiling` | `incoming`, `reason` | members of the correspondence; profile `postOffice` within `undoDays` | `{state}` |
| `correctLine` | `incoming`, `receivedOn?`, `subject?`, `confirmReceipt?` | profile `postOffice` | `{id}` |
| `voidLetter` | `incoming`, `reason` | profile `postOffice` | `{state}` |
| `submit` | `letters`, a list of at most 20, or one letter by itself (see below) | profile `member`; for a module's account `submitter` | `{letters: [{id, created, state, correspondence, opened}]}` |
| `withdraw` | `outgoing`, `reason?` | whoever handed it in or sends it | `{state}` |
| `markPrinted` | `outgoing`, `again?` | profile `postOffice`; a confidential letter: its sender | `{id}` |
| `recordSent` | `outgoing`, `method?`, `sentOn?`, `trackingNumber?` | profile `postOffice` | `{number, correspondence}` |
| `rejectLetter` | `outgoing`, `reason` | profile `postOffice` | `{state}` |
| `sortOut` | `outgoing` | profile `postOffice` | `{state}` |
| `correctLetter` | `outgoing`, `addressText?`, `method?`, `sentOn?` | profile `postOffice` | `{id}` |
| `fileProof` | `outgoing`, `document` or `waivedReason`, `receivedOn?`, `trackingNumber?` | profile `postOffice` | `{id}` of the proof |
| `myLetters` | `handedIn?`, `offset?` | everyone, for the letters they send; with `handedIn` those they handed in | `{letters, total}`, newest first, 50 at a time |
| `voidSent` | `outgoing`, `reason` | profile `postOffice` | `{state}` |

An existing correspondence is found, not changed: `members` counts only for a new one. Without
`members` the default members of the settings read it. They are empty after activation; the manager
names them. The module's own refusals carry an error ID `post.…` and a hint with the next step;
those of the kernel, such as `rights.denied` or `order.retry`, come through unchanged. An invited
agent finds correspondences but cannot open one: the kernel lets it grant nothing.

## Incoming letters

`createChannel` makes a channel where scanned letters arrive, with a room of its own that whoever has
the profile `postOffice` reads. Give the account of the scanner the profile `scanner`; it delivers with
`dms:import` into the channel. A channel made with `dms` cannot become a
post channel: `dms` lets letters go only from a channel this module made.

The manager pauses or retires a channel and clears its faults with the operations of `dms`
(`setChannelState`, `resolveChannel`). `dms` gives no task when such a channel fails; its views show
the fault. No operation deletes a channel yet. A retired channel takes no letter back, so undoing a
filing is refused with `dms.channel_retired`.

Every minute the schedule `takeIn` gives each new document there, from the day `from` on (today, unless
named), a line, at most 20 in one run; parts of archives and duplicates get none. A letter counts as
received on the day the line is made.

A line carries one task at a time: file the letter (role `post:postOffice`), or confirm its receipt
(role `post:correspondent`) when the correspondence or the line asks for it. Filing moves the letter
from the room of the channel to the room of the correspondence, so whoever filed it no longer reads
it there. Undoing a filing brings it back; both steps stay in the book.

A letter goes back only to the channel it came from. A frozen document neither leaves its channel nor
returns to it (`dms.frozen_in_channel`): file it first, freeze it afterwards.

**A letter of ours that came back** is filed with `returnOf`, the line in the book of outgoing letters;
without a scan `noteLetter` takes `returnOf` in place of `from`. It goes to the correspondence it was
sent from, and the sent letter becomes `returned` with the day in `returnedOn`. Its sender gets the task
to see to it, or any correspondent if there is no sender or the sender does not read the
correspondence. `confirmReceipt` ends the task, with a `note` on what was done; the
post office reads the note, so a confidential correspondence takes none. A closed correspondence still
takes back what was sent from it. Undoing the filing makes the
letter `sent` again.

### Suggestions

An agent with the profile `suggester` finds its work with the filter `@post:toSuggest` on
`dms:Document`: scans whose text is there and whose line nobody has filed and carries no suggestion.
The line is at the end `incomingLetter` of the scan. The agent reads the scan and the names of the
correspondences, and attaches `post:Suggestion` to the line in an order of its own:

```json
{"ops": [
  {"op": "attach", "id": "<line>", "type": "post:Suggestion", "values": {"reason": "same file number"}},
  {"op": "link", "reference": "post:Suggestion.suggestedCorrespondence", "from": "<line>", "to": "<correspondence>"}
]}
```

For a sender not known yet it gives `suggestedName` and `suggestedAddress` in place of the link. A
suggestion files nothing. The post office accepts one by calling `fileLetter` with the correspondence
it has seen in the suggestion, so a suggestion changed in the meantime sends no letter elsewhere.
Filing or voiding a line takes the suggestion off. The agent does not read a letter that has been
filed, but it reads the whole book of incoming letters, with senders, subjects and filings.
Like everyone who may attach something to a line, it may also lock one in the kernel; until such a
lock ends, the post office gets `lock.held`. Give the profile only to agents you trust with that.

## Outgoing letters

A letter for `submit`:

| Field | Needed | Meaning |
|---|---|---|
| `documents` | yes | IDs of 1 to 20 finished documents the caller reads, at most 40 in one call: PDF, images, texts or office documents, no archives; the module sends copies, the originals stay as they are |
| `recipient` | yes | a person or company the caller reads; the letter goes to the correspondence with it |
| `addressText` | yes | the address on the envelope, with line breaks |
| `subject` | yes | shown in the book |
| `concerns` | for modules | IDs of the objects the letter belongs to; only a module's account names them |
| `submissionKey` | for modules | a key of the caller's own: a second call with it answers the line there is (`created: false`), or `post.key_used` if recipient, address or documents differ (a correction by the post office does not count) |
| `topic`, `members` | no | for a correspondence of its own and its readers, as in `openCorrespondence`; without `topic` only the profile `postOffice` names `members` |
| `method` | no | `letter` (default), `registered_drop`, `registered_handover`, `registered_receipt`, `courier`, `messenger` |
| `sender` | no | the account the letter is from; a person is the sender of their own letters |
| `confidential` | no | see below |

The copies lie in the room `post-dispatch`, and the line carries the task to send the letter.
`recordSent` gives the line its number, moves the copies to the room of the correspondence and
freezes them; if `dms` still works on one, the hourly schedule `tend` freezes it later. A letter
already printed is not withdrawn at once: its line becomes `stop` until the post office took the
letter out (`sortOut`) or records that it had gone (`recordSent`). For registered letters and own
messengers the module asks for the proof `proofDays` after sending.

**For modules.** Require `post`, give the module's account the profile `post:submitter` and call
`post:submit` from an operation. The module `post` calls nobody back. The line points at your object
with `about`; seen from your object that end is `outgoingPost`, so a filter of yours may say
`outgoingPost.sentOn < today()`; `returnedOn` is the day a letter came back. The named filters `@post:sent`, `@post:rejected` and
`@post:returned` list lines. On the day of recording the post office may correct
`sentOn` or void the line, which empties `sentOn`; from the next day on it stands,
also when the letter never went: no operation corrects that yet. Do not freeze your object before the letter is sent.
The line's reference `about` protects your object: the kernel refuses to delete it
(`object.referenced`) until your module unlinks `about`.

**Topics.** Whoever hands in the first letter with a topic decides who reads it. For topics several
people use, let the post office open the correspondence first (`openCorrespondence`).

**Confidential letters** never lie where the post office reads them: the copies go to the
correspondence at once, the book shows only the recipient and the word `confidential`, and the sender
prints the letter and hands it in closed (`markPrinted`). Such a letter
needs a `topic`: it opens a correspondence marked as confidential, read by the sender and the
`members` named, never by the default members. An existing one is used only if it is marked,
the sender reads it and the call names all its members; otherwise the answer is `post.topic_taken`. The post office sees its name with the
topic, so choose a topic that gives nothing away.

**Who else reads the letters.** A right at the root room acts in every room below it. Whoever holds
`dms:reader` or `dms:clerk` at the root reads the letters of every correspondence. Give wide reading
rights at rooms that hold no correspondences, and at the root only to administrators.

## Views

Every view shows only what the caller may read.

| View | Shows |
|---|---|
| `toFile` | letters nobody has filed yet, with what an agent suggests |
| `newLetters` | letters filed in the last 14 days in a correspondence the caller belongs to, by the day in UTC |
| `toConfirm` | letters whose receipt nobody has confirmed yet, and letters of ours that came back and are not dealt with |
| `toSend` | letters to go out, and those stopped after they were printed |
| `cameBack` | letters the post office gave back, and those that came back and are not dealt with yet |
| `missingProofs` | sent letters without their proof of sending, from the day they were sent |
| `scansWithoutLine` | scans in a post channel that have had no line for 15 minutes |
| `myCorrespondences` | open correspondences the caller belongs to |
| `incoming`, `outgoing` | the two books by year and month; a voided outgoing letter stands in the year of its number, without a month |
| `correspondences` | all correspondences, each with its letters in both directions |

Whoever hands in a letter reads its line only as a member of the correspondence, so no view lists
one's own letters: the operation `myLetters` does. It shows the line, never the letter, to whoever is named
as its sender or handed it in, also after they left the correspondence. A letter sent in the name of a
group is found only by whoever handed it in.

The tab `letters` of a year or a month exports the book as CSV or XLSX
(`GET /v1/aspects/post:incoming/tab?node=…&tab=letters&format=xlsx`), at most 20,000 lines at once.
What somebody has to do is a task as well and stands in the inbox of `tasks`.

## Code

| Directory | Content |
|---|---|
| `ops/logic/` | operations and hooks in plain Rust behind a small host trait, with all unit tests |
| `ops/component/` | the WebAssembly component that implements the trait with the kernel's interface; builds only for `wasm32-wasip2` |
| `ops/wit/` | the kernel's interface `i3cm:module` 0.12.0, copied from kernel 0.13.0-alpha.1 |

The module has two accounts. `system` keeps correspondences, both books, settings and counters, makes the
post channels and grants nothing. `access` makes rooms, groups and assignments; only the hook `onCorrespondence` acts as it.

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
