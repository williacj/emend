# Open conflicts

**No question is open for CJ after (53).**

## Question (52): accepted

**CJ accepted 52-1 on 2026-12-26.** The edits are in `../amendments/2026-12-26-close-freeze-prose.md`.

| # | Question | Recommendation |
|---|---|---|
| 52-1 | While a window saves itself to close, how much of it freezes? §3 names the document pane; UXR-Q14.7 asks about the toolbar, status bar and review bar. | Everything Emend draws except *Saving your session…* (`43a`). Opening a document from the project list, or sending a message, would change what is being saved. |

## Questions (50): all accepted

**CJ accepted 50-1 to 50-14 on 2026-12-26.** The edits are in `../amendments/2026-12-26-first-launch-settings-prose.md`.

| # | Question | Recommendation |
|---|---|---|
| 50-1 | What does `Clone from GitHub…` open? J8 names the button only. | One dialog: choose or paste a project, then a folder (`37c`). |
| 50-2 | Does disconnecting GitHub ask first? | Yes, because reviews stop updating (`39b.5`). |
| 50-3 | Can people turn off *When an agent needs you*? §4 lists only the completion switch. | Yes, on by default (`39c.1`). |
| 50-4 | How does feedback reach GitHub? | It opens a filled-in public page in the browser and the person sends it (`39c.3`). |
| 50-5 | What does `+ Add documents…` show? | The project’s documents by folder, with ticks and a search (`40b`). |
| 50-6 | J5 says reviewers keep read access *until you remove them*. Where do you remove them? | `Reviewers…` on the review’s card, live or ended. The question says it covers the whole project (`40c`). |
| 50-7 | J6’s text for reviewers says *comment on this PR directly*. Keep it? | Say *this page*; some reviewers have never used GitHub (`40d`). |
| 50-8 | How does the change group arrive in the toolbar? | At once, no movement, into the empty middle; nothing remembered about overflow (`41a`). |
| 50-9 | How long can a skill’s description be in the rail, and do labels stay when it scrolls? | Two lines, the rest on hover and focus. The current section’s label stays at the top (`41b`). |
| 50-10 | What does the comments column say while loading, or when it fails? | `Loading comments…`; `Comments unavailable` with `Try again`; no count anywhere until loaded (`41c`). |
| 50-11 | Two findings on one line? | One mark: the higher letter and `+1`. It shows both cards (`41d`). |
| 50-12 | Does an image have a right-click menu? | Yes, the short one in `41f`, never *Load*. |
| 50-13 | Is the Timeline’s opening animated? | No. The two panels are the same width and swap at once (`41g`). |

One more, with no drawing: **50-14, dictation for reviewers.** `ux-design.md` §2 has voice for the editor, chat and comments, and nothing says whether a reviewer’s comment box has the mic. Recommendation: yes, the same mic as `14c`, because it is the same box.

## Questions (49): all accepted

**CJ accepted 49-1 to 49-3 on 2026-12-26.** The edits are in `../amendments/2026-12-26-integrity-prose.md`.

| # | Question | Recommendation |
|---|---|---|
| 49-1 | In the *Missing on disk* bar, should one button be highlighted? The app treats them alike. | *Save As…*, because the open copy is the only one there is (`35a`). |
| 49-2 | Does Compare mark what differs? v1 is two plain panes today. | Yes: tint and underline the differing words the same way on both sides, step between them, and scroll the sides together (`36a`). |
| 49-3 | What does Compare do when there is no room for two versions? | Under 560px, one at a time with a switch (`36b.2`). |

## Questions (48): all accepted

**CJ accepted 48-1 to 48-3, and UXR-Q24.1 to .3, on 2026-12-26.** The edits are in `../amendments/2026-12-26-crash-and-suggestion-prose.md`.

| # | Question | Recommendation |
|---|---|---|
| 48-1 | The crash screen is light even when Emend is in its dark theme. Should it have a dark version? | Yes, as drawn in turn 33, with colours the app already has. |
| 48-2 | After the author rejects an applied suggestion, can it be applied again? | Yes. The old words are back, so `Apply` comes back too (`34a.6`). |
| 48-3 | Can a suggestion be applied while an agent is working on the same comment? | No. `Apply` waits for the run, so two answers never land on the same words (`34a.7`). |

## Questions (45): accepted

**CJ accepted 45-1 on 2026-12-26.**

| # | Question | Recommendation |
|---|---|---|
| 45-1 | Can a dismissal's note be changed or added to? J11 says a note can be added, not what happens after. | One note, not editable in the first release. To say something else, reopen and dismiss again; both stay in the history (`32b.6`). |

**UXR-Q12 is accepted (CJ, 2026-12-26)** and drawn in turn 32. **20-2** waits on the Architect (#365). **(46) CJ chose:** restoring a document brings back its comments, pending changes and conversation. #365 has to make that possible before the dialog says it; `20d` keeps the other wording only as a fallback. 

## Questions (43): all accepted

**CJ accepted all five on 2026-12-26.** The edits are in `../amendments/2026-12-26-conversations-and-part-a-prose.md`.

| # | Question | Recommendation |
|---|---|---|
| 43-1 | Is sharing one act, or does it keep going? | One act. Later turns stay on this computer until the author shares again. FR-CONV-8 says Emend shares nothing silently (`31b`). |
| 43-2 | Which conversations does the dialog list and tick? | Every one with turns not shared yet, Workshop included; only the one it was opened from is ticked (`31b.1`). |
| 43-3 | The project isn't on GitHub yet | `Set up…` runs the same set-up steps as *Start review*, then returns to the dialog (`31b.6`). |
| 43-4 | The system bin refuses a document | Say it failed and why, that nothing was deleted, and offer another try (`20f`, redrawn in (44)). It was marked Proposed in (36) but never listed here. |
| 43-5 | What gives way in a narrow Windows title bar? | The document name clips first; the icon, menus and window buttons never move (`21e`). Also never listed. |

**Still open from before:** 20-2 (waits on the Architect). UXR-Q12 was accepted in (45).

## Two unmarked items in turn 26 (42)

| Item | Outcome |
|---|---|
| *Sign out* on the reviewer's list (`26e.3`, `26e.4`) | **Stays; it has a source.** FR-X-9 requires in-app GitHub sign-in **and sign-out** with status display, and `../../ux-design.md` §2 (*Reviews waiting*) puts GitHub-account status on that list. |
| *last seen 2h ago* on the review card (`26c.3`) | **Removed.** Nothing asks for it, and it would report when a reviewer was last active. The card uses J5's words: `invited`, `invited 3d ago`, `viewing now`; someone who has joined and isn't looking has no status. |

## Questions (41): all accepted

**CJ accepted every recommendation below on 2026-12-26.** They bind as drawn. The matching `../../ux-design.md` edits are in `../amendments/2026-12-26-run-and-changes-prose.md`.

| # | Question | Recommendation |
|---|---|---|
| 41-1 | How much of a long feed does a running card show? | The last six lines, with *Show 14 earlier* above them (`28a.3`). |
| 41-2 | How does a second permission request say it isn't live yet? | Its heading reads *NEXT: WANTS TO RUN* and its buttons are unavailable (`28b.4`). |
| 41-3 | Does the window on a change say that accepting resolves a comment? | Yes, before you accept, with *Show comment* (`29a.5`). |
| 41-4 | In a one-by-one review, which count does the toolbar show? | The review's own, so the page never shows two different numbers (`29c`). |
| 41-5 | What happens after the last change if you stepped past some? | It goes back to those. When none are left it closes and focus returns to the card (`29c`). |
| 41-6 | Where does *Changes as a list* open? | Over the page area, from *Bulk*, with the Timeline still beside it. It is P2, so this can wait (`29e`). |
| 41-7 | One change answers two comments. What does the second row say? | *same change*, so the counts still add up (`30a.4`). |
| 41-8 | Every change is decided but a defense is open. Does the card collapse? | Not until you answer the defense (`30a.7`). |

## Questions (36): all accepted except 20-2

Refresh (36) draws Part A of the owner's brief of 2026-12-26. Its proposals fill gaps the brief and `../ux-design.md` leave; none changes a ratified behaviour.

CJ reviewed this list on 2026-12-26. **Accepted as drawn:** UXR-Q30.1 (with the clipped-line fix below), 17-1, 17-2, 17-3, 18-1, 19-2, 22-1, 22-2, 23-1. **Already decided in #321:** F2 renames on both platforms (was 20-1), and where links open (item 17, was 17-5). **Accepted by CJ on 2026-12-26, in (43), except 20-2:**

| # | Question | Recommendation |
|---|---|---|
| 17-4 | Can a keyboard user open a link? | Ctrl+Enter / ⌘+Return as a **deliberate override inside a link only** (the editor's default keys use it for *insert blank line*, which stays everywhere else), plus *Open Link* in the editor's context menu (`17f`). |
| 19-1 | *Comment on Document* when the comments column is hidden | A popover at the top right of the document that, after *Comment*, turns into a confirmation with *Show comments* and *Done*, while the toolbar count steps up (`19e.9`–`19e.12`). |
| 19-3 | Empty comments column copy | As drawn in `19d`. |
| 20-2 | What does deleting do to a document's comments, pending changes and conversation, and does restoring the file bring them back? | **CJ chose (46): everything comes back.** It waits on #365. `20d` draws that wording and a fallback; the dialog must name all three and never promise a restore that doesn't happen (FR-ED-8 *prompts about*). |
| 20-3 | Rename rules and errors | One rule on both platforms, the stricter one: no `\ / : * ? " < > \|`, no Windows reserved names, keep `.md`; clicking away while invalid keeps the field open (`20b`). |
| 20-4 | Deleting a document with unsaved text | Save it first, then move it; warn about loss only if that save fails (`20e`). |
| 21-1 | Full contents and shortcuts of File, Edit and Help | As drawn in `21b`, now with no shortcut on Keyboard Shortcuts (Ctrl+/ toggles a comment in the editor). |
| 22-3 | How does a sighted reader see the rest of a clipped status line? | A tip on hover, and the clipped text in the Tab order with the same tip on focus (`22a.rest`); the line still never wraps. |
| 23-2 | Empty Recent list copy | As drawn in `23a`. |

## Questions (39): all accepted

**CJ accepted every recommendation below on 2026-12-26.** They bind as drawn. All eight also need `../../ux-design.md` to say so; the exact edits are in `../amendments/2026-12-26-part-d-prose.md`. Until they are made, the two documents differ on those points.

| # | Question | Recommendation |
|---|---|---|
| 39-1 | A post on an untitled document couldn't save it. Is *Save As…* also a button on the comment? | Yes, under the line that tells the author to use it (`24g.3`, `24g.4`), as well as in the document's footer. |
| 39-2 | What do *Address findings* and *Continue to stage 2* do? | *Address findings* opens the *Address all…* chooser set to this review pass. *Continue* posts *Continue to stage 2* as the author's message (`25b`). |
| 39-3 | J5's own words use *merging* and *merged*, which the rules for this project forbid showing | *End this review without completing it?* and *Review completed* (`26d.4`, `26c.5`). J5 needs the same edit. |
| 39-4 | Can a review start with no reviewer? | No. *Start review* stays unavailable until there is a document and a reviewer (`26a.1`). |
| 39-5 | What happens when a review can't be started? | The card says so, says that no one was invited, and offers *Try again* and *Edit…* (`26c.4`). |
| 39-6 | The reviewer's window: Windows menus, empty list, how long *New* lasts | Edit and Help only; *No reviews waiting*; until it has been on screen for 10 seconds (`26e`, `26f.4`). |
| 39-7 | Clone from GitHub while it runs: words, *Cancel*, the amount so far, and a failure | As drawn in turn 27. *Cancel* removes what was fetched. |
| 39-8 | `../../ux-design.md` §2 says turn 16's wording and placement "are not ratified"; this folder calls everything not marked Proposed buildable | Accept turn 16 as drawn, except what is marked Proposed, and change §2's sentence to say so. |

## Questions (38): all accepted

**CJ accepted all eleven on 2026-12-26 (43).** The edits are in `../amendments/2026-12-26-conversations-and-part-a-prose.md`.

Turn 16 against the approved requirements. The first nine are already in `../../ux-design.md` as UXR-Q26; 38-1 and 38-3 are new, because neither J2 nor UXR-Q26 covers them.

| # | Question | Recommendation |
|---|---|---|
| UXR-Q26.1 | Naming, renaming and deleting a Workshop conversation | *New conversation* until the first reply, then a title from the first message; rename in place; Delete with a confirmation, never on **Previous project conversation** (`16a.4`, `16l.5`). |
| UXR-Q26.2 | Conversations without their document | One group at the foot of the Workshop list, now *Document not available*, for missing, recovered, unsupported and discarded documents; relink offers only missing ones and can be undone (`16l`). |
| UXR-Q26.3 | When the migration notice is settled | On dismissal (`16g.1`). |
| UXR-Q26.4 | Handing off earlier chat | Whole exchanges, told before preparing that they go to the agent, reviewed in the composer. Preparing is a run and takes the one run slot; sending while it prepares or waits cancels it (`16j.3`, `16j.7`, corrected (39)). |
| UXR-Q26.5 | A summary that can't fit in a new session | *Shorten the summary…*, then *Start without it*; the marker says what was given (`16g.7`, `16g.11`, `16g.16`). Both send the new session something other than the exact accepted text, so **FR-CONV-9 needs a sentence allowing it when the author chooses it**. |
| UXR-Q26.6 | Per-conversation memory | Filter, scroll position and unsent text (`16c`). |
| UXR-Q26.7 | The menu item | *Open Workshop*, in View on macOS and in File on Windows, no shortcut (`16b`). |
| UXR-Q26.8 | Attention across conversations, and the composer lines | All four as drawn (`16d`, `16c.5`, `16a`, `16k`). One thing to fix if accepted: the unseen dot looks like the unsaved dot and differs only by side of the name, so it needs its own shape. *(Done in (43): `31d`.)* |
| UXR-Q26.9 | How the author shares history | A choice in the existing Share menu, linked from the status popover. *(Drawn in (43): `31a`–`31c`.)* |
| 38-1 | What an empty Workshop shows | A ready message box; the first Send creates the conversation (`16a.5`). |
| 38-3 | Does a summary the author removed come back? | *Add it back* until Send, then no (`16e.6`). |

## Consolidated review (2026-08-28)

**Seven findings from the consolidated review conflict with authority this folder does not own.** They are recorded here rather than encoded, per `CLAUDE.md`: where a mock would imply behavior `../ux-design.md` does not record, or contradicts it, that is a J# delta for CJ.

> **All seven were ratified by CJ on 2026-08-28 and are applied.** This file is retained as the record of what was escalated, the code evidence behind it, and how each was disposed.

> **Status (30), superseded for turn 16 by *Questions for the owner (38)*.** CJ’s rulings 4–6 (2026-10-15) close Decision 2 timing, the two-computer conflict, the merge design and status detection. Still open: Decision 1 (access line), `16l` Rename/Delete, naming, the menu and keyboard route, F10/F15, and the J13 footer and queued deltas.

> **Status (29).** CJ’s visual brief (2026-10-15) settles Decision 2’s routes (no preview step) and rules out privacy language and Git words. New J# deltas from (29): the Workshop composer footer is a **new element** (§J13-5); queued turns state their captured destination (§J13-6); naming `New conversation` until the first reply; View › Workshop and keyboard routes flagged for CJ; `16l` draws relink (CONV-7) and proposals for F10, F14, F15 (§J2-4a). Status words are the brief’s four; the Architect still confirms detection.

> **Status (28).** Turn 16 raises **three J# conflicts** and carries **three open decisions** from PR #2692, plus four new J# gaps (F18–F21) and three Architect confirmations. Everything earlier remains disposed.

## Closed in (38), kept as the record — agent conversations (PR #2692, #2690)

Items 1 and 2 are resolved by J2 as amended. The rest is resolved or carried by UXR-Q26, listed above.

0. **(29) from the brief.** (a) Workshop composer footer is new, not J13 reuse — §J13-5. (b) Menu placement and keyboard route — `16b.2–3` tagged, CJ’s. (c) F10/F14/F15 and relink — `16l`, §J2-4a; the brief says delete/archive/export is unspecified, so `16l.5` is a proposal only. (d) Summary timing — **ruled (30)**: supplied when the document is created, or never.


1. **J2 entry path vs CONV-1/2.** J2 moves "the repo-level conversation" into the right Timeline when a document opens; CONV-1 gives each document its own. Proposed replacement: `amendments/j2-j13-agent-conversations.md` §J2-1.
2. **J2 Phase B vs CONV-5.** J2 continues the same thread in the new document; CONV-5 gives it a new conversation and keeps the run in Workshop. §J2-3.
3. **Pause badge activation across conversations (J7, #2429).** *(Corrected in (28): (27) wrongly said the badge’s scope needed amending — J7 already makes it project-wide.)* J7’s activation expands, selects Chat and focuses the request heading on one Timeline; under CONV-1 the request may be in another conversation. Proposed: activation first switches to that conversation, then J7 unchanged; Elsewhere-row `Show` on a permission item does the same (`16d.2`, `16d.3`). J7 consequential clause.
4. **J13** needs a Workshop clause (no standing line) and a handoff record that, unlike the document line, discloses retained text. §J13-1/2.
5. **Decisions 1–3** — PR #2692’s own open list, with recommendations in `16h`. **(28) Decision 1 recommendation reversed:** separate provider memory with an honest access line, not a promise of unreadable records, until the Architect demonstrates enforceable isolation. Decision 2: offer after the creating Workshop run finishes (timing still open); **routes settled by CJ 2026-10-15** — a one-click action leaves it for the next composer turn, no preview. Decision 3: storage **ruled (30)**. Each computer keeps its own log and the logs combine automatically, so the earlier “append-only is not conflict-free” point is withdrawn.
6. **Findings F4–F21** (`16i`) — unrecorded behavior the mocks draw as recommendations. New in (28): **F18** finished-unseen cue while Timeline is collapsed (tab/rail dot); **F19** recovery routes for an oversized history and a two-computer conflict (CONV-10); **F20** sharing vocabulary under Principle 4 — how an author shares project history at all; **F21** preparing a summary sends turns to the provider (J13).
7. **(30) Closed by rulings 4–5**, except Decision 1 isolation. Previously for the Architect: which history states are reliably detectable (`16g.3`); whether Emend may write a combined record after a conflict (`16g.12`); whether isolation of conversation records from runs is enforceable (Decision 1).

> **Status (26).** **No conflict is open.** All four Address all questions are ruled by CJ (2026-10-04), recorded in J4 (#2676), drawn in turn 15, and shipped (#2678, #2680, #2681).

## Ruled (26) — Address all chooser (CJ 2026-10-04)

1. **M2:** with nothing held, the scope line omits `· 0 already in an agent run` and the checkbox.
2. **M4:** a chosen filter is kept through close and reopen on the same document, and resets on a document switch.
3. **M10:** both chooser hosts focus the first filter on opening. Escape closes and returns focus to the invoker (the trigger, or `⋯` at 900px). An outside click closes and leaves focus with the clicked target.
4. **M11 (closed):** once an Address all run is admitted, its run card takes focus whether Timeline began collapsed or expanded. This extends UXR-Q16.4's collapsed-route target to the expanded case. J4 in [`docs/ux-design.md`](../../ux-design.md) records it, along with items 1–3 and 5 (#2676). It shipped in #2678.
5. **Hosts:** in the main app, Address all lives in the editor toolbar or its 900px `⋯` overflow. The Timeline-header version is standalone-only.

## Ruled (23) — the 900px collapsed toolbar (CJ 2026-10-02, #2641)

**Raised in (22):** with the mic pinned, the 900px row (rail 236, comments 400, toolbar 263) did not fit at standard density, and (22) drew a compact-spacing proposal. **Ruling:** the mic and Timeline return stay in the row; the Rich text / Markdown switch follows the format group into `⋯` when the compact row needs the space, listed before formatting. **The compact-spacing proposal is withdrawn** — ordinary spacing is kept. Drawn in `14a` (closed, pending, keyboard-open; Windows and macOS). `authoring-shell.md`'s "the segmented control never moves" rule is revised to this exception.

## Closed (23) — shipped since (22)

- **External model** — `VoiceStatus.model_origin` and `external_model_path` now exist; `14b` matches the shipped rendering.
- **Copy** — the (22) proposed download-failure sentences are withdrawn; `voice.md` §8 carries the shipped sentences verbatim.

> **Current status (20).** **No design conflict is open.** At export, two repo prose alignments remained: **(A)** J9 in-flight `✕` (CJ reversal 2026-10-01) and **(B)** untitled comments. The issue #2531 import applies both in `docs/ux-design.md` alongside this generated folder; `amendments/2026-10-01-pending-prose.md` records the clauses and edits. Every other section of this file is **history**, kept as the record of what was escalated and how CJ disposed of it; each says so in its heading.

## Prose alignment B — untitled comments (raised (19), 2026-10-01)

Exact replacements: `amendments/2026-10-01-pending-prose.md` §B. The populated state is drawn in `9g.7`/`9g.8` (20).

## Prose alignment A — J9 in-flight `✕` (raised (20), 2026-10-01)

CJ’s 2026-10-01 ruling reverses `../ux-design.md` J9 Phase A, §2 *Requesting* and §4 *Status region*, which said `✕` was absent at export. Replacements carried by issue #2531: `amendments/2026-10-01-pending-prose.md` §A. (19) wrongly reported this as applied.

### Detail — B

Emend already anchors a comment on an untitled document before Save As (`e2e/acceptance.spec.mjs`, ~line 1797). Refresh (17) drew the opposite, following `../ux-design.md` J12 Phase E, §2’s untitled table (*Comments — absent, not zero*), UXR-Q14.3 and UXR-Q14.4. **CJ (2026-10-01) keeps the shipped capability**: `9g` now offers `Comment`, and every empty untitled column reads `No comments in this document`. **At export, the J12 / Q14.3 / Q14.4 wording was stale; issue #2531 amends it in the repo** alongside this folder. This generated source does not edit `docs/ux-design.md` on its own. Removing the capability instead would be a separate product and code decision.

## History

### Disposed (17) — dictation on the editor toolbar

**Disposition (CJ, 2026-09-30, UXR-Q14.1):** the editor toolbar carries a mic on file-backed and pathless panes, Rich text and Markdown; the row stays one line with measured overflow. **Applied in refresh (17):** `3c`, `3d`, the mic in `3a`/`3b`/`4a`/`4b`/`9a`/`9b`; `9c.9` marked superseded. Both sub-questions below are answered (present on a pathless buffer; recording state drawn). The record that follows is kept as the escalation history.

**Raised 2026-08-28 (7), by the work that gave the untitled/scratch pane a toolbar.** **Four** sources disagree about whether the editor toolbar carries a mic, two of them inside `../ux-design.md`:

| Source | Says |
|---|---|
| `../functional-spec.md` **FR-ED-5 (MUST)** | Voice dictation into **editor**, chat and comment surfaces — mandatory, with no placement stated |
| `../ux-design.md` §2 | Dictation appears on **all three surfaces, including the editor toolbar** |
| `../ux-design.md` §4 | Enumerates the editor toolbar **without** a mic |
| `specs/authoring-shell.md` | Enumerates **four** toolbar groups, no mic anywhere |

**A MUST sits under the disagreement.** FR-ED-5 makes dictation into the editor surface non-optional; it does not say the toolbar is where it lives, so it settles nothing about placement — but it does mean the resolution cannot be *no mic anywhere **in the app***. It says nothing about whether the editor's mic lives on the toolbar. Added 2026-08-28 (8); the escalation stands as written.

**This is not caused by the untitled work.** The conflict is about the **ordinary file-backed pane** and has been latent since §4 was written; the untitled pane is simply the first surface to specify a toolbar from scratch and therefore the first that had to ask.

**Drawn without.** A comparison variant is drawn as `9c`.9 — mic in the right cluster, ahead of `Timeline ››` — **never as the default**. Appearance recommendation if it is ruled in: the right cluster, with the other window-level controls, **not** the format group; dictation targets the buffer but is not a text transform, and placing it beside `B I H1 ≔` would imply it is one.

**This is a J# delta for CJ**, not something an appearance spec settles. Until it is ruled, `authoring-shell.md` and `recovered-document.md` enumerate no mic.

### Two consequential sub-questions, if the mic is ruled in

1. **Does it appear on a pathless buffer?** Dictation writes into the buffer and needs no path, so by this folder's own absence-not-disablement rule it would be **present** — which makes it the only path-independent control added since the pane got a toolbar, and pushes the 660px row further past its budget.
2. **What is its recording state?** No mock anywhere draws a mic mid-recording. That is a second, larger drawing task than the chip itself.

## Verified in the code at `f24dc462ae77`

| Claim | Evidence |
|---|---|
| The cap omits at **serialization**; the live buffer is untouched | `store/tab_session.rs:91` — `dirty_content.filter(...)` inside `TabSnapshot::new` |
| No persistence receipt exists | `commands/tabs.rs:58` — `save_tab_session(root, session) -> Result<(), CommandError>` |
| Transcript appends are best-effort and swallowed | `timeline/TimelinePanel.tsx:1025, 1074, 1166` — `void appendTranscriptEvent(...).catch(() => {})` |
| No scratch-adoption card exists | No such card kind anywhere in `src/timeline/` |
| The transcript is **not** a durable record | `functional-spec.md:50` (D15): conversation history is machine-local; conversations are **scaffolding**, the durable output being distilled repo files. `timeline/ipc.ts` says the same, and drops cards on read |
| D26 ownership is **per process**, not per window | `functional-spec.md:61`, `tech-design.md:60` (TD-20) |

## The seven, and their dispositions

1. **D15 cannot be the durable provenance record.** The amendment ratified 2026-08-27 makes the scratch-adoption timeline card the durable post-adoption record. D15 says the transcript is scaffolding and explicitly not durable output. Making it durable — outbox, stable adoption id, awaited append, exactly-once — is a **D15 amendment**. The alternative, a document-attached provenance field, is the option that same amendment ruled out.
2. **The destructive override.** Ratified insertion ¶5 has it carry out the recorded closes without saving the session. The review is right that this is dishonest — the old session can restore them — but rewriting or removing that control revises ratified J2 wording.
3. **The empty-guard body.** *"…nothing has been written here since"* is ratified copy and is false after type-then-delete. The replacement is ratified-copy surgery.
4. **"Present and empty."** The ratified insertion asserts the over-cap document is empty; the code says it is empty only after relaunch. Splitting into `live-over-cap-not-durable` and `restored-omitted-empty`, and refusing to authorize close on backend `Ok(())`, reverses a ratified premise and re-couples quit to a guard J2 says it does not raise.
5. **The persistence receipt** changes the `save_tab_session` IPC contract and **FR-ED-3**. PR #1833 does not own the backend contract.
6. **Multi-window safety.** D26 grants ownership per **process**; there is no window-level guarantee to gate on. "Gate on enforced D26 single ownership" versus "require backend per-session-path serialization/CAS" is a **TD decision**.
7. **Active-run close refusal** composes FR-X-11's run-blocked close reporting into the D12 guard — behavior, J# territory.



## Dispositions (CJ, 2026-08-28)

| # | Ratified |
|---|---|
| 1 | **D15 provenance** — persist a durable machine-local scratch-adoption event keyed by a stable adoption id; the timeline card is its **visible D15 projection**, not the durable record; publication retries idempotently across relaunch. → `adoption-provenance.md`, `9f.2`/`9f.3` |
| 2 | **Override** — replace the durable-commit claim with honest `[Quit anyway]`: the current session is not saved, and the copy warns that the previous session, including tabs or older buffers, may reopen. → `9c.8` |
| 3 | **Empty guards** — current-state wording replaces "nothing has been written here since"; a distinct `preserved-empty` variant is added; all retain `[Save As…]` / `[Discard]` / `[Cancel]`. → `9c.5` |
| 4 | **Over-cap lifecycle** — `live-over-cap-not-durable` is split from `restored-omitted-empty`; live bytes stay editable and require Save As / Discard / Cancel before close; only a post-relaunch omission is empty. → `9e` |
| 5 | **Persistence proof** — close without an untitled guard only on authoritative confirmation that every remaining untitled buffer persisted without omission. **The Architect owns the IPC mechanism.** → `9c.8`, `awaiting-proof` |
| 6 | **Session ownership** — one logical writer per project tab session. **The Architect owns** whether D26 enforcement, backend serialization/CAS, or both provide it. |
| 7 | **Active run** — FR-X-11 refusal precedes D12/J2 close handling; no guard queue, staged decisions or session write begins; after stopping the run the author initiates close again. → `9f.1` |

## Also corrected (non-CJ findings)

Appearance-only work that holds under either outcome: identity-based comparison and relative ordering, the duplicate-label disambiguator (`9d.3`), the finalization inert/busy state (`9d.1`), guard-hosted Save As failure and the single-flight latch (`9d.2`), the instructional-placeholder contrast fix, the binding carve-out for the 9-series responsive rules, the three-label dialog fit and stacking rule, and the expanded migration dispositions in `recovered-document.md`.

## #1817 — "source attribution" (raised and **disposed** 2026-08-28)

**Raised.** Issue #1817 asks the agent chat-message card to carry visible agent/source attribution. `src/timeline/ChatMessageCard.tsx` renders `AUTHOR_LABEL[card.author]` — `"Agent"` — and the card data carries **no model, provider or run field**. Whether "source" meant naming *which* agent answered was therefore a data question, not an appearance one, and was escalated rather than invented.

**Disposition (CJ, 2026-08-28).** *The visible `Agent` label and the distinct agent tile satisfy #1817's source-attribution requirement. The card must not expose provider or model identity, and no new card field is authorized.*

**Applied.** `10a`–`10c` and `timeline-rail.md` draw exactly that: the shipped `Agent` label plus the 20px rounded-square `#4F46E5` tile, and nothing naming a provider or model. **Closed — this escalation is disposed** (other conflicts remain open; see the top of this file). Any future request to name the model reopens as a new escalation with a new field behind it.

## #1641 — the action set after a failed Reload recovery write (raised and **disposed** 2026-08-28)

**Raised.** FR-ED-7 binds Reload's outcome precisely up to the point of failure — the buffer holds the captured disk bytes and the document "remains honestly dirty until that recovery write succeeds" — but does not say what the banner should offer once that write has failed. Two questions followed: is `Keep mine` still meaningful when "mine" is now the disk version, and does `Save As…` belong here?

**Disposition (CJ, 2026-08-28).** *Omit `Keep mine` — after Reload the buffer already contains the disk version, so the label is ambiguous or a no-op. Include `Save As…` as the safe escape for the unsaved buffer. Final actions: `Try again` (primary), `Save As…`, `Compare`.*

**Applied.** `11c.5`, wireframe `1n` frame 5 and `document-integrity.md` draw exactly that order and weighting. **Closed — this escalation is disposed** (other conflicts remain open; see the top of this file).

**Bounded implementation follow-up (not a conflict).** The shipping `ExternalChangeBanner.tsx` has **no reloading, write-pending or reload-failed presentation state** — it renders one banner with three fixed actions. Delivering `11c.3`–`11c.5` therefore needs real component work: a phase input, the `aria-busy` + dimmed-actions treatment, the Reject-family failure line, a per-phase action set, and the status-bar readouts. Recorded so the handoff does not imply a CSS-only change.

### Disposed (18) — J9 project-open status (#1752)

**Dispositions (CJ, 2026-10-01):** (1) `✕` **present** while in flight — dismissing hides the band and it **returns with the outcome**; (2) the three leading sentences **accepted**, selected by `failureRoute`; (3) `[Show the run]` switches to `all` **only** when the current facet would hide the run. Applied in `13a`, `13e`, `13f`; prose ready to apply in the repo. The record below is history.

### As raised in (13)/(14) — J9 project-open status (#1752), raised 2026-09-08 by refresh (13), **revised by refresh (14)**

Prose deltas are proposed to `../ux-design.md` and **none is applied**; the full text is `amendments/j9-project-open-status-prose.md`, and `specs/project-open-status.md` §11 enumerates every item in one table. **Three are conflicts** with ratified authority rather than gaps:

1. **Dismissibility of an in-flight request.** §4 says the band "remains dismissible" on welcome/author/workshop **with no carve-out**; FR-X-11 requires every project-open request to reach a **visible** outcome. Refresh (13) drew `✕` as **absent while a request is in flight** (`13a`, `13e` states 1/2/2′) and refresh (14) keeps it drawn that way and **keeps it a proposal** — omitting the glyph contradicts a flat ratified rule rather than filling a gap. **A J# delta for CJ.** If declined, those three options are redrawn with the glyph present and nothing else changes.
2. **The failure line's leading sentence.** J9 records one sentence naming the **launch** route; `owner_unavailable` and `activation_refused` fail on the **raise** route, and four reasons can fail before a route exists. Two further sentences are proposed. **Copy that states behavior — CJ's, not this folder's.** **(14)** The review also showed that selecting those sentences **from the reason code** cannot be truthful, since `deadline_expired` and `registry_unavailable` each arrive on more than one route; a required `failureRoute` discriminator is proposed instead (gap, not conflict — the Architect confirms it needs no new TD decision).
3. **(14) Any facet change inside `[Show the run]`.** §4's scroll-motion rule states that **a filter the user deliberately set survives their own Send**, and a status-region action has less claim on it than the author's own submit; the permission-attention behavior meanwhile selects **Chat**. Refresh (13)'s unconditional `all` selection sat against both. The revised proposal touches the facet **only when the active facet would hide the active run card**, and then selects `all` — the only one of `timelineFacet`'s five ratified values guaranteed to contain a run card of any kind, since §4 puts agent addressing runs under **Comments** and composer-started runs under **Chat**. **No new `timelineFacet` value is proposed** (there is no *Activity* facet in this product). Whether the action may change the facet at all is behavior and needs CJ's word. The reveal geometry, focus target and ring are appearance and bind in this folder.

**(15) One rule governs when the close refusal clears**, so no reader has to reconcile two halves of it. `Dismiss` is the only manual clear while the refusal is true; **completion of the blocking run clears it automatically in either ordering** — before or after `[Show the run]` is activated; **activation itself never clears it**; a race still reveals the same now-completed card; and the refused close is **never** resumed automatically. That whole rule is J9 behavior and sits inside gap 3 below, not as a new conflict.

**(16) The automatic clear also has a focus rule**, for the same reason: it can remove the band from under a focused control. Focus inside the disappearing band is restored to the **stable authoring target recorded when the close was refused**, with **`preventScroll`**; a disconnected or unfocusable target falls back to the **shell-level close-attempt target**; focus is **not moved** when `[Show the run]` already placed it on the run-card container or when it already sits on another stable target outside the band; `Dismiss` keeps its ordinary explicit-dismiss behavior; and the refused close is still **never** resumed automatically. This too is J9 behavior inside the same gap — **not a fifth conflict**, and the eight-item inventory in `project-open-status.md` §11 is unchanged.

**Five gaps, not conflicts** — J9 requires a reason and a destination and supplies neither, so nothing contradicts anything: the seven detail texts; `failureRoute` as a required input; `[Show the run]`'s status persistence and the full terminal-clear rule above; **(14)** whether the failure state may take a second line if one proves insufficient (drawn as one line per §4 and UXR-Q15, recorded so the exception is CJ's to grant); and **(14)** whether to **narrow the backend reason taxonomy** instead of broadening the detail copy.

**Two findings from the (14) review were appearance errors and needed nothing from CJ.** They are corrected in the mocks and recorded here only so the trail is complete: `13d` claimed to draw **workshop mode** and drew an ordinary document workspace (redrawn to J2 Phase A); and `13h.1` drew the collapsed right rail as **absent**, where §4's *Right-rail occupancy* gives it to the **comments column**. **UXR-Q13.1** — what that rail shows on a document with no comments — remains open for CJ, and `13h.1` draws the has-comments case only. No second whole-timeline-collapse mechanism is proposed; production has none to borrow.

### Refresh (17) proposals — all disposed (CJ, 2026-10-01)

| # | Ruling |
|---|---|
| 1 | Voice echo + error copy — **accepted as drawn** |
| 2 | Relocated mic — **the mic never moves into `⋯`**; other controls move first (`3d` redrawn) |
| 3 | Leave order and redline-then-comment composition — **accepted** (with the mic removed from the order) |
| 4 | Commit-time J10 refusal — **reason only**, `Delete replies first.` (`5d.6` redrawn) |
| 5 | Keyboard `Timeline ››` → composer focus — **accepted** |
| 6 | Auto-expanded run focus + user-card mapping — **accepted** |
| 7 | `↑ OUT` / `↓ IN` markers, OUT on its own row — **accepted** |
| 8 | Pause badge drawing — **accepted** |
| 9 | D27 copy and status-band refusal — **accepted** |

### As raised in (17)

None contradicts `../ux-design.md`; each is a visual or copy choice the briefs left to the design project, or a reading of behavior the briefs did not spell out.

1. **Voice echo + error copy** — the status-bar echo of voice state and its strings (`3c`).
2. **Relocated-mic treatment** — `⋯` borrows recording/error fill; download/transcribing rely on the echo (`3d.7`).
3. **Overflow leave order** — mic after `Timeline ››` and `Share ▾`, before context controls (`3d`); and the composed changes + comments context group order.
4. **Commit-time J10 refusal sentence** — *A reply arrived while you were confirming, so this comment was not deleted.* (`5d.6`).
5. **Focus after keyboard activation of `Timeline ››`** lands in the composer (`4f`) — behavior-adjacent; a J# note if CJ disagrees.
6. **Focus target after an auto-expanded run start** — the owning submitted-turn card container (`4g`); and the reading that selection `Ask agent` creates a user chat card while `Address all…` does not.
7. **`↑ OUT` / `↓ IN` direction markers** and the OUT line on its own row in the collapsed run card (`4e`, `4g`).
8. **Pause badge drawing** on the collapsed `Timeline ››` chip (`4g.12`).
9. **D27 copy and placement** — the neutral recovery notice text (`9h`), and the status-band refusal for clean and omission-only unsupported tabs, including that the clean tab closes (`9h.1`). **(21)** CJ later ruled that the omission-only tab **stays selected** with its amber loss marker and no editable buffer (`9h.2`).
