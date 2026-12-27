# Edits from the answers to UXR-Q26, (38) and (36)

**Status (44): accepted by CJ on 2026-12-26, to be applied in the repository.** This project doesn't edit `docs/`. Checked against main @ `0e5dcd92`. Section 1 changes a requirement and needs its own spec card.

## 1. `functional-spec.md`, FR-CONV-9 (UXR-Q26.5)

After *"Where that handoff cannot fit in the seed, Emend reports an error rather than claiming continuity."*, add:

> The author may then choose to start the session from a shortened version of the handoff that the author has edited, or without the handoff. Emend does neither unless the author chooses it. The accepted handoff stays whole in the conversation's record, and the conversation says which the new session was given.

## 2. `ux-design.md`, conversations (UXR-Q26, 38-1, 38-3)

Tick **UXR-Q26** and record these answers. Where J2 or §2 says a point *is open in UXR-Q26*, or that turn 16 *proposes answers* and *none binds until the owner rules*, replace that sentence with the answer.

1. **Naming (.1).** A Workshop conversation is *New conversation* until its first reply, then titled from the first message. The author can rename it in place, and delete it after a confirmation. *Previous project conversation* can't be deleted.
2. **Without its document (.2).** One group at the foot of the Workshop list, *Document not available*, holds the conversations of missing, recovered, unsupported and discarded documents. `[Discard]` on an untitled document keeps its conversation there, and the dialog says so. The relink route offers only conversations whose document is missing, and a relink can be undone.
3. **The migration notice (.3)** is settled when the author dismisses it, not when it first shows.
4. **The selective handoff (.4).** The author chooses whole exchanges. Before preparing starts, the surface says that the chosen exchanges go to the agent. Preparing is a run and takes the project's one run slot. Sending while it prepares or waits cancels it. The result is reviewed in the composer.
5. **A handoff that can't fit (.5).** The error offers *Shorten the summary…* and *Start without it*. Depends on section 1.
6. **Per-conversation memory (.6).** Each conversation keeps its own filter, scroll position and unsent text.
7. **The menu (.7).** *Open Workshop*, in View on macOS and in File on Windows, with no shortcut.
8. **Attention (.8).** Activating J7's Pause badge first opens the request's conversation, then follows J7. An unseen finished run is marked *New* and an unseen failed run *Failed*, on its tab, its rail row and the closed rail. The Workshop composer names its destination. The composer says that a run can read the project's other saved conversations.
9. **Sharing (.9).** *Share conversations…* in the Share menu, linked from the history status, opens a dialog where the author chooses which conversations to share. It says who will be able to read them before anything is shared. Each share is one act: later turns stay on this computer until the author shares again (43-1). The dialog lists every conversation with turns not shared yet, and ticks only the one it was opened from (43-2). Where the project isn't on GitHub, `[Set up…]` runs the set-up steps of *Start review* and returns to the dialog (43-3).
10. **An empty Workshop (38-1)** shows a ready message box. The first Send creates the conversation.
11. **A removed summary (38-3)** can be added back until Send, and isn't offered again after it.

## 3. `ux-design.md`, Part A (36)

Each is an addition, except deleting: §3 already has a line for *Delete a doc with history*, which the 20-2 item below replaces. *(Corrected in (49); this file first said there was none.)*

- **Links (17-4).** With the cursor in a link, Ctrl+Enter or ⌘+Return opens it, overriding *insert blank line* only there. The editor's context menu has *Open Link*.
- **Comment on Document (19-1, 19-3).** When the comments column is hidden, the box opens at the top right of the document and then confirms where the comment went, with *Show comments* and *Done*. An empty column says *No comments in this document*.
- **Renaming (20-3).** One rule on both platforms: none of `\ / : * ? " < > |`, no name Windows reserves, and the name keeps `.md`. While a name isn't allowed, clicking away keeps the field open.
- **Deleting with unsaved text (20-4).** Emend saves first, then moves the document to the system bin. It warns about losing changes only if that save fails.
- **Deleting a document with comments, pending changes or a conversation (20-2, chosen 2026-12-26).** Replaces §3's *Delete a doc with history* line, whose prompt asks *"Delete the document and its history?"*. They go to the system bin with the document, and restoring it brings all of them back. The dialog names all three. **Hold this line until #365 confirms it can be built.**
- **When the system bin refuses a document (43-4),** Emend says that it failed and why, says that nothing was deleted, and offers another try.
- **A narrow Windows title bar (43-5).** The document name clips first. The icon, the menus and the window buttons never move.
- **Menus (21-1).** The contents and shortcuts of File, Edit and Help are as drawn in `21b`.
- **A clipped status line (22-3)** shows its whole text in a tip, on hover and on keyboard focus. The line still never wraps.
- **An empty Recent list (23-2)** says *Projects you open appear here, newest first.*
