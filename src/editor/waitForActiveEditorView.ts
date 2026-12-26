// ABOUTME: Test support — waits until the on-screen document's CM6 view has mounted. A document mounts
// ABOUTME: only after its read and the settings read settle, so a rendered shell or tab is no proof.
import { EditorView } from "@codemirror/view";
import { waitFor } from "@testing-library/react";

/** The view in the visible tab pane, or in a standalone shell. Hidden tabs keep theirs mounted. */
export function waitForActiveEditorView(): Promise<EditorView> {
  return waitFor(() => {
    const active = [...document.querySelectorAll<HTMLElement>(".cm-editor")].find(
      (editor) => editor.closest<HTMLElement>(".tabbed-editor__pane")?.style.display !== "none",
    );
    const view = active && EditorView.findFromDOM(active);
    if (!view) throw new Error("The active editor view has not mounted");
    return view;
  });
}
