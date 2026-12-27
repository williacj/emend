# Deciding changes

Mocks: turn 29 (`29a`–`29e`) and turn 30 (`30a`–`30c`), refresh (41); finishes wireframes `1e` and `1f`. Behaviour: `../../ux-design.md` J1 Phase C, J4 *Batch*, §2 *Tracked-change states* and *Change-set decision provenance*, §4 toolbar; FR-CHG-3, -4, FR-AGENT-6, FR-CMT-4. Built on `RedlinePopover.tsx`, `RedlineToolbar.tsx`, `ChangeSetCard.tsx`.

## The window on a change (`29a`)

344px, padding 11px 13px, radius 8px (Win) / 10px (mac), 1px `#D5D0C4` / `#3A3D42`, shadow `0 8px 22px`. It opens under the change, 302px wide when the page is narrow.

1. **Header:** kind in ink 500 (`Replacement`, `Insertion`, `Deletion`), then who and when, then `✕`. Marks with no record say `no author recorded` and nothing else.
2. **The text:** `Now` and `Proposed` (or `Added`) in an 11px label column beside Source Serif 13.5px. The words mean struck-through and underlined text never depend on colour.
3. **The agent's note**, behind a 2px rule in the line colour.
4. **A linked comment (accepted, 41-3):** `Answers a comment by Dana R. Accepting resolves it.` and `Show comment`. If the comment has other changes still undecided, only the first sentence and the link.
5. `✓ Accept` and `✕ Reject`.

`18b`'s 320px popover becomes this window.

### Accept and Reject

Used in the window, the toolbar, sections, comment rows and the list.

| | Rest | Hover | Dark | Dark hover |
|---|---|---|---|---|
| Accept | `#2E6B44` on `#EDF4EF`, edge `#A9C4B2` (5.69:1) | on `#DDEBE1` (5.16:1) | `#86EFAC`, edge `#3A3D42` (10.52:1) | on `#3A3D42` (7.77:1) |
| Reject | `#A33A2E` on `#F8EFED`, edge `#DCC4BF` (5.80:1) | on `#F1E1DD` (5.17:1) | `#F87171`, edge `#3A3D42` (5.34:1) | `#FCA5A5` on `#3A3D42` |

Focus is the 2px accent ring. Disabled is the shared disabled ink with no tint.

## The toolbar group (`29b`)

`✓ Accept` · `✕ Reject` · `‹ 3 of 14 ›` · `Bulk ▾`. It is there only while the page has a change to decide, and never shown disabled as a whole. `Bulk ▾`: Accept or Reject all insertions, Accept or Reject all deletions; a kind the page lacks is disabled. When room runs out the right-most leaves first: Bulk, stepper, Reject, Accept. At 1280px on macOS, where Accept prints its shortcut, Bulk is already in `⋯`.

## One by one (`29c`)

- Starts at the card's first undecided change. The page scrolls to it and the change gets a 1.5px secondary-ink outline, so it isn't mistaken for keyboard focus, which is on `Accept & next`.
- `✓ Accept & next` Ctrl+Enter / ⌘⏎; `✕ Reject & next` Ctrl+Backspace / ⌘⌫; `‹ ›` steps without deciding; `✕` or Esc ends it.
- **One count (accepted, 41-4):** the toolbar shows the review's own `3 of 14`.
- **The end (accepted, 41-5):** it returns to any change you stepped past. When none are left the window closes and focus goes to the card.
- A permission request that arrives meanwhile changes nothing here (`29c.2`).

## The card for one delivery (`29d`)

Layout is `timeline-rail.md` *Change-set (revision) card*. States:

| State | Card |
|---|---|
| Waiting | Sections closed, all four buttons |
| Section open | `✓ Accept section`, `✕ Reject section` |
| Some decided from the page | Counts fall; `↳ 3 changes decided elsewhere`, secondary ink, 12px |
| All decided | One line, `summary · 14 changes decided`; `↳ also decided 2 linked changes outside this set` beneath if so |
| Undone | Exactly the waiting card |
| Text doesn't match | No counts, sections or `↳` lines. §2's sentence in an amber-edged note; every button disabled |

## Changes as a list (`29e`, P2)

Over the page area, with `Back to the page` (accepted, 41-6). `14 changes to decide`, filters All, Insertions, Deletions; rows by section with kind, text, who, `✓ Accept`, `✕ Reject`, `Go to`. Not needed for the first release.

## What comes back from *Address all* (`30a`–`30c`)

The same card, grouped by comment.

- **Header:** badge `ADDRESSED 6 COMMENTS`, `Agent`, time; `9 changes · 5 replies · 1 defense`.
- **A row:** severity letter (`agent-review.md`) where the comment has one, the comment in a few words on one line, the count. Opened: the agent's reply, then Accept, Reject and `Show comment` for that comment only. Accepting resolves it.
- **No change:** the row says `replied` and doesn't open. **Decided:** `✓ accepted` or `✕ rejected`.
- **One change, two comments:** the second row says `same change` (accepted, 41-7). Accepting resolves both.
- **Defended:** below a hairline, `⚑ defended: …`, the reason in quotes, and `Reply`, `Dismiss`, `Show comment`. Accept all and Reject all never touch it.
- **All decided with a defense open (accepted, 41-8):** the card stays, without its buttons, until the defense is answered. Then it collapses.
- **Interrupted (`30b`):** the run card's stopped state counts comments; what was delivered stands. A comment that got nothing says `Address run stopped — nothing proposed for this comment.`
