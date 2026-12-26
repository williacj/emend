ABOUTME: The project layer over the ste skill's word list: Emend's protected terms, which keep one
form and one meaning, each cited to the document that defines it.

# Project terms — Emend

This file is the project layer over `word-substitutions.md`. If the two disagree, this file
wins. A protected term keeps its listed form and its one meaning in every Emend document. The
general substitution for that word does not apply to it, and no synonym replaces it.

The cited entry owns the meaning, and this table only restates it. D# and FR-* entries are in
`docs/functional-spec.md`, TD-# entries are in `docs/tech-design.md`, and J# journeys are in
`docs/ux-design.md`.

## Protected terms

| Term | The one meaning | Defined in |
|---|---|---|
| tracked change | a change to a document that is pending until it is accepted or rejected | `docs/ux-design.md` §2, "Tracked-change states"; D3 |
| CriticMarkup | the markup that holds pending revisions in the document's source | D27, FR-X-8 |
| change set | the tracked changes of one agent delivery | `docs/ux-design.md` §2, "Tracked-change states"; J12 |
| protected document | a document that is open in a tab, is in an active review set, or is a target of the current agent operation. Its protection also persists for the duration of a run, even if its tab closes during the run. It never receives direct agent writes. | D21, FR-AGENT-2 |
| operation target | a document that the current agent operation targets. By default, it is the active document captured when the request is submitted. | D21, FR-AGENT-2 |
| review set | the documents of one review, which is a named set of one or more documents | FR-COLLAB-7, J6 |
| TD-4 sidecar | a record under `.emend/` in a format that TD-4 sets, such as a comment log, a change record or a conversation record. Machine-local state, such as the tab session, is not one. | TD-4, TD-4 (amended #94), `docs/formats/sidecar/README.md`, `docs/formats/tab-session.md` |
| Timeline | the one chronological stream of a conversation: chat, comments, tracked changes and review findings | `docs/ux-design.md` §1, Principle 5, and §4; D4 |
| facet | one of the Timeline's filters: All, Chat, Comments, Changes or Findings | `docs/ux-design.md` §4, and §2, "Timeline facet empty states" |
| Workshop conversation | a named conversation of a project, for work not tied to a document | D4, FR-CONV-2 |
| suggestion | a reviewer's comment that carries proposed replacement text. It is not a file edit. | D19; `docs/ux-design.md` §2, "Comment / thread states" |
| orphaned (a comment) | its anchor is no longer recognizable, so it is a document-level comment that preserves the original quote | D17, FR-CMT-6 |
| close (a thread) | end a thread as resolved or as dismissed | D25 |
| resolve (a thread) | close it with the record "this was dealt with" | D24, D25 |
| dismiss (a thread) | close it with the record "considered, and not accepted; nothing was changed" | D25, FR-CMT-14 |
| reopen (a thread) | return it to the open state | FR-CMT-20, D28 |
| revise (a comment or reply) | its own author edits its body in place, as an appended record that carries the new body | D24, FR-CMT-12 |
| withdraw (a comment or reply) | its own author deletes it, as an appended record and never as a removal of stored records. The user-facing verb is `Delete`. | D24, FR-CMT-8, J10 |
