# Status lines — automatic history, older-version items, a run gone quiet

Mocks: `22a`–`22c`, refresh (36).

## Automatic history is skipped (`22a`)

Words, rules, rank and clearing are `../ux-design.md` §2 *Automatic history states* (proposed 2026-12-26, UXR-Q30). This file answers **UXR-Q30 item 1, the line's appearance**.

- **The status region's existing band, unchanged** (`project-open-status.md`): full workspace width under the title bar, above the rail, tab strip and timeline (authoring) or the project-home strip (workshop); `#F7F5EF` fill (dark `#26282C`), `#E3DFD6` bottom edge, min-height 46px, one line, 12.5px/1.45.
- **Rank within the line:** *Your documents still save as usual.* in body ink (`#33302A`), then the reason sentence in secondary ink (`#6B665C`, 5.23:1 on the band). The tail ellipsis reaches the reason first, so the saving sentence is the last to go (`22a` 900px frames).
- No icon, no colour, no severity. Dismiss (✕, 24px) is the only control; its focus ring is the 2px accent ring at 1px offset.
- A quieter treatment was considered and rejected: one region with two looks would make its single-message rank harder to read.
- **Reading a clipped line (accepted, 22-3, `22a.rest`).** The line never wraps (§2, UXR-Q15). Hovering a clipped line shows the whole line in a 460px tip, wrapped (tip tokens as `formatted-view.md` links). While the line is clipped, its text joins the Tab order and shows the same tip on focus. An unclipped line adds nothing. Screen readers already get the full text.
- Never on the welcome screen or in reviewer mode.

## Comments or changes from an older version (`22b`, accepted CJ 2026-12-26)

- Same band, shown when the document opens, Dismiss only. It ranks above the automatic-history line and below anything the author asked for.
- Words: *Some comments and changes from an older version of Emend couldn't be brought into &lt;document&gt;.* then, in secondary ink, *2 comments and 1 change were left out. Everything else is here.* Only the kinds that were left out are named.
- Not the amber document-notice slot: nothing the author wrote is at risk.

## A run that has gone quiet (`22c`, accepted CJ 2026-12-26)

- The run card's header reads *Agent · working, no recent activity*; its dot turns from amber to secondary grey; a quiet box above Stop says *No activity for 6 minutes. It may still be working, or it may be stuck. Stop it if you no longer want to wait.* (box: toolbar fill, 1px edge, radius 6px, 12px/1.5).
- The words carry the state. Emend never stops the run; Stop stays on this card (J10).
- Shown after 5 minutes with no output. The minutes count up. Announced once, politely, when it first appears; it leaves silently when the run reports anything.
