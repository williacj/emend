# Changes in the Simple view — change bars

**(41)** The popover in `18b` is now the window in `deciding-changes.md` (`29a`), 344px.

Mocks: `18a` (in the window), `18b` (states), refresh (36). FR-ED-4 **Display: Simple** shows the final text. A pending change is marked only by a bar in the left margin.

## The bar

| Property | Value |
|---|---|
| Size | 3px wide × line height (22px at the 15.5/1.75 body), radius 2px |
| Position | 26px left of the text column, one bar per line that holds a pending change |
| Colour | `#6B665C` (5.51:1 on the canvas) / dark `#9AA0A6` (6.24:1 on the pane) |
| Hover / open | 5px wide, body ink (`#33302A` / `#E6E7EA`), tip *1 pending change · click to review* |
| Keyboard focus | 2px accent ring at 2px offset, radius 3px |

The bar is neutral on purpose. Amber means a comment, green and red say what kind of change it is; the bar only says that something on the line is pending.

- **Several changes on one line:** one bar, with the count in Plex Mono 600 10px to its left. The count carries "several", not the colour.
- **Deleted paragraph:** the final text has no line to mark, so a 14px × 3px horizontal mark sits in the gap where the paragraph was. Its window shows the removed text struck through.
- **With a comment:** bars are in the left margin and comment icons stay in the right gutter (`comments.md`), so one line can carry both.

## Interaction

- Each bar is a `<button>`: *1 pending change on this line. Review*, *3 pending changes on this line. Review*, or *Deleted paragraph. Review*. Bars are in the Tab order in document order.
- Click or Enter opens **the same window as clicking the change**, anchored under the line. Esc closes it and returns focus to the bar.
- **Several on a line (accepted, CJ 2026-12-26):** the window opens on the first change and steps with ‹ › and *1 of 3*. Accept and Reject act on the change shown.
- Bars appear only in Simple. All shows the marks themselves; None and Original show no pending changes.
