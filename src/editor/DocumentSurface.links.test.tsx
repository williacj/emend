// @vitest-environment jsdom
// ABOUTME: The document surface's side of opening a link (#492): it names the document a relative
// ABOUTME: address starts from, and opens nothing where no opener is provided (reviewer mode).
import { act, render } from "@testing-library/react";
import { createRef } from "react";
import { describe, expect, it, vi } from "vitest";
import { DocumentSurface, type DocumentSurfaceHandle } from "./DocumentSurface";
import { LinkOpenerContext, type LinkOpener } from "./linkOpening";

vi.mock("./ipc", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./ipc")>()),
  parseChanges: () => Promise.resolve([]),
}));

/** Mounts a surface over one link and Ctrl+clicks it. */
function clickLink(opener: LinkOpener | null, documentPath?: string) {
  const ref = createRef<DocumentSurfaceHandle>();
  const surface = <DocumentSurface ref={ref} platform="win" documentPath={documentPath} />;
  const mounted = render(<LinkOpenerContext.Provider value={opener}>{surface}</LinkOpenerContext.Provider>);
  act(() => {
    ref.current!.mount({ content: "[a](b.md)\n\nEnd.", parseDocument: null, parseGeneration: null });
  });
  const link = mounted.container.querySelector(".cm-link")!;
  act(() => {
    for (const type of ["mousedown", "click"]) {
      link.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, ctrlKey: true }));
    }
  });
  mounted.unmount();
}

describe("editor/DocumentSurface — links (#492)", () => {
  it("names the linking document, and no document while it is untitled", () => {
    const opener = vi.fn<LinkOpener>();
    clickLink(opener, "notes/outline.md");
    clickLink(opener);
    expect(opener.mock.calls).toEqual([["notes/outline.md", "b.md"], [null, "b.md"]]);
  });

  it("opens nothing where no opener is provided", () => {
    const open = vi.spyOn(window, "open").mockImplementation(() => null);
    clickLink(null, "outline.md");
    expect(open).not.toHaveBeenCalled();
    open.mockRestore();
  });
});
