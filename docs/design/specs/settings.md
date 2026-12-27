# Settings

Mocks: turn 39, refresh (50), and `14b` for Voice (`voice.md`). Finishes wireframe `1m`. Behaviour: `../../ux-design.md` §4 *Settings*; FR-ED-2, FR-X-6, FR-X-7, FR-X-9; J7. App: `src/settings/SettingsDialog.tsx`. No new colours.

- **The dialog is `14b`'s:** 720×460, 48px header, `Close Settings`, 180px list. The list: `General`, `Writing partners`, `GitHub`, `Notifications`; at its foot `Send feedback…`, which opens a dialog and isn't a section. The current section is `#E4E9EF` / `#3A3D42`, 500, on both platforms, with `aria-current`.
- **Rows:** label 150px, secondary ink; control; one line of help under it at 12px where it is needed.
- **Every change saves at once.** The foot says `Saving settings…`, then `Settings saved`. While saving, controls are at 55%.

| Section | Rows |
|---|---|
| General (`39a`) | `Theme`: Light, Dark, System · `Autosave`: switch, `every`, 1, 2, 5 or 30 seconds; the interval is unavailable when off, with `Press Ctrl+S to save.` · `Reveal markup at cursor`: switch, off by default · **Voice**, unchanged |
| Writing partners (`39b`) | `For this project`: only when two are ready and a project is open · the box of `37b` |
| GitHub (`39b`) | the box of `37b`; connected adds `Disconnect…` |
| Notifications (`39c`) | `When an agent needs you`: on · `When an agent finishes`: off |

- **Loading and failing:** `Loading settings…`; `Emend couldn’t load Settings.`, the reason, `Try again`; `Settings weren’t saved.`, the reason, `Try again`. Theme works in all of them. A failed save leaves the control showing what is really in force.
- **Disconnect (accepted, 50-2):** `Disconnect GitHub?` / `Emend forgets this sign-in on this computer. Reviews you have started stop updating until you connect again. Nothing is deleted.` Focus on `Cancel`.
- **Notifications (accepted, 50-3):** both kinds have a switch. When the system blocks them, a line says which system and links to its settings, and the switches are unavailable.
- **Send feedback (accepted, 50-4):** words, a switch for the version and system shown in full, and `Continue on GitHub ↗`, unavailable while empty. It opens a public page with the words filled in; the person sends it there. Emend adds nothing from any document.
- **Under 560px (`39d.2`):** the list is a row under the header, labels go above their controls, and `Send feedback…` is the last thing in General.
- **Focus** starts on `Close Settings`, except when opened at Voice, and returns to what opened it.
