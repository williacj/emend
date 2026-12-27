# An agent's review — progress, report and findings

Mocks: turn 25 (`25a`–`25d`), refresh (39); finishes wireframe `1g`. Behaviour: `../../ux-design.md` J3, §2 *Severity encoding rule* and *Agent states*, D7, D25, FR-REVIEW-3.

## Severity, everywhere

A letter in a 17×16px box (radius 4px, 1px edge, Plex Mono 600 10px) and, where there is room, the word.

| | Light, on the page / on a card | Dark, on the pane |
|---|---|---|
| `C` Critical, `H` High | `#A33A2E` (6.34:1 / 6.56:1) | `#F87171` (5.96:1) |
| `M` Medium | `#8A6614` (5.08:1 / 5.26:1) | `#FCD34D` (11.43:1) |
| `L` Low | `#6B665C` (5.51:1 / 5.71:1) | `#9AA0A6` (6.24:1) |

Critical and High share a colour, so the letter is what tells them apart. No new colour is added.

## Progress card (`25a`)

The Timeline's ordinary card, 344px, gap 9px. In order: `WORKFLOW` badge, name (500), clock at the right · `Stage 1 of 3 · fact-check` · `◔` and what it is doing now, secondary ink · `Findings so far: 3` and a count for each severity found (`No findings so far` before the first) · `Stop`, at the right.

- Counts change in place. The card doesn't add a row per finding.
- A Critical still open from an earlier stage is a chip beside the stage: `C 1 Critical open`, `#DCC4BF` / `#7A3B3B` edge.
- Waiting for permission: `⏸ Waiting on permission` in place of the activity, and the request inside the card (J7). Waiting its turn: `⏳ Queued behind an agent run` and `Cancel`.

## Report card (`25b`)

The emphasized card. `STAGE DONE` badge, the skill, `1 of 3` · `Verdict:` and the workflow's words (600, no colour) · all four counts, zeros included · findings, Critical first · the buttons.

- **A finding row** is a button: letter, one or two lines, section. Hover `#F0EDE6` / `#3A3D42`; focus 2px accent. It goes to the passage and selects the comment.
- **Coming back later (`25b.4`):** `4 addressed · 2 dismissed · 1 open`, and each closed row says `addressed` or `dismissed` in secondary ink. Open rows stay in body ink, 500. A dismissed finding is never counted as addressed.
- **Many (`25b.5`):** the first five by severity, then `Show all 14`.
- **Buttons:** `Address findings` is the accent button while there are findings; `Continue to stage 2` is when there are none, and is absent on the last stage. Neither is ever unavailable. `Address findings` opens the *Address all…* chooser (`15a`) already set to this review pass; `Continue to stage 2` posts those words as the author's message (accepted, CJ 2026-12-26, 39-2).
- **Stopped and failed (`25b.7`, `25b.8`):** what finished, what was kept, what didn't start, `Retry from here`.

## Findings (`25c`, `25d`)

- **Card:** a comment card whose header is the severity word and `fact-check · Stage 1` where a person's name would be. No avatar, no `✎`. `Suggested:` leads the recommendation. Everything after that is the ordinary card (`comments.md`).
- **Dismissed (`25c.4`, accepted; every state in `32b`):** the dashed quiet card of a resolved comment with `⊘ Dismissed` in secondary ink, never the green pill, and `Reopen`.
- **Margin mark:** the letter and a 3px bar in the severity's colour, line height tall, from 54px to 35px left of the text. The change bar of Display: Simple stays at 26px, so both fit on one line (`25d.2`). A button: *High finding. Show it*. Bar 5px on hover; 2px accent focus ring.
- **Comment icon:** the ordinary 24×20 icon in the right gutter, with the letter in it and its edge in the severity's colour; the accent when selected.
- **Findings filter:** under the pills, `launch-review ▾`, `All severities ▾` and `4 findings`.
- Marks follow the text; the report orders by severity. A finding that arrives moves nothing.

## Two findings on one line (`41d`, refresh (50)) (accepted, 50-11)

One margin mark and one comment icon: the letter of the higher severity, with `+1` under it in secondary ink, 500 9.5px mono. The button is 28px high and is called *2 findings on this line. Highest: High. Show them*. Pressing it shows every card, higher first.
