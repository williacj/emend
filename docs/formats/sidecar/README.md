ABOUTME: Catalog + provenance of the Emend sidecar JSON Schemas (comment events, track-changes attribution, doc identity).
ABOUTME: The FR-X-8 portability contract for `.emend/` (TD-4); validated by the `store::schema` conformance module (test-plan §3 stores).

# Sidecar schemas

The machine-readable half of TD-4's sidecar portability contract (FR-X-8: "the
sidecar schemas … are documented public formats"). Everything Emend writes
under a project's `.emend/` directory is plain JSON/JSONL, committed by
default, and constrained by one of these schemas — so the data outlives Emend
itself and other tools can read it.

Every schema is JSON Schema **draft 2020-12** and carries a top-level
`schema_version` (integer) identifying the contract revision, independent of
the draft meta-schema. Every *instance* (comment event, change record, the
`docs.json` file) also carries its own `schema_version` field (TD-4: "every
file carries `schema_version`") — the two are related but distinct: the schema
document's version is the contract revision; the instance's version is which
revision of the contract that particular value was written under.

## Catalog

| File | What it validates | On disk |
|---|---|---|
| `comment-event.schema.json` | One line of a comment event log | `.emend/comments/<document-uuid>/<author>.jsonl` — one JSONL file per document per author, append-only |
| `change-record.schema.json` | One track-changes attribution record | `.emend/changes/<document-uuid>.json` — a single JSON object per document, keyed by change id: `{"<change-id>": ChangeRecord, ...}`; each value conforms to this schema |
| `docs-map.schema.json` | The whole document-identity map file | `.emend/docs.json` — one file per project, mapping a per-doc UUID to its current project-relative path |
| `conversation-event.schema.json` | One line of a conversation event log; `conversations.md` documents the layout, file naming and event types | `.emend/conversations/<conversation-id>/<author>-<device-id>.jsonl` — one JSONL file per conversation per writing device, append-only (FR-CONV-8, TD-4 amended #94) |
| `project-config.schema.json` | The whole project-config override file | `.emend/config.json` — one file per project, overriding the `skills/` module's discovery defaults (FR-SKILL-5); optional, degrades to the ratified defaults when absent/unreadable/malformed (FR-X-5) |

In the paths above, `<document-uuid>` is the document's UUID from
`.emend/docs.json`. It is not derived from the document's path or content, so a
rename or move updates only that map.

## Grounding & drift tolerance

- **`comment-event.schema.json` is drift-tolerant by design**, matching
  `docs/formats/provider-contract`'s stream-event schemas: an unrecognized
  `type` value still validates (only the envelope fields — `schema_version`,
  `id`, `author`, `timestamp`, `type` — are checked), because the causal fold
  (test-plan P5) is built to skip unknown event kinds rather than reject the
  whole log. A *known* `type` is checked for its load-bearing fields, including
  that `parent_id` is present and non-null for every type except `create` (the
  one that starts a new thread).
- **`conversation-event.schema.json` is drift-tolerant in the same way.** An
  unrecognized `type` validates on its envelope alone (`schema_version`, `id`,
  `parent_id`, `author`, `device`, `timestamp`, `type`), because the
  conversation fold also skips unknown event kinds (TD-4 amended #94). A known
  `type` is checked for its fields. This build has no producer yet, so
  `store::schema` gains its variant with the card that first writes a
  conversation record.
- **`publish` is durable evidence of review visibility (D20/J10).** It names a
  root comment in `parent_id` and is appended by review sync when that root
  reaches an external audience. Its effect is permanent: withdrawing the root
  later leaves a bodyless placeholder even when no reply survives. An ordinary
  local `create` or `reply` never implies publication. This build has no review
  sync producer yet, so it writes no `publish` events. An older reader that
  skips `publish` can omit that placeholder; a reader that skips `withdraw`
  instead may still show the original body. The append-only log retains both
  facts for readers that understand them.
- **A reader that skips `withdraw` and `revise` shows the original words
  (D24, FR-CMT-11).** Skipping `withdraw` shows a withdrawn comment or reply as
  live, and skipping `revise` shows a revised one at its original body.
- **A reader that skips `dismiss` shows a dismissed thread as still open
  (D25, TD-32).** Where the log also resolves the thread, by a `resolve` written
  at the same time on another machine or by accepted linked changes, that reader
  can show the thread as resolved instead. It skips `dismissal_note` as well, so
  it shows no note. `schema_version` does not change: both are new `type`
  values, which a reader is already required to skip (TD-21 ruling 1).
  This build has no producer yet, so `store::comments` gains the two variants
  with the card that first writes them.
- **A dismissal's `author` need not be the thread's author (FR-CMT-14, TD-32).**
  `dismiss` records a reader's judgment of someone else's words and changes none
  of them, so the same-author rule below does not apply to it, to
  `dismissal_note` or to `reopen`.
- **A thread has one closure outcome or none (FR-CMT-15, TD-32).** A `resolve`
  or `dismiss` that the fold applies while a linked change is undecided is
  skipped. A decision that leaves every linked change decided and at least one
  accepted also closes the thread, as resolved. The latest closure in
  fold order is the outcome, until a `reopen`, a newly linked change or a
  rejection ends it. A thread whose root is withdrawn is never read as closed.
- **The same-author rule is a convergence rule, not an authenticity check
  (TD-21 ruling 3).** A `revise` or `withdraw` whose `author` differs from its
  target's author is skipped by the fold, so every reader reaches the same
  thread state. It authenticates nothing: `author` is a self-asserted string,
  Emend signs no comment event, and the trust boundary is write access to the
  repository (`docs/tech-design.md` §3.2b).
- **The app's own author value is `emend`.** An event the app records as a
  system-observed fact, not an action a person or the agent took, carries
  `author: "emend"` and lands in `.emend/comments/<document-uuid>/emend.jsonl`.
  Today those are the `address_failed` the app appends at load for an
  "Address with AI" run that no longer exists, and the `address_completed` it
  appends when such a run finishes normally with a thread still pending. Under
  TD-29 nothing reads a pre-rename `.cowrite/`, so no event with the old author
  value is ever folded.
- **`change-record.schema.json` is strict** on the fields it declares — this is
  Emend's own single-writer attribution format (D19), not a
  forward-compatibility surface, so an unrecognized `kind` is a contract
  violation. The record intentionally carries no range/text of its own: the
  CriticMarkup marker live in the document is the source of truth for *what*
  changed (TD-2); this schema only records *who* changed it and how it's
  grouped/noted.
- **`change-record.schema.json`'s `outcome` keeps a decided change's verdict**
  (FR-AGENT-9, TD-1 amendment #92, proposed). Accepting or rejecting a change
  removes its marker from the document, so for a change that belongs to no
  thread this field is the only record of which way it went. Emend writes it
  only when it saves the document, in three steps: `null` to every record whose
  stored value the save changes, then the document, then each `accepted` or
  `rejected` that document implies. So a stored decision always describes the
  document on disk, even after an undo, an opposite decision or a crash. A
  `null` field means undecided or not yet confirmed by a save. An absent field
  means no save since the field existed has touched the record. A live marker
  that joins the record outranks the field, so a reader never treats a change
  whose marker is still in the file as decided. The field is
  optional and additive, so `schema_version` does not change: an older reader
  ignores it and loses no attribution fact.
- **`docs-map.schema.json`'s real producer/consumer is `store::docs_map`**
  (P2a-10, `src-tauri/src/store/docs_map.rs`), wrapped by the sidecar store
  service (`store::service::SidecarStore`) that owns the doc-identity
  lifecycle TD §3.2b describes: mint-at-first-write, rename/move as one map
  update, delete-surfaces-disposition, and scratch-doc adopt-on-save-in
  (FR-ED-8). It still binds to this same published schema in a
  `conformance_tests` module, the way P1-9/P1-10 already do for the other two
  — `examples/docs.example.json` remains the committed fixture the schema
  itself is checked against.
- **`project-config.schema.json`'s real producer/consumer is `skills::config`**
  (P2b-8a-ii, `src-tauri/src/skills/config.rs`), read once per `skills::discover`
  call. Unlike the other three files here, this one is optional and untrusted
  input by construction — every path it names is run through
  `commands::path_confine::confine` (§3.5) before it is ever walked, and the
  whole file degrades to the ratified defaults (`skills` module doc) rather
  than failing project open when it is missing, unreadable, or malformed
  (FR-X-5). Its own `additionalProperties: true` at the top level (vs. `false`
  inside `skills`/`workflows`) is deliberate: an unrecognized top-level key is
  forward-compatible (a later card's own override key), but an unrecognized
  *shape* for a key this schema already owns (e.g. `skills` not an object,
  `workflows.glob` not a `<dir>/*.md` string) is a contract violation, not a
  future extension. `examples/project-config.example.json` is the committed
  fixture checked against it.
- **Shared anchor shape.** Both `comment-event.schema.json` and
  `change-record.schema.json` embed TD-4's shared anchor shape (`offset,
  length, text_snapshot, context_before, context_after, base_revision`) as a
  local `$defs.anchor` — duplicated rather than cross-file `$ref`'d so each
  schema file stays self-contained (the same convention
  `provider-contract/mcp-tool-call.schema.json` uses for its own, simpler,
  agent-facing anchor `$def`). `base_revision` is a content-hash token
  (`"<algorithm>:<hex>"`, TD-6) naming the exact document text the anchor's
  `offset`/`length` were measured against. One exception: a comment the D22
  importer could not place keeps its v1 quote and offsets under a token that
  names no document revision, with empty context, so a reader never trusts the
  offsets and places it only where the quote occurs exactly once, never on
  similar text (D17).
- **The D22 importer writes through no link.** A project can bring symbolic or
  hard links with it, and a write through one could land in a document. While
  `.emend/`, `.emend/docs.json.tmp` or anything under `.emend/comments/` or
  `.emend/changes/` is a symbolic link, or `.emend/docs.json.tmp` or a file under
  those two folders has more than one name (a hard link), the importer writes
  nothing, names the version 1 files it left, and tries again at the next open.
- **A comment log's file name is its author with unsafe characters replaced.**
  Control characters and `/ \ : * ? " < > |` become `_` in `<author>.jsonl`, and
  an empty author is written to `_.jsonl`. The events keep the author as
  written, and a reader folds every log whatever its name.
- **A change record follows its marker across saves.** When a save moves a pending
  change's marker or alters the text inside it, Emend re-captures that record's
  `anchor` against the saved text and moves `updated_at`. When a save writes a
  buffer that accepted or rejected the change, the record's `anchor` is left at
  offset 0 with an empty `text_snapshot`, so it names no marker. Undoing the
  decision and saving anchors it again.

## Validation helper

The reusable helper lives in `store::schema` (`src-tauri/src/store/schema.rs`),
test-only (`#[cfg(test)]`) since nothing outside this crate's own test suite
consumes it yet — `store::comments` and `store::changes` bind their own wire
shapes to these schemas in their `conformance_tests` modules. It embeds the
schemas above at build time (`include_str!`) so validation always runs against
the *published* contract (test-plan §3: "the contract *is* a fixture"). API:

```rust
use crate::store::schema::{self, Schema};

// Validate a single decoded value:
schema::validate(Schema::CommentEvent, &value)?;   // Result<(), Vec<String>>
schema::is_valid(Schema::ChangeRecord, &value);     // bool
```

`Schema` variants: `CommentEvent`, `ChangeRecord`, `DocsMap`, `ProjectConfig`.
See the module's rustdoc for details.
