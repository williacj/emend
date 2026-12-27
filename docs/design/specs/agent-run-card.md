# The agent's run card

Mocks: turn 28 (`28a`–`28d`), refresh (41); finishes wireframe `1d`. Behaviour: `../../ux-design.md` §2 *Agent states*, *Agent concurrency* and *Reading the author's decisions*, J1 Phase A, J7, J13; FR-AGENT-3, -6, -8. Built on `src/timeline/AgentWorkingCard.tsx`. A workflow's own card is `agent-review.md`; a run that has gone quiet is `status-lines.md` (`22c`).

## The card (`28a`)

The Timeline's ordinary card, 344px, gap 9px. In order:

1. **State and clock.** `◔` in amber ink, `Agent working…` 500 12.5px, clock at the right in tabular figures.
2. **What you asked for**, one sentence. Left out when the card sits directly under your message.
3. **The feed.** 12px/1.6, a 12px mark column, then verb and file. A finished line is `✓` and secondary ink. The line in progress is `◔` and body ink. One line each, clipped with `…`; the whole line is in a tip and in the accessible name. Before the first line: `Starting…`.
4. **`↑ OUT`**, only when unsaved text was sent: on its own row under a hairline. Mono 500 10px, accent (`#4F46E5` / `#B7C0FF`), then 11.5px body ink. Copy is J13's.
5. **Stop**, right-aligned.

- **Long feeds (accepted, 41-1):** the last six lines, and `Show 14 earlier` above them.
- `◔` may turn slowly. Under reduced motion it stands still.
- **Waiting its turn:** `⏳ queued behind an agent run` and `Cancel`. **Cancelled first:** `■ Cancelled before start`.
- **Addressing comments** adds the shipped batch line, `Batch 2 · 5 addressed · 1 skipped`.

### `Checking decisions` (`28a.5`, `28c.4`, `28c.5`, `28c.7`)

One feed line for each document whose decisions the agent read: `Checking decisions positioning-brief.md`. It looks exactly like any other line. No count, result, link or icon, and never `↑ OUT`. It stays in the feed when the run finishes, stops or fails, and it adds nothing to the collapsed line: a run that did only this still says `no files read`. This answers `docs/decision-read-visual-refresh-brief.md`.

## Permission (`28b`)

- `⏸ waiting 4m` replaces the clock, in words and amber ink. No feed line is in progress.
- **The block:** padding 9px 10px, radius 6px, edge `#E0C98C` on `#FBF3E1` (dark: edge `#FCD34D` on the pane). `⚠ WANTS TO RUN` 600 11px `#8A6614` / `#FCD34D`; the command in mono, wrapped and never cut; `why: “…”`.
- **Buttons are all secondary.** `Allow once`, `Always allow ▾`, `Deny — tell it why…`. No answer is the accent colour. `Always allow ▾` is disabled when there is nothing wider to allow.
- **Deny** opens the note in place. `Send denial` is disabled while it is empty.
- **Several requests:** only the first is live. The rest are untinted, disabled, and headed `NEXT: WANTS TO RUN` (accepted, 41-2).
- **Failure:** `Couldn’t send this decision. Try again.`, danger ink, under the buttons, which stay live.
- **Focus:** following the badge puts it on the heading, never on a button. After an answer it goes to the next heading.

## Endings (`28c`)

| Ending | Card |
|---|---|
| Finished | One line: `▸ ■ Completed 0:17 · 5 files read · 2 changes`. Tab-strip fill, hover `#F0EDE6` / `#3A3D42`. `↑ OUT` keeps its own row; `↓ IN` then leads the files count |
| Opened again | `■ Completed`, clock, `Collapse`, and the feed as it was |
| Stopped, nothing changed | `■ STOPPED — nothing applied`, feed, `No files were changed.` |
| Stopped part-way | `■ STOPPED — partial delivery`, *Completed* and *Not started*, then `Review what landed` (accent) and `Retry from here` |
| Failed | `■ Agent stopped unexpectedly — <message>` in danger ink, feed, `Retry from here` only if it can resume |

Only a finished run collapses.
