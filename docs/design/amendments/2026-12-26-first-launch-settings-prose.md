# Edits to `ux-design.md` from 50-1 to 50-14

**Status (51): accepted by CJ on 2026-12-26, to be applied in the repository.** Checked against main @ `cb2a80e`. Appearance is `docs/design/`'s, turns 37–41.

## J8 Screen 1 (50-1)

- Add: `[Clone from GitHub…]` opens one dialog, what and then where: choose one of your projects or paste an address, then the folder that will hold it. Not connected to GitHub: connect there, or paste a public address. A folder name already taken is said before anything starts.

## J5 and J6 (50-5, 50-6, 50-7)

- **J5, the sheet, add:** `[+ add documents…]` lists the project's documents by folder, with ticks and a search. An untitled document isn't offered.
- **J5, *Cancelling*, add after *Reviewers keep read access until you remove them*:** `[Reviewers…]` on the review's card, live or ended, lists who can still read the project because of an invitation, and removes them. It confirms, saying that this covers every review in the project and that comments already posted stay.
- **J6, *Path to the door*:** *You can comment on this PR directly* becomes *You can comment on this page directly*.

## §4 (50-2, 50-3, 50-4, 50-13)

- ***Settings*:** GitHub disconnect confirms, saying that live reviews stop updating until you connect again. Notifications has two toggles: when an agent needs you (default on) and when an agent finishes (default off). Feedback opens a public GitHub page with the author's words filled in, and the author sends it there; nothing from any document is added.
- **J7, *Away-from-keyboard*:** *(default on)* becomes *(default on, toggleable)*.
- ***Right-rail occupancy*, add:** the two occupants swap in one step, with no animation, and the document does not move.

## Toolbar, rail, comments, findings, images (50-8 to 50-12)

- **UXR-Q14.5:** the redline group appears and disappears at once, with no animation. Overflow is worked out afresh each time; nothing is remembered. That answers the item’s two appearance questions; re-measuring the breakpoints with platform fonts is still owed. The focus rule of J12 Phase C is unchanged.
- **§2 *Project rail states*, add:** a description is at most two lines; the rest is available on hover, on keyboard focus, and in the accessible name. The label of the section in view stays at the top while the rail scrolls.
- **§4, comments column, add:** `Loading comments…` while loading; `Comments unavailable` with `[Try again]` on failure. No surface shows a comment count until the load succeeds.
- **J3, add:** findings on the same line share one margin mark, which shows the highest severity and how many more there are, and opens them all.
- **Images, add:** an image has a context menu, by pointer or keyboard. It never offers to load an image from the web.

## Voice (50-14)

- **§2 *Voice / dictation states*, add:** a reviewer's comment composer has the same mic, with the same states and recovery. Dictation fills the draft and never posts it. The *Suggest* box is not included; nothing has been decided about it.
