# First launch, cloning, and a project opening

Mocks: turns 37 and 38, refresh (50). Finishes wireframes `1a` and `1l`. Behaviour: `../../ux-design.md` J8, J2 Phase B, J9; FR-X-5, FR-X-7, FR-X-9, FR-SKILL-1, D12. No new colours.

## The first screen (`37a`)

Centred column, 560px, 24px between parts: title, `Open a folder…` (primary) and `Clone from GitHub…`, RECENT (`welcome-recent.md`, unchanged), WRITING PARTNERS, GITHUB. Nothing here has to be finished before opening something. It replaces `1a` and the one-line stand-in for writing partners in `23a`. Below 640px of width the column is the window less 80px.

**A box:** surface fill, 1px line, radius 8px. Label 500 10.5px, .1em. Rows 9px 14px under a 1px line: a mark in a 14px column, the name (500), the state in secondary ink, the action at the right.

| State | Mark | Words | Action |
|---|---|---|---|
| Signed in | `✓` | `signed in as <account>`, or `signed in` | none |
| Installed, signed out | `○` | `installed, not signed in` | `Guide me through sign-in` |
| Not installed | `○` | `not installed` | `Get <name> ↗` |
| Looking | | `Checking…` | none |
| Couldn't look | | `Couldn’t check writing partners.` | `Try again` |

- **Guided sign-in (`37b.3`)** opens under the row: `Run this in a terminal, then come back — we’ll pick it up automatically:`, the partner's own command in a code box, `Copy command` (then `Copied`). Emend never asks for a partner's password. When the sign-in lands the row changes by itself; focus doesn't move.
- **None installed (`37a.2`)** adds one line: `No writing partner installed yet — the editor works fully; AI lights up when a partner is ready.` Said once, here.
- **GitHub (`37b.7`–`.10`):** `Not connected`, `needed only when you share or review`, `Connect now`; `Connecting`, with the code (600 15px mono), `Copy code`, `Open GitHub` (accent), `Cancel`; `Connected` and the account; or `Couldn’t connect.` with the reason and `Try again`.
- Marks are decoration. The words beside them say the same.

## Clone from GitHub… (`37c`) (accepted, 50-1)

One dialog, 500px: what, then where.

- **What:** a field, `Find a project, or paste its GitHub address`, over a list of the person's projects, newest first. A row: `✓` when chosen, name (500), owner and `private` or `shared with you`, when it changed. Chosen `#E8E7F9` / `#23284D`; hover and focus as everywhere.
- **Where:** `Keep it in`, a path and `Choose…`. The folder's name follows the project's.
- **Not connected (`37c.4`):** `Connect to GitHub` in the dialog, and pasting a public address still works.
- **Taken (`37c.5`):** `There is already a folder with that name there. Choose another place, or open that folder instead.`
- `Clone` is unavailable until both are settled. The dialog then closes and `27a`'s line takes over.

## The project-opened card (`38a`, `38c`)

First card in the Timeline when a project opens, once. 344px, the ordinary card.

- `<project> is open` (500), then a disclosure button: `Found 9 skills, 5 workflows, claude.md`. The instruction file is named only when there is one. Singulars are singular.
- Open: SKILLS, each a name and its description, two lines at most; WORKFLOWS, names only. Four skills and two workflows, then `Show 5 more`, `Show 3 more`. None: `No skills or workflows found in this project.`
- **Two partners ready (`38a.6`):** a last row, `Writing partner for this project` and a menu button. It sets this project's default. With one partner the row isn't there.
- Later it folds like any older card: `Project opened · 9 skills, 5 workflows`.

## The writing partner while you work (`38b`)

- The chip sits in the message box's footer: `Claude ▾`. Its menu ticks the current partner; a partner that can't be used is unavailable and says why. A change applies from the next message, and the menu says so.
- **It goes away mid-session:** the chip becomes `⚠ Claude — not available ▾` or `⚠ Claude — signed out ▾` in the amber family, `Send` is unavailable, and one line says what happened and where to fix it. What was typed stays. Nothing pops up.
- **No partner at all:** `Editor-only — no AI writing partner connected`, in secondary ink, in place of the message box.

## The draft-created card (`38d`)

In the Workshop conversation, after the file is saved: badge `DRAFT CREATED`, `Agent`, time; the folder (mono 11px, secondary) over the file name (500 13px); the kind and word count; `Used the skill <name>` when one was; `Opened in the editor`. If its tab is closed later that line becomes `Open`; if the file is gone, `That file is no longer in the project.` The app shows a size in bytes today; J2 asks for words.
