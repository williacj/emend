# Edits to `ux-design.md` from the answers to 41-1 to 41-8

**Status (42): accepted by CJ on 2026-12-26, to be applied in the repository.** This project doesn't edit `docs/ux-design.md`. Checked against main @ `0e5dcd92`, where that file is unchanged since `55e3d6c`. Every item adds a sentence; none replaces a rule.

1. **§2 *Agent states*, the `Working` row (41-1), add:** a running card shows the last six feed lines, with `Show N earlier` above them; the whole feed is kept.
2. **J7, *Edge states*, multiple queued permission requests (41-2), add:** a request that isn't live yet is headed `NEXT: WANTS TO RUN` and its buttons are unavailable.
3. **J1 Phase C, *Clicking any redline* (41-3), add:** where the change is linked to a comment, the popover says whose comment it answers and that accepting resolves it, with `Show comment`. *(Where the comment has other linked changes still undecided, it says only that it answers the comment, because FR-CMT-3/7 resolves the thread on its group.)*
4. **J1 Phase C, *Review 1-by-1* (41-4), add:** while the pass is on, the toolbar's counter shows the pass's own position and total.
5. **J1 Phase C, *Review 1-by-1* (41-5), add:** after the last change the pass returns to any the author stepped past; when none is undecided it closes and focus returns to the change-set card.
6. **J1 Phase C, *Changes as a list* (41-6, P2), add:** it opens over the page area from `Bulk ▾`, with the Timeline beside it, and `Back to the page` closes it.
7. **J4 *Batch*, after the card sketch (41-7), add:** where one change answers two comments, the second row reads `same change` in place of a count.
8. **J4 *Batch*, the paragraph on defenses (41-8), add:** the card doesn't collapse while a defended thread on it is still open, even when every change is decided.
