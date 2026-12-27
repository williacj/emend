# Edits to `ux-design.md` from the answers to 39-1 to 39-8

**Status (40): accepted by CJ on 2026-12-26, to be applied in the repository.** This project doesn't edit `docs/ux-design.md`. Quoted from main @ `55e3d6c`. Each item gives the sentence as it is and what replaces it.

## 1. Turn 16 is ratified (39-8)

- **§2 *Conversation states*, intro.** `turn 16 proposes them (`16g`, `16j`, `16l`; `specs/agent-conversations.md` §§7–7a), and they are not ratified.` becomes `turn 16 draws them (`16g`, `16j`, `16l`; `specs/agent-conversations.md` §§7–7a), ratified by the owner 2026-12-26 except what that spec marks Proposed.`
- **J2, Phase A.** `proposes the Workshop entry, list and surface. It is proposed, not ratified, and where it implies behavior this journey does not record, that behavior is open in UXR-Q26. `docs/conversations-visual-refresh-brief.md` lists what the next design refresh reconciles.` becomes `draws the Workshop entry, list and surface, ratified by the owner 2026-12-26 except what that spec marks Proposed, which is open in UXR-Q26.`
- **J2, the born document.** `Turn 16 proposes the appearance of the origin link` becomes `Turn 16 draws the appearance of the origin link`, and that paragraph's last sentence, `It is proposed, not ratified.`, becomes `Ratified by the owner 2026-12-26.`
- **J2, *Where history is*.** `Turn 16 proposes the appearance of these moments` becomes `Turn 16 draws the appearance of these moments`, and `It is proposed, not ratified.` becomes `Ratified by the owner 2026-12-26 except the recovery route in UXR-Q26.5.`
- **The amendment entry that introduces the conversations model** says turn 16 `already proposes this appearance and is not ratified`. It is a dated record; add `(ratified 2026-12-26, except what the spec marks Proposed)` after it.
- **No change** where a sentence says turn 16 *proposes answers* to UXR-Q26. Those stay open.

## 2. No Git words in a review (39-3)

- **J5, Completing.** `("Review completed · merged")` becomes `("Review completed")`.
- **J5, Cancelling.** *"End this review without merging? Reviewers keep read access until you remove them. Keep the review's comment history for later?"* becomes *"End this review without completing it? Reviewers keep read access until you remove them."* with the choices **Keep the comments** (default) and **Discard the comments**, and the buttons `[End review]` and `[Keep reviewing]`.

## 3. Starting a review (39-4, 39-5)

- **J5, end of *Pre-flight*, add:** `[Start review]` is unavailable until the sheet has at least one document and one reviewer.
- **J5, *Edge states*, add:** the review can't be started → the card says so, gives the reason, says that no one was invited and no document changed, and offers `[Try again]` and `[Edit…]`, which reopens the sheet as it was.

## 4. The stage report's buttons (39-2)

- **J3, end of Phase B, add:** `[Address findings]` opens J4's *Address all…* chooser with this review pass selected. The continue button names the stage it starts (`Continue to stage 2`) and posts those words as the author's message, so the conversation records the decision.
- **J3's sketch:** `[Continue → 2/3]` becomes `[Continue to stage 2]`.

## 5. The reviewer's window (39-6)

- **J6, *Mode boundary*, add:** on Windows the title bar carries Edit and Help only.
- **J6, *Live updates*.** `get a temporary margin tick` becomes `get a margin tick and the word *New* until they have been on screen for 10 seconds`.
- **J6, first run, add:** with no invited review, the home says `No reviews waiting`.

## 6. A clone while it runs (39-7)

- **J9, after *Edge states*, add:** while a clone runs, the status region says `Getting <name> from GitHub…`, how much has arrived, and offers `[Cancel]`, which stops the clone and removes what was fetched. Dismissing the line hides it until the outcome. A clone that fails says `Emend couldn't get <name> from GitHub.` with the reason and `[Try again]`, and leaves nothing behind.
- **§5, the item that lists what is *Deliberately not decided here*:** remove *the copy for `Clone from GitHub…` while the clone itself is running*.

## 7. Save As… on the comment (39-1)

- **§2 *Posts, and whether they started a run*, the untitled-document row.** After `` `[Save As…]` stays available``, add `, on the comment under this line as well as in the document's footer`.
