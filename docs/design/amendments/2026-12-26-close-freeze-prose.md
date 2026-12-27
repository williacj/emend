# Edits to `ux-design.md` from 52-1 (UXR-Q14.7)

**Status (53): accepted by CJ on 2026-12-26, to be applied in the repository.** Checked against main @ `d117633`.

- **§3 *Save-as latching, session-write finalization, and focus*, second guarantee, add:** the frozen region is everything Emend draws in the window except the words `Saving your session…`: the project rail, the review bar, tabs, toolbar, document, Timeline or comments column, the rest of the status bar, the Windows title-bar menus and `Share`. On macOS the system menu's commands are unavailable. Opening a document or sending a message would change what is being saved. The window's own buttons stay live, and closing again joins the attempt.
- **Same place, third guarantee, add:** the shell-level element that owns the attempt is that status text.
- **§5 UXR-Q14.7:** tick it. Drawn in `docs/design/` turn 43 (`43a`, `43b`), ratified by CJ 2026-12-26.
