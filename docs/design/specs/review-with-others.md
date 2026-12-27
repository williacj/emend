# Reviewing with other people

Mocks: turn 26 (`26a`–`26h`), refresh (39); finishes wireframes `1i`, `1j`, `1k`. Behaviour: `../../ux-design.md` J5, J6, J10, J11, §2 *Review states* and *Review workspace states*; D9, D16, D18 to D20. Git words never appear. `GitHub ↗` on the live card is J5's one stated exception; GitHub is also named where the person needs an account.

## The author

**Start review (`26a`).** A dialog, 480px, the dialog tokens of `document-rename-delete.md`. Documents (this one ticked), `+ Add documents…`, Name, Reviewers, Note to reviewers, buttons. Focus starts in Reviewers.
- What has to be set up first is one line with one button above the buttons, one at a time: `This folder isn’t versioned yet — set that up?` `Set up`; then GitHub, `Make private copy`. *Start review* becomes available when nothing is left.
- A reviewer is a chip: `@marcus-l · will send invite`; an unknown name takes the Reject edge **and** says `not found`, with a sentence under the field.
- *Start review* is unavailable without a document or a reviewer (accepted, CJ 2026-12-26, 39-4).

**The review bar (`26b`).** Under the title bar, full width, above the rail and the tabs, and under the status band if that is showing. **36px in every state, one line.** `⇄ In review` (accent ink, 500) · name (500) · 20px faces · `3 open comments` · sync at the right.
- Sync is a button and always a glyph with a word: `✓ Synced`, `⇡ Syncing`, `⚠ Offline — will sync when connected`. No colour.
- With more than one review the name is a switcher, `Launch brief ▾ 1 of 3`.
- The name clips first. Below 1000px the faces become `2 reviewers`. The sync words never clip.

**The card (`26c`).** `REVIEW` while it gets ready (`Getting the review ready…`), `REVIEW LIVE`, `REVIEW COMPLETED`, `REVIEW ENDED`. The live card lists each reviewer and what they are doing (`invited`, `viewing now`, `invited 3d ago` with `Resend`; nothing for someone who has joined and isn’t looking), then `View comments`, `Complete…`, `Cancel review`, `GitHub ↗`. Couldn't start (accepted, 39-5): `Couldn’t start the review`, the reason, that no one was invited and no document changed, `Try again` · `Edit…`, which reopens the sheet as it was.

**Completing (`26d`).** Undecided changes stop it: they are listed per document, `Review them now` leads and `Complete review` is unavailable. Open comments are a sentence, not a stop.

**Ending early (`26d.4`).** `End this review without completing it?` Two choices with their results under them, *Keep the comments* chosen. `End review` is the danger button; the other says `Keep reviewing`, not Cancel. Accepted, 39-3: no *merge* in any form.

## The reviewer

Absent, not greyed out: rail, tabs, agent, formatting, Accept, Reject, Resolve, Dismiss, Reopen, and any *finish review*.

- **Arriving (`26e`):** one button, `Sign in with GitHub`; then the code (Plex Mono 600 28px) with `Open GitHub` and `Copy code`; then `REVIEWS WAITING FOR YOU`, with `Signed in to GitHub as …` and `Sign out` under the list (FR-X-9, §2 *Reviews waiting*); then the reviewer's window at once, saying `Opening review…`.
- **Window (`26f`):** a 44px top bar: the review's name with `Documents: 3 ▾`, `from CJ`, what just happened, `Back to reviews`. The page, and a 372px REVIEW column.
- **Selecting text** offers `Comment` and `Suggest`. *Suggest* starts from the words on screen and shows the old and new wording under `CJ will see`.
- **Tracked changes** show in the ordinary redline and can't be decided.
- **The author edits:** the bar says `Document updated · just now`; the paragraph gets a 3px accent bar and the word `New`. The page never moves. It goes once the paragraph has been on screen for 10 seconds (accepted, 39-6).
- **Offline:** `⚠ Offline — comments will sync` in the bar and `⚠ Will sync` on each unsent item.
- **Outcomes on a comment (`26g`):** `Suggested — awaiting author`, `✓ Applied by CJ`, `✓ CJ resolved this comment`, `⊘ CJ dismissed this comment` with any note, `↺ CJ reopened this comment` under the line it reverses, `original text changed` with the old words, `Not sent — review ended` with `Copy`. 11.5px/500 body ink, always words.
- **Review-level messages (`26h`):** the reviewer's status line, 46px, above the top bar, not dismissible: can't be loaded (`Try again`, `Back to reviews`), completed, ended. Ended keeps the page, read-only; with the comments discarded, the column says `The review history was discarded by CJ` and keeps what this reviewer hadn't sent.
- **Windows menus:** Edit and Help (accepted, 39-6); an empty list says `No reviews waiting`.

## Not drawn

The author's card for a reviewer's suggestion with `Apply` (J4), `Set up` and GitHub sign-in for the author, choosing documents behind `+ Add documents…`, removing a reviewer's access, and the invitation email.
