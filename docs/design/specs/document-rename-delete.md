# Rename and delete a document

Mocks: `20a`–`20f`, refresh (36). Behaviour accepted by the owner 2026-12-26: rename in place, delete always asks first and moves the file to the system Recycle Bin (Windows) or Trash (macOS).

## The row menu (`20a`)

Right-click a document's row in the project rail, or press the menu key / Shift+F10 on a focused row: **Open**, separator, **Rename** (F2, on both platforms, as accepted in #321), **Delete…**. Menu card 200px, the ordinary menu treatment (`platform-variants.md` *Windows title-bar menus*).

## Rename (`20b`)

- The row becomes a text field in place: same height, 1.5px accent edge, radius 5px, 12.5px, with the name selected up to `.md`.
- Enter commits; Esc cancels and restores the name; clicking away commits. The tab, the title bar and links in the rail follow the new name.
- **Errors (accepted, 20-3):** the edge turns reject red (`#A33A2E` / `#F87171`) and a message box sits under the field (`#F8EFED` fill, `#DCC4BF` edge, `#A33A2E` text 5.8:1; dark `#33292B`, `#7A3B3B`, `#FCA5A5` 7.41:1) with a leading **!**. Enter does nothing while it shows; typing clears it.
- **One rule on both platforms**, the stricter one, so a project shared between a Mac and a Windows computer never holds a name one of them can't use.
- **Clicking away while the name is invalid** renames nothing. The field stays open with its message and focus returns to it; Esc restores the old name (`20b.7`).

| Case | Message |
|---|---|
| Name taken | *partner-faq.md is already in this folder. Choose another name.* |
| Empty | *Type a name for the document.* |
| Character not allowed (both platforms) | *A name can't contain \ / : * ? " < > or \|. Those characters don't work on every computer that shares this project.* |
| Windows reserved name (CON, PRN, AUX, NUL, COM1–9, LPT1–9; both platforms) | *CON is a name Windows keeps for itself. Choose another name.* |
| `.md` removed | *Keep .md at the end of the name, so Emend can open it.* |
| Clicked away while invalid | the case's own message, plus *Fix it and press Enter, or press Esc to keep outline.md.* |

## Delete (`20c`–`20e`)

An in-app modal, 440px, radius 8px (Windows) / 12px (macOS), over a scrim (`rgba(31,29,26,.18)`; dark `.45`). Title 600 14px, body 12.5px/1.55.

- **Cancel is the default and has focus.** Esc cancels. Windows order: action, Cancel. macOS order: Cancel, action.
- The action is named for what happens, in the reject red: *Move to Recycle Bin* / *Move to Trash* (white 6.56:1; dark `#1E1F22` on `#F87171` 5.96:1).

| Case | Body |
|---|---|
| Plain (`20c`) | *It moves to the Recycle Bin. You can restore it from there.* |
| Comments, pending changes or a conversation (`20d`, **blocked on the Architect**, question 20-2) | Names all three, and says plainly whether restoring the file brings them back. Two wordings are drawn, one for each answer: *…Restoring it from there brings back the text only. Its 3 comments, 2 pending changes and its conversation are deleted with it and can't be restored.* or *It moves to the Recycle Bin with its 3 comments, 2 pending changes and its conversation. Restoring it from the Recycle Bin brings all of them back.* |
| Unsaved text (`20e`) | *Emend saves its latest changes first.* / *Then it moves to the Recycle Bin. You can restore it from there.* Button: *Move to Recycle Bin*. |
| The save first fails (`20e.5`–`20e.8`) | Title *Emend couldn't save outline.md first*; the reason; *Nothing has been deleted yet.*; *If you delete it now, the changes made since it was last saved are lost.* Buttons *Delete Anyway* and Cancel (default). |

FR-ED-8 says deleting a document *prompts about* its sidecar data. Counts alone don't meet that if the dialog then promises a restore that doesn't bring the data back, so the wording waits for the Architect to settle what a restore recovers.

## When the move fails (`20f`, accepted, 43-4)

Nothing is removed. The status region shows *Emend couldn't move outline.md to the Recycle Bin.* then, in secondary ink, the reason and *Nothing was deleted.* **(44)** `Try again` (secondary button) sits before the ✕ and repeats the move without asking again; if that fails too, the line returns with the new reason. The reason clips first, never the button.
