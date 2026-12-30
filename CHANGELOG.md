# Changelog

All notable changes to the `post` module. Versions follow semantic versioning; pre-releases
(`-alpha.N`, `-rc.N`) are steps towards the next version and are tagged as pre-releases.

## Unreleased

### Changed

- Releases after 0.1.0-alpha.1 are signed with a key of their own (Ed25519 public key
  `138427136d0750917bec2be75e18ad69583a46c1b9bdec0ac9cb39688c434467`). An instance has to trust this key
  for `post` before it installs them; 0.1.0-alpha.1 keeps its old signature.

### Known limits

- From `tasks` 0.8.0-alpha.4 on, `withdraw` and `sortOut` are refused (`tasks.open_task_hidden`) while
  somebody else's open task is attached to a copy of the letter, and nothing changes. Close the task or
  take it off first. While it is there, opening that copy in a view may answer `path.ambiguous`.

## 0.1.0-alpha.1 (2026-12-26)

The first version. It needs kernel 0.13.0-beta.1, `tasks` 0.8.0-alpha.3 and `dms` 0.7.0-alpha.17 or later.

### Added

- **Correspondences** with a person or company, each with a room of its own that only its
  correspondents read (`openCorrespondence`, `changeMembers`).
- **The book of incoming letters:** post channels for a scanner (`createChannel`), a line with a
  number for every scan, letters without a scan (`noteLetter`), filing, confirming and undoing
  (`fileLetter`, `confirmReceipt`, `undoFiling`), corrections (`correctLine`, `voidLetter`).
- **The book of outgoing letters:** handing in by people and by other modules (`submit`,
  `withdraw`), printing, recording as sent, giving back, proofs of sending, confidential letters.
- **Letters that came back:** `returnOf` in `fileLetter` and `noteLetter`; the sent letter becomes
  `returned`.
- **Suggestions by agents:** the profile `suggester` reads the scans, finds its work with the filter
  `toSuggest` and attaches `post:Suggestion`; the post office files.
- **Views:** what there is to do today (`toFile`, `newLetters`, `toConfirm`, `toSend`, `cameBack`,
  `missingProofs`, `scansWithoutLine`), `myCorrespondences`, both books by year and
  month with a table to export, and all correspondences. Lines and correspondences have default
  views, so the search finds them.
- **One's own letters:** `myLetters` lists them for whoever sends or handed them in.
- **Lines, correspondences and post channels** are deleted only by whoever may delete that type itself,
  in practice the tenant administrator (`post.delete_reserved`); the right to take back a suggestion
  or to clear the rejected cases of a channel is not enough.

- **Nothing of the books can be cloned:** lines, filings, proofs, counters and correspondences refuse
  the kernel's `clone` (`object.no_clone`).

### Known limits

- No operation deletes a post channel; `dms` can retire it.
- A letter recorded as sent by mistake is voided on the same day only.
- Files uploaded by hand cannot be entered in the book of incoming letters yet.
- There are no pages of its own beyond the views; the operations are called through the API.
- The books protect what they name: a person, company, account or object named in a line, a filing or
  a correspondence cannot be deleted (`object.referenced`), and no operation takes such a name out.
- `withdraw` and `sortOut` delete the line and its copies. While something else refers to one of them
  (a clone of a copy, a task that concerns it, a binder), the kernel refuses with `object.referenced`:
  remove that reference first.
- A scan that carries another module's type cannot be filed, nor its filing undone: `dms` refuses
  (`dms.foreign_type`). An attached task does not hinder.
- The copy of a sent letter is frozen only once no open task is attached to it.
- A clone of a scan gets no line of its own, unless someone unlinks `clonedFrom` from it while it is
  still in the post channel.
- No view shows letters all of whose readers are away, or correspondences nobody reads any more.
