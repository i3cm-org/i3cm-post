# Changelog

All notable changes to the `post` module. Versions follow semantic versioning; pre-releases
(`-alpha.N`, `-rc.N`) are steps towards the next version and are tagged as pre-releases.

## Unreleased

### Added

- **Suggestions by agents:** the filter `toSuggest` and the profile `suggester`, which now reads the
  scans; a suggestion needs an open letter and a correspondence or a name, and is taken off when the
  letter is filed or voided.

## 0.1.0-alpha.1 (unreleased)

The first version. It needs kernel 0.13, `tasks` 0.8 and `dms` 0.7.0-alpha.5 or later.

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

### Known limits

- No operation deletes a post channel; `dms` can retire it.
- A letter recorded as sent by mistake is voided on the same day only.
- Files uploaded by hand cannot be entered in the book of incoming letters yet.
- There are no pages of its own beyond the three views; the operations are called through the API.
