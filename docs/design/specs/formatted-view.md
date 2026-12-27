# Formatted view (Rich text) — code, task lists, tables, images, links

Mocks: `17a`–`17f` (refresh (36)). Read `tokens.md` and `platform-variants.md` first. Behaviour is the owner's acceptance of 2026-12-26; every question it raised was accepted by CJ on 2026-12-26.

Everything here applies in **Rich text**. In Markdown view the source shows as it is.

## Inline code and code blocks (`17b`)

| Part | Light | Dark | Notes |
|---|---|---|---|
| Inline code | IBM Plex Mono 13.5px, `#33302A` on `#F0EDE6` (11.25:1), radius 4px, padding 2px 5px | `#E6E7EA` on `#2E3035` (10.68:1) | Backticks hidden |
| Code block | Plex Mono 13px/1.6 on `#F5F3ED` (11.85:1), 1px `#E3DFD6`, radius 6px, padding 12px 14px | `#26282C`, 1px `#3A3D42` | Fences hidden, also with the cursor inside |
| Language label | Plex Mono 500 10.5px, `#6B665C` (5.14:1 on the block), top-right 6px/10px | `#9AA0A6` (5.59:1) | Only when the fence names a language. No highlighting, no copy button |
| Long line | Never wraps. The block scrolls sideways inside the column, with a 5px scroll indicator and a 28px fade at the cut edge | same | Shift+wheel and the arrow keys scroll it |

With *Reveal markup at cursor* on and **Display: All**, the fences show while the cursor is in the block (§2 *Markup reveal preference*). Default off.

## Task lists (`17c`)

- `[ ]` / `[x]` and the list marker are hidden; a 16px checkbox takes their place, radius 4px, 1.5px edge, aligned to the first line.
- Unticked edge `#8C8779` (3.46:1 on the canvas) / dark `#9AA0A6` (6.24:1). Ticked: accent fill with a white tick (6.29:1) / dark `#A5B0FF` with `#10131A`.
- Hover: edge to body ink and the hover fill. Keyboard focus: 2px accent ring at 2px offset. The box is in the Tab order and Space toggles it.
- A click on the box toggles it and writes the Markdown; a click on the text places the cursor. With Track on, a tick is a tracked change.
- **Can't be changed (accepted, CJ 2026-12-26).** Where the pane can't be edited, the box keeps its tick but takes a neutral fill (`#F5F3ED` empty, `#6B665C` ticked), ignores clicks, leaves the Tab order, and explains itself on hover (*Ticks can't be changed in Display: Original*).

## Tables (`17d`)

- **Formatted:** header cells Plex Sans 600 13.5px on the block fill; body cells Source Serif 4 14.5px/1.5; padding 7px 12px; 1px `#DCD7CC` grid (dark `#3A3D42`). Alignment follows the Markdown.
- **Cursor in the table:** the whole table becomes its pipe text in Plex Mono 13px/1.7 on the toolbar fill, with a 3px accent bar on the left and the caption *Markdown table · shown as text while the cursor is in it* (11.5px secondary ink). It turns back when the cursor leaves. The bar and caption mark the state; the font alone does not.
- **Wide:** columns never squeeze below their content. The table keeps the column width and scrolls sideways inside itself, with a 36px fade and a 5px indicator.
- **Tracked changes:** ordinary insertion and deletion marks inside cells. A new row marks every cell inserted; a deleted row strikes every cell. The pipe text carries the same marks.

## Images (`17e`)

- **Project images:** own size up to the column width, radius 4px. The alt text is the accessible name.
- **Very large (accepted, CJ 2026-12-26):** scaled to the column width and no taller than 640px; a tall image is centred on the block fill. Never upscaled.
- **Missing / unreadable / on the web:** a dashed `#8C8779` frame (dark `#9AA0A6`) on the toolbar fill, a picture glyph, a 500 12.5px heading, a 12px detail line, and the alt text in Source Serif italic, in quotes.

| Case | Heading | Detail |
|---|---|---|
| Missing | *Image not found* | `<path>` *isn't in the project.* |
| Unreadable | *Can't show this image* | `<path>` *isn't an image Emend can read.* |
| On the web (never loaded) | *Web image, not loaded* | *Emend doesn't load images from the web.* `<address>` |

Wording accepted (CJ, 2026-12-26). There is no button to load a web image.

## Links (`17f`)

- Accent text (`#4F46E5` 6.08:1; dark accent ink `#B7C0FF`) with a 1px underline at 2px offset. Hover adds the `#E8E7F9` tint behind it (5.16:1).
- **A plain click places the cursor.** Ctrl+click (⌘-click) opens.
- **How it is learned:** hovering for 500ms shows a dark tip, **Ctrl+click to open** / **⌘-click to open**, and the address, clipped. Tip: `#1F1D1A` with `#FCFBF8` text (16.25:1); dark `#E6E7EA` with `#1E1F22` (13.33:1); 11.5px, radius 6px.
- With the modifier held over a link, the pointer becomes a hand and the underline thickens to 2px.
- **Keyboard (accepted, 17-4):** when the cursor enters a link, the same tip shows **Ctrl+Enter to open** (**⌘+Return**). This is a **deliberate override**: the editor's default keys bind Ctrl+Enter / ⌘+Return to *insert blank line*, and that binding stays everywhere except while the cursor is inside a link. The editor's context menu (menu key or Shift+F10) also gains **Open Link** and **Copy Link Address**, so the override is never the only keyboard route.
- **Where it opens (decided in #321, item 17):** web addresses in the system browser; links to another document in the project in a tab.

## 900px

`17a.5`/`17a.6`: code blocks and tables keep the column width and scroll inside themselves; nothing widens the page.

## An image’s menu (`41f`, refresh (50)) (accepted, 50-12)

Right-click, `Shift+F10` on Windows, `Control+Return` on macOS. `Choose another image…` · `Edit description…` · `Copy image path` | `Comment` | `Remove image`. On the web: `Edit description…` · `Copy address` · `Open in browser ↗` | `Comment` | `Remove image`. Never *Load*. An image that does show has the first menu.
