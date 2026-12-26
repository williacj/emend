# Rename and delete a document

Mocks: `20a`–`20f`, refresh (36). Behaviour accepted by the owner 2026-12-26: rename in place, delete always asks first and moves the file to the system Recycle Bin (Windows) or Trash (macOS).

## The row menu (`20a`)

Right-click a document's row in the project rail, or press the menu key / Shift+F10 on a focused row: **Open**, separator, **Rename** (F2 on Windows), **Delete…**. Menu card 200px, the ordinary menu treatment (`platform-variants.md` *Windows title-bar menus*). On macOS no shortcut is shown (question 20-1).

## Rename (`20b`)

- The row becomes a text field in place: same height, 1.5px accent edge, radius 5px, 12.5px, with the name selected up to `.md`.
- Enter commits; Esc cancels and restores the name; clicking away commits. The tab, the title bar and links in the rail follow the new name.
- **Errors (Proposed copy, question 20-3):** the edge turns reject red (`#A33A2E` / `#F87171`) and a message box sits under the field (`#F8EFED` fill, `#DCC4BF` edge, `#A33A2E` text 5.8:1; dark `#33292B`, `#7A3B3B`, `#FCA5A5` 7.41:1) with a leading **!**. Enter does nothing while it shows; typing clears it.

| Case | Message |
|---|---|
| Name taken | *partner-faq.md is already in this folder. Choose another name.* |
| Empty | *Type a name for the document.* |
| Not allowed, Windows | *A name can't contain \ / : * ? " < > or \|.* |
| Not allowed, macOS | *A name can't contain a colon (:) or start with a dot.* |

## Delete (`20c`–`20e`)

An in-app modal, 440px, radius 8px (Windows) / 12px (macOS), over a scrim (`rgba(31,29,26,.18)`; dark `.45`). Title 600 14px, body 12.5px/1.55.

- **Cancel is the default and has focus.** Esc cancels. Windows order: action, Cancel. macOS order: Cancel, action.
- The action is named for what happens, in the reject red: *Move to Recycle Bin* / *Move to Trash* (white 6.56:1; dark `#1E1F22` on `#F87171` 5.96:1).

| Case | Body |
|---|---|
| Plain (`20c`) | *It moves to the Recycle Bin. You can restore it from there.* |
| Comments or pending changes (`20d`, Proposed) | adds *Its 3 comments and 2 pending changes go with it.* |
| Unsaved text (`20e`, Proposed) | *It has changes that aren't saved. Those changes will be lost.* / *The saved version moves to the Recycle Bin. You can restore it from there.* Button: *Delete and Lose Changes* |

Whether comments and changes go to the bin with the file is question 20-2.

## When the move fails (`20f`, Proposed)

Nothing is removed. The status region shows *Emend couldn't move outline.md to the Recycle Bin.* then, in secondary ink, the reason and *The document is still in the project.* Dismiss only.
