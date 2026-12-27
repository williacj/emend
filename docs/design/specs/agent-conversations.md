# Agent conversations — Workshop list, per-document Timelines, handoff

Mocks: turn 16: `16a`–`16g` (surfaces), `16j` (handing off earlier chat), `16k` (900px and dark), `16l` (documents and their conversations), `16h` (what is still the owner's), `16i` (the review of the draft, kept as the record).

**Requirements:** `../../functional-spec.md` FR-CONV-1 to 10, D4, D15, D30, D34 and D35 as amended; `../../ux-design.md` J2 and §2 *Conversation states*. They replace the draft this turn was first drawn against and its CONV numbers; the numbers match.

> **Status (38): approved requirements, buildable except where marked.** The owner ruled the behaviour 2026-10-15 and 2026-11-12 (williacj/emend#22). This spec settles its appearance. Its wording and placement were ratified by CJ on 2026-12-26 (39-8).

**(43) Everything in this spec is decided.** CJ accepted UXR-Q26.1 to .9, 38-1 and 38-3 on 2026-12-26. Two parts changed on the way: how history is shared is drawn (`31a`–`31c`, §7b), and the unseen dot is now a word (`31d`, §4). `../amendments/2026-12-26-conversations-and-part-a-prose.md` has the matching `ux-design.md` and FR-CONV-9 edits; build *Shorten the summary…* and *Start without it* only after the FR-CONV-9 edit is approved.

Read `tokens.md`, `platform-variants.md`, `authoring-shell.md` and `timeline-rail.md` first. Turn 16 reuses their chrome unchanged; only the elements below are new.

## 1. Workshop entry (project rail)

- A fixed row **above `DOCUMENTS`**, label `Workshop`, ordinary 13px row type, padding 7px 9px. Not a section: no label token, no count, no divider.
- Active: the rail's existing active treatment: `#E4E9EF` with a 2px `#4F46E5` inset, 500, in Windows light; the solid accent on macOS and in dark (`platform-variants.md`).
- Right edge: the strongest Workshop status, one only — Pause badge (16px `#B5871F` disc) › running `◔` (11px `#6B665C`). Never a number.
- **Collapsed rail is unchanged**: 44px strip, `››` only. Workshop is reached from the app menu (`16b`). *Open Workshop*, in **View** on macOS (`16b.2`) and in **File** on Windows (`16b.3`), whose title bar has only File, Edit and Help. No shortcut. Unavailable with no project open (`16b.6`). It lands on Workshop with the rail still collapsed (`16b.5`).

## 2. Workshop surface (`16a`, `16b`)

- **With documents open:** the tab strip stays and **no tab is selected**. Workshop is not a tab. No editor toolbar, no document status bar, no right rail.
- **With no document open:** J2 Phase A unchanged — project-home strip, no tab strip.
- Title bar: `Workshop · <conversation name>`.
- **List column** 272px, `#F7F5EF` (Win) / `#F4F1EA` (mac), 1px `#E3DFD6` right border. Header: `WORKSHOP` label token + `New conversation` (secondary button). Find field 12.5px, placeholder `Find a conversation`. Rows by last activity.
- **Row:** name 13px (500 when selected), one muted line 11.5px `#8C8779`, time right. Second line and time use `#6B665C` in the (38) frames; use that value, not `#8C8779`, for small text here. Selected, on both platforms: `#E4E9EF` with the 2px inset accent (dark `#23284D`, inset `#A5B0FF`; secondary text on it 4.67:1 / 5.37:1). Row status, right edge, one only:

| State | Marker | Second line |
|---|---|---|
| Needs permission | Pause badge 16px | `Needs permission to …`, `#8A6614` |
| Running | `◔` | `Running · …`, `#6B665C` |
| Queued | `Queued` 11px `#8C8779` | `Queued — waits for the current run` |
| Finished, unseen | `New` | `Finished · new reply` |
| Failed, unseen | `Failed` | `Run failed · open to see why`, `#A33A2E` |
| Migrated | `MIGRATED` qualifier before the name (10px/500 `.06em`) | `N turns · before <date>` |

- **Empty (`16a.5`):** the list says `No conversations yet.` and has no Find field. The conversation pane is a ready `New conversation`: `Start a conversation about this project` (14px/500) over `Use it to think something through, look things up, or ask for a first draft. It isn’t tied to a document, and it is saved when you send the first message.` (12.5px, `#6B665C`, 380px), with the message box available. The first Send creates the conversation.
- **Long (`16a.6`):** only the rows scroll. `WORKSHOP`, `New conversation` and Find stay put, with a 1px line under them. Names clip with an ellipsis and show whole in a tip. Opening Workshop scrolls to the selected row. No grouping, paging or count. At 900px the list is 240px.
- Find matches names and visible messages; matched term in 500 body ink. No match: `No conversations match "<q>". Find looks at names and visible messages.`
- **Naming (`16a.4`):** a new conversation is `New conversation` until its **first reply**, then titled from the first message (the row shows `New conversation` with `◔` while the first run works); renamed in place by activating the name (1px `#4F46E5` field with the 2px focus halo).
- **Conversation pane** `#F7F5EF`. Header: name 14px/500; history status right-aligned 11.5px `#8C8779` (§7). Cards as `10c`.
- **Open documents with unsaved text (`16a.7`):** the tabs carry their ordinary unsaved dot, and the composer says **nothing** about it. No unsaved text goes with a Workshop message (FR-CONV-4), so there is nothing to disclose.
- **Composer footer — a new element.** The Workshop composer has no footer band today (`10c`); this one is new, not J13’s band reused. It leads with the destination: `Sends to <name> in Workshop — no document is active`, 11px `#4A463E`, then the model and send hint. No J13 standing line in Workshop (no document text is in play).

## 3. Timeline header (`16c`)

`TIMELINE` label · owning document basename 12px/500 `#33302A` (ellipsis, never wraps) · `››` at the right; under them, the history status on its own one or two lines (§7). Untitled documents show the tab's disambiguated label.

**Per-conversation memory** (findings F4–F6): facet, scroll position and unsent composer text are kept per conversation; the Address all filter keeps M4 (reset on document switch). Timeline collapse stays per window (UXR-Q13.2).

## 4. Background runs and permissions (`16d`)

- **Elsewhere row** — directly under the facet bar, `#F0EDE6`, 12px, padding 8px 14px; one row per item, max two, then `N more` / `Show all`. Order: needs permission › failed › finished › running. Present only while such an item exists in another conversation.
- Copy: `A run is working in <doc>` · `<name> in Workshop needs permission` · `Finished in <doc> · N changes` · `Run failed in <name>`. Action: `Show` (12px/500 link).
- `Show` switches to the origin (tab or Workshop); Timeline takes the rail if collapsed. A **permission** item then follows J7’s activation (focus on the request heading, `16d.2`). **Finished / failed** items follow J9’s `[Show the run]`: facet kept unless it hides the card, 12px clearance, focus on the card container. Nothing announced.
- **Nothing is answered remotely.** `Allow` / `Deny` / `[Stop]` exist only on the origin run card (FR-CONV-3, J7).
- **Tab marker:** a pending permission adds a 12px Pause disc after the tab name. An unseen finished run adds the word **New**, a failed one **Failed** (`31d`, below). Running never marks.
- **Timeline collapsed (F18):** the Elsewhere row is inside the Timeline, so other conversations surface outside it — the same mark on the document’s rail row (Workshop: the rail entry), and on the collapsed rail strip’s `››` when any row carries one. Never on the Timeline chip, which stays J7’s (`16c.5`, `16c.6`, `16k.4`).
- **Pause badge on the Timeline host** is J7’s, already project-wide (shown while the project has any pending request). **Activating it** (F7) first switches to the request’s conversation (tab or Workshop), then applies J7 unchanged — Chat selected, card expanded, focus on the oldest request heading. Workshop has no Timeline host; there the conversation pane carries the Elsewhere row (`16k.2`).
- A message sent while another conversation's run is active queues **in its own conversation** with `Queued — waits for the run in <doc>`, a second line `Goes to <doc> with the open tabs and selection as they were at Send` (11.5px `#8C8779`; FR-AGENT-7: destination and origin as captured at Send), and `Cancel`; the composer warns before Send: `A run is in progress in <doc>. A message sent now waits for it.`
- Finished-unseen clears once the origin has been shown with the card in view; failed persists until viewed the same way (F8).

### The unseen mark (`31d`)

A 15px pill, radius 8px, 500 10px, one word. The dot it replaces looked like the unsaved dot, and failed differed from finished only by colour.

| | Light | Dark | On a solid accent row |
|---|---|---|---|
| `New` | `#4F46E5` on `#E1E0F8`, edge `#B3B0E6` (4.86:1) | `#B7C0FF` on `#23284D`, edge `#A5B0FF` (8.09:1) | accent on the row's text colour |
| `Failed` | `#A33A2E` on `#F8EFED`, edge `#DCC4BF` (5.80:1) | `#FCA5A5` on `#33292B`, edge `#7A3B3B` (7.41:1) | danger ink on the row's text colour |

After the name in a tab, at the right of a rail row, before the time in the Workshop list, under `››` on the closed rail. One mark each: permission, then failed, then finished. The unsaved dot stays before the name. Tip: `Finished, not seen yet` / `The run failed, not seen yet`.

## 5. Summary handoff (`16e`)

- **Origin link card** heads a Workshop-created document's Timeline: mono `↙ FROM WORKSHOP` marker (10px/500 `#4F46E5`), `Created by a run in <name>. That conversation stays in Workshop.`, links `Show the run` · `Open <name>`.
- **Summary block** sits in the composer above the input, in the quote bar's slot (quote bar nearest the input when both exist). 1px `#D5D0C4`, r7, `#FCFBF8`, padding 9px 11px. Label `WORKSHOP SUMMARY` 10px/500 `.08em`; `from <name>` link; `· edited` when edited; `Edit` · `Remove` right. Body 12.5px/1.55, clamped to 3 lines, `Show all` / `Show less`. Footnote 11px `#8C8779`: `Goes with your next message. Nothing has been sent.` Not Source Serif, no left rule — it is not an excerpt.
- **States:** ready · show all · editing (textarea, `Done` / `Cancel`, `Your edit replaces the prepared text for this message only.`) · edited · removed (dashed one-line placeholder, `Add it back` until Send). **No not-ready, failed or re-offered state** (ruling 6): the agent supplies the summary in the call that creates the document, so it is present from the first frame or absent. Without one, nothing is preloaded and the origin link card is the only route back.
- **Record:** the receiving turn's card carries J13's `↑ OUT` line — `carried the Workshop summary from <name>` (+ `· edited`) — and `Show what was sent` discloses the exact text and source. A queued turn reads `will carry …` and is never rewritten.
- **After Send, a removed summary is not offered again.** (38-3)
- **Runs started without the composer (FR-CONV-6, D34):** no preview step, and the summary stays in the composer unchanged. The run card's `↑ OUT` line reads `Workshop summary not included — it waits for your next message`. It shows on both routes: a run started by posting a comment or reply that names an agent, `[Address with AI]` included (`16e.15`), and `Address all…` (`16e.16`).

## 5a. Hand off a summary from migrated history (`16j`)

- **Picker:** dialog 560px, opened from the migration notice’s `Hand off a summary…`. Title `Hand off from Previous project conversation`; sub `To <doc>. Choose the exchanges the summary should cover.` Find field (`Find in earlier chat`), focus there on open. Rows are **whole exchanges** (your message + the reply), grouped by day, checkbox left, none preselected; selected rows tint `#E8E7F9`. Find filters without dropping hidden selections (`Showing 2 of 5 exchanges. 1 selected exchange is hidden by Find.`). Shift-click selects a range.
- **Footer:** `Preparing sends the selected exchanges to Claude to write the summary. Nothing reaches <doc>’s conversation until you send.` Count left (`No exchanges selected` / `N exchanges selected`), `Cancel`, `Prepare summary` (primary; unavailable at zero). Escape / Cancel returns focus to the invoking button; Prepare moves it to the composer input.
- **Review:** the §5 summary block with label `SUMMARY OF EARLIER CHAT`, `from Previous project conversation · N exchanges`, actions `Change exchanges…` · `Edit` · `Remove`. This summary is made on request, so unlike §5's it can take time and can fail:
  - **Preparing (`16j.3`):** the slot appears at once with `◔ Preparing the summary…` (`role="status"`), `Cancel`, and `Send now and the summary is cancelled; your message goes without it.` Cancel removes the slot; the exchanges stay in Workshop.
  - **Waiting behind a run (`16j.7`):** `⏳ Queued behind an agent run`, `Cancel`, and `Send now and the summary is cancelled; your message waits its turn without it.`
  - **Failed (`16j.6`):** Reject-family border, `Couldn’t prepare the summary.` in `#A33A2E` (dark `#F87171`), `Try again` · `Change exchanges…` · `Remove`, and `Your 3 exchanges are still chosen. You can send without a summary.` Send is not held.
  - **One run at a time (corrected (39)).** Preparing is a run, so it takes the project's one run slot (§2 *Agent concurrency*, UXR-Q1) and waits behind any run already going. Send is never held, but **sending cancels the summary**, preparing or waiting. (38) let the message go "without it" while the summary carried on, which would have left the message queued behind a summary it didn't carry.
- **Record (exact):** `↑ OUT` line `carried a summary of N exchanges from Previous project conversation` (+ ` · edited`). Disclosure: `SENT WITH THIS TURN` + the text exactly as sent · `You edited it before sending.` when true · `MADE FROM N EXCHANGES IN PREVIOUS PROJECT CONVERSATION` + one line per exchange (date, time, first line of your message, linking to it in Workshop). The exchanges are referenced, not copied.

## 6. Cross-document run links (`16f`)

- Origin change-set card: `14 changes here · 4 in another document`, plus an `ALSO` row per affected document with `Open`.
- Affected document: one **link card** per run, `#FCFBF8`, 1px `#E3DFD6`, r7; mono `↗ LINKED RUN`; `N changes here from a run in <origin>.`; `Show the run` · `Review changes`. Files under **Changes** and **All**. No progress, permission or Stop.
- Missing origin: adds `That document is missing on disk. Its conversation is still available.`
- Tracked-change popover names the run: `From a run in <origin>` + `Show the run`.

## 7. History status and migration (`16g`)

- **Status (`16g.3`): two lines, one button.** 11px/1.4, `#6B665C` (dark `#9AA0A6`); under `TIMELINE · <document>` in the Timeline, right-aligned in the Workshop conversation header. Plain words, no Git term or path (Principle 4).

| Line | Says | When |
|---|---|---|
| Sharing | `Saved on this computer only` · `Shared with the project` · `Unreadable` | always, exactly one; *Unreadable* wins |
| Session | `Next message starts fresh` (500, body ink) · `Cannot continue` (500, `#A33A2E` / `#F87171`) | only when the next message won't simply continue. *Continuing* shows nothing extra, here or in the popover (§2) |

  The words carry the meaning; ink only supports it. Contrast on the darker rail (`#F1EEE7`): 4.92:1, 11.35:1 and 5.66:1; dark on `#26282C`: 5.59:1 and 5.34:1 for the error. Hover takes the pressed fill (`#E8E4DB` / `#3A3D42`), focus the 2px accent ring; it is never unavailable. At 900px a long Workshop name clips first; the status never does. *Fresh session started* and *Continued on another computer* are markers in the conversation, not status words.
- **Popover (`16g.4`):** one, 340px, each line that is showing explained, a 1px rule between two.
  - `Saved on this computer only`: `Another computer sees these turns only after you share this project’s history from here. Emend never shares it for you.`
  - `Shared with the project`: `Every turn here has travelled with the project. Another computer sees what its copy of the project holds.`
  - Both add `Reviews leave this history out unless you choose to share it.` (FR-CONV-8, D15). The old *Reviewers never see it* is withdrawn.
  - `Unreadable`: `Emend can’t read this history, so it can’t say where it is. Nothing was deleted.`
  - `Next message starts fresh`: `The agent’s session on this computer doesn’t hold all of this conversation. Your next message starts a fresh session from the combined history.`
  - `Cannot continue`: `Your message wasn’t sent and is still in the box. The notice in the conversation says why.`
  - `Saved on this computer only` ends with a link, `Share conversations…` (§7b).
- **Next message starts fresh:** the composer note (`16g.5`) says why when turns arrived: `Turns arrived from another computer. Your next message starts a fresh session here, from the combined history.` Send stays available.
- **Divergence marker (`16g.14`, `16g.15`, ruling 4):** where two computers continued a conversation from the same turn, Emend combines both computers’ turns in one time order and puts one quiet marker where they diverged. It uses the seam divider (`16g.6`): 18px `#D5D0C4` rule, `Continued on another computer` 11.5px `#6B665C`, flex rule. The same element appears in the Timeline and in a Workshop conversation. Nothing to choose, Send is never held, and the conversation never splits. Session reads `Next message starts fresh`, with the `16g.5` note.
- **Fresh session started (`16g.6`):** one divider at the seam: `Fresh session started on this computer, from N earlier turns and the accepted summary. M older turns were left out. No earlier tool action or delivery was repeated.` **A long history is not an error:** older turns are left out and this line counts them (FR-CONV-9).
- **Errors** (Reject-family card, `#DCC4BF` border, title `#A33A2E`; dark `#7A3B3B` / `#F87171`), in the feed where the reply would be. Session reads `Cannot continue`, Send is held, and the message stays in the box.
  - **The accepted summary can't fit (`16g.7`, `16k.8`).** Only a document's conversation can meet this, because only documents receive a handoff. `Can’t continue this conversation here` / `The Workshop summary it was given is too long to carry into a new session on this computer. Nothing was sent; your message is still in the box.` **The way out (UXR-Q26.5):** `Shorten the summary…` · `Start without it`.
    - `Shorten the summary…` (`16g.11`) opens the full text in the composer's summary slot, label `SHORTER SUMMARY FOR THE NEW SESSION`, `Cancel`. While too long: `Still too long: cut about 2,400 more characters.` in Reject ink, Send held. When it fits: `It fits. Your next message starts a new session from this.`, Send available. Both add `The full summary stays in this conversation.`
    - `Start without it` starts from the turns alone.
    - The marker says which (`16g.16`): `…from 42 earlier turns and a shortened Workshop summary. 9 older turns were left out…` or `…from 42 earlier turns. The Workshop summary and 9 older turns were left out…`.
  - **Unreadable (`16g.8`):** `Can’t read this conversation’s saved history` / `Its saved history couldn’t be read on this computer. Nothing was deleted, and your message is still in the box.` / `Try again` · `Details`. Sharing reads `Unreadable`.
  - **The session couldn't start (`16g.8`, right-hand frames; was `16g.10`):** `Couldn’t start a new session` / `The history is intact. Your message wasn’t sent and is still in the box.` / `Try again`.
- **Migration notice** — once, at the head of the first-opened document’s Timeline feed, neutral card: `Earlier project chat is in Workshop` / `Your project-wide history is now Previous project conversation. It isn’t part of this document’s conversation, and nothing from it was sent.` / `Open in Workshop` · `Hand off a summary…` (§5a) · `✕`. Not the document-notice slot. Settled on dismissal.
- **Migration in the list:** converting · failed (`Couldn’t convert earlier history. The original files are untouched.` + `Try again` · `Details`) · done (`MIGRATED`). The migrated pane carries a standing note of what it is.

## 7b. Sharing conversations (`31a`–`31c`, UXR-Q26.9)

- **Ways in:** `Share ▾` › `Share conversations…`, under `Start review…`; and the same words as a link in the status popover. Workshop and untitled documents have no Share menu, so the popover is their way in. With nothing left to share, the menu item is unavailable and the link is gone.
- **The dialog**, 480px, `Share conversations with the project`. In order: who can read it and what goes; the list; what happens later; the buttons.
  - `Anyone who can open this project will be able to read them, reviewers included: your messages, the agent’s replies, and any Workshop summary you sent. Document text you hadn’t saved isn’t included.` (FR-CONV-8)
  - `Turns you add later stay on this computer until you share again. Sharing can’t be taken back from computers that already have it.`
  - A row: checkbox, name (`· Workshop` where it is one), and how much is unshared: `18 new turns · this conversation`, `6 new turns since you last shared it`, `42 turns, never shared`.
  - A conversation with a run in it shares the turns up to its last finished one. One that can't be read is unavailable, with the reason.
- **States:** none chosen (`Share` unavailable) · `◔ Sharing 1 conversation…` · `Couldn’t share the conversations`, with the reason, `Nothing was shared, and your history is still on this computer.` and `Try again`. All or nothing.
- **Afterwards** the dialog closes, focus returns to where it was opened, and the status reads `Shared with the project`. After the next turn it reads `Saved on this computer only` again.
- **Accepted by CJ, 2026-12-26:** each share is one act (43-1); what is listed and ticked (43-2); `Set up…` when the project isn't on GitHub (43-3, `31b.6`).

## 7a. Document identity (`16l`; FR-CONV-7)

- **Relink notice** (`16l.1`): heads the Timeline of a document whose conversation can’t be matched; neutral card. `No earlier conversation found for this document` / `If you moved or renamed it while Emend was closed, you can connect it to its earlier conversation. Nothing is sent.` / `Connect earlier conversation…` (primary) · `Start fresh`. The feed is otherwise empty, never falsely continued.
- **Relink picker** (`16l.2`): `Connect <doc> to an earlier conversation`; Find; rows are conversations whose document is missing only — basename, `Was in <folder> · last turn <date> · N turns`, `Connect`. Footnote: `Only conversations whose document can’t be found are listed. You can undo this from the Timeline’s first card.`
- **Discard (F10)** (`16l.3`): J12’s Discard dialog gains one line: `Its Timeline conversation (N turns) stays in Workshop under Document not available.` Buttons unchanged.
- **Document not available (`16l.4`, `16l.6`)**, renamed from *Not in the project*, because an unsupported document is still in the project. A collapsible group at the foot of the Workshop list, `▾ DOCUMENT NOT AVAILABLE · N`, after a 1px `#E3DFD6` rule. Each row has a word tag (9.5px mono, `#E8E4DB` / `#3A3D42`):

| Tag | Second line | Action |
|---|---|---|
| `MISSING` | `Document not found` | `Reconnect…` opens the picker from the other side |
| `RECOVERED` | `Recovered text, open in a tab` | `Show` goes to that tab, whose Timeline holds the conversation |
| `UNSUPPORTED` | `Emend can’t open this document` | none; the row opens it read-only (`16l.6`) |
| `DISCARDED` | `Closed without saving` | none; the row opens it read-only |

  Opened read-only, the conversation has no message box and a line under its header gives the reason: `Emend can’t open this document, so this conversation is read-only. Its history is still here.`
- **Lifecycle (F14)** (`16l.5`): row menu `Rename` · `Delete conversation…` (`#A33A2E`). Confirm: `Delete “<name>”?` / `Its history is removed from this project, and from other computers once it is shared. Documents its runs changed keep their changes.` / `Cancel` · `Delete` (filled `#A33A2E`). No archive or export. `Previous project conversation` has no Delete.
- **No locks.** Missing and discarded entries are never styled as private or walled; any run may read them (brief, CJ 2026-10-15).

## 8. 900px, dark and platform fonts (`16k`)

Representative frames: Workshop (Win light, mac dark), permission cue expanded and collapsed (Win light, Win dark), summary handoff (mac light, Win dark), history error (mac dark; the Windows light conflict frame `16k.7` was removed in (30)). At 900px the rail stays 236; Workshop’s list narrows to **240** so the conversation keeps 424; Timeline 372, or the comments column 400 when collapsed (UXR-Q23). Dark uses `tokens.md`’s dark set only. `16k` sets UI text in `'Segoe UI Variable Text', 'Segoe UI'` (Windows) and `-apple-system` / SF Pro (macOS); the rest of turn 16 uses IBM Plex Sans. **Checked in a macOS browser only:** the mac frames rendered in the system font; the Windows frames fell back to it, because Segoe is absent there. No text clips except the intended 3-line summary clamp. Segoe metrics are unmeasured.

**Composer access line:** `A run can read this project’s other saved conversations.` 11px `#6B665C` / `#9AA0A6`, last footer row. Drawn in `16k` only.

## 9. Not drawn

Archive and export, which no requirement asks for (F14 draws Delete only); a filter or sort for the long list; the in-flight run card itself (still #1391’s — every run card in turn 16 is illustrative context).

## (50) The last frames (`42a`–`42d`)

- **`Start without it`, before Send (`42a`):** the notice is replaced by one line, `42 earlier turns go with your next message. The Workshop summary and 9 older turns are left out.`, with `Undo`, which brings the notice back. The header says `Next message starts fresh`. Send is available; nothing has been sent.
- **Dark (`42b`–`42d`)** for `16f`, `16g.2`, `.5`, `.6`, `.14`, `.15` and `16l.1`, `.2`, `.3`, `.5`. Same words and sizes.
