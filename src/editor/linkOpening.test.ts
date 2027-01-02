// @vitest-environment jsdom
// ABOUTME: Opening a link from the formatted view (FR-ED-1/FR-ED-9/TD-2): which clicks open one,
// ABOUTME: what address they give, the hover tip, and that none of it changes the document.
import { forceParsing } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { getAppStatus } from "../stores/appStatus";
import { linkOpeningExtension, type LinkPlatform } from "./linkOpening";
import { openDocumentLink } from "./openLink";
import { setRevealAtCursorEnabled, structuralMarkdownExtensions } from "./structuralDecorations";
import { rangeOf } from "./testRanges";
import { redlineExtensions, seedTrackedChanges, type ParsedChange } from "./trackedChanges";
import { setDisplayMode, setSourceView, viewModeExtensions, type DisplayMode } from "./viewMode";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
  vi.useRealTimers();
});

function mount(doc: string, { platform = "win" as LinkPlatform, openable = true } = {}) {
  const open = vi.fn<(address: string) => void>();
  const view = new EditorView({
    state: EditorState.create({
      doc,
      selection: { anchor: doc.length },
      extensions: [
        ...viewModeExtensions(),
        ...structuralMarkdownExtensions(),
        ...redlineExtensions(),
        linkOpeningExtension(platform, () => (openable ? open : null)),
      ],
    }),
    parent: document.body,
  });
  views.push(view);
  if (!forceParsing(view, view.state.doc.length, 2_000)) throw new Error("parse did not complete");
  view.dispatch({ effects: setRevealAtCursorEnabled.of(false) });
  return { view, open };
}

const links = (view: EditorView) =>
  Array.from(view.contentDOM.querySelectorAll<HTMLElement>(".cm-link, .cm-linkImage"));

function press(element: Element, init: MouseEventInit) {
  const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true, button: 0, ...init });
  element.dispatchEvent(down);
  element.dispatchEvent(new MouseEvent("mouseup", { bubbles: true, cancelable: true, ...init }));
  element.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, button: 0, ...init }));
  return down;
}

/** Modified-clicks the first link shown, and gives the address that was asked for. */
function opened(doc: string): string[] {
  const { view, open } = mount(doc);
  const [first] = links(view);
  if (first) press(first, { ctrlKey: true });
  return open.mock.calls.map(([address]) => address);
}

const END = "\n\nEnd.";

describe("editor/linkOpening — which clicks open a link (#492)", () => {
  it("a plain click on a link places the cursor and opens nothing", () => {
    const { view, open } = mount(`[abc](b.md)${END}`);
    // jsdom has no layout, so the position under the pointer is given to the editor.
    vi.spyOn(view, "posAtCoords").mockReturnValue(2);
    vi.spyOn(view, "posAndSideAtCoords").mockReturnValue({ pos: 2, assoc: 1 });
    press(links(view)[0], { detail: 1 });
    expect(view.state.selection.main.head).toBe(2);
    expect(open).not.toHaveBeenCalled();
  });

  it("Ctrl+click on Windows and Cmd+click on macOS open a link", () => {
    for (const [platform, own, other] of [
      ["win", { ctrlKey: true }, { metaKey: true }],
      ["mac", { metaKey: true }, { ctrlKey: true }],
    ] as const) {
      const { view, open } = mount(`[a](b.md)${END}`, { platform });
      for (const init of [other, { ...own, button: 2 }]) press(links(view)[0], init);
      expect(open).not.toHaveBeenCalled();

      view.dispatch({ selection: { anchor: view.state.doc.length } });
      const down = press(links(view)[0], own);
      expect(open).toHaveBeenCalledExactlyOnceWith("b.md");
      // Taken from the editor, so neither the cursor nor the focus moves.
      expect(down.defaultPrevented).toBe(true);
      expect(view.state.selection.main.head).toBe(view.state.doc.length);
    }
  });

  it("a refused link leaves the document, cursor and focus as they were", async () => {
    const doc = `[a](mailto:b@c.example)${END}`;
    const { view, open } = mount(doc);
    open.mockImplementation((address) => {
      void openDocumentLink({
        root: "/p", documentPath: null, address, openDocument: vi.fn(), isCurrent: () => true,
      });
    });
    const elsewhere = document.body.appendChild(document.createElement("input"));
    elsewhere.focus();

    press(links(view)[0], { ctrlKey: true });

    expect(getAppStatus()?.authorMessage).toBe("Emend opens only web links and documents in this project.");
    expect(view.state.doc.toString()).toBe(doc);
    expect(view.state.selection.main.head).toBe(doc.length);
    expect(document.activeElement).toBe(elsewhere);
    elsewhere.remove();
  });

  it("leaves every click alone where nothing can open a link", () => {
    const { view, open } = mount(`[a](b.md)${END}`, { openable: false });
    press(links(view)[0], { ctrlKey: true });
    expect(open).not.toHaveBeenCalled();
  });

  it("a modified click opens a link in all four display modes and changes no character", () => {
    const doc = `[a](b.md) <https://c.example> [d][e]\n\n[e]: f.md${END}`;
    for (const mode of ["All", "Simple", "None", "Original"] as DisplayMode[]) {
      const { view, open } = mount(doc);
      view.dispatch({ effects: setDisplayMode.of(mode) });
      for (const link of links(view).slice(0, 3)) press(link, { ctrlKey: true });
      expect(open.mock.calls).toEqual([["b.md"], ["https://c.example"], ["f.md"]]);
      expect(view.state.doc.toString()).toBe(doc);
    }
  });

  it("shows no link to open in the Markdown view", () => {
    const { view } = mount(`[a](b.md)${END}`);
    view.dispatch({ effects: setSourceView.of(true) });
    expect(links(view)).toEqual([]);
  });
});

describe("editor/linkOpening — the address a link gives (#492)", () => {
  const WRITTEN_FORMS = [
    ['[a](b.md "Title")', "b.md"],
    ["[a](<my notes.md>)", "my notes.md"],
    ["[a](b\\_c.md?x&amp;y)", "b_c.md?x&y"],
    ["[**bold** a](b.md)", "b.md"],
    ["[see http://x.example](b.md)", "b.md"],
    ["[a](#heading)", "#heading"],
    ["[a](mailto:a@b.example)", "mailto:a@b.example"],
    ["[a][Ref]\n\n[ref]: r.md 'T'\n[ref]: second.md", "r.md"],
    ["[ref][]\n\n> [ref]: <q r.md>", "q r.md"],
    ["[ref]\n\n[ref]: s.md", "s.md"],
    ["<https://a.example/x>", "https://a.example/x"],
    ["<mailto:a@b.example>", "mailto:a@b.example"],
    ["<a@b.example>", "mailto:a@b.example"],
    ["see https://b.example/y_z.", "https://b.example/y_z"],
    ["see www.c.example", "http://www.c.example"],
    ["[![i](i.png)](to.md)", "to.md"],
  ];

  it("reads the address of every written form of a link", () => {
    for (const [source, address] of WRITTEN_FORMS) {
      expect({ source, opened: opened(`${source}${END}`) }).toEqual({ source, opened: [address] });
    }
  });

  it("offers nothing for text that is no link", () => {
    expect(opened(`![i](i.png) [TODO] \`http://x.example\`${END}`)).toEqual([]);
  });

  /** A substitution of the first `{~~before~>after~~}`, as the backend would report it. */
  function substitution(doc: string, before: string, after: string): ParsedChange {
    const full = rangeOf(doc, `{~~${before}~>${after}~~}`);
    return {
      id: "c1",
      recorded: false,
      group: null,
      full,
      kind: "substitution",
      old: { from: full.from + 3, to: full.from + 3 + before.length },
      new: { from: full.to - 3 - after.length, to: full.to - 3 },
    };
  }

  it("reads a tracked address as each display mode resolves it", () => {
    const doc = `[guide]({~~old.md~>new.md~~})${END}`;
    for (const [mode, address] of [
      ["All", "new.md"],
      ["Simple", "new.md"],
      ["None", "new.md"],
      ["Original", "old.md"],
    ] as [DisplayMode, string][]) {
      const { view, open } = mount(doc);
      view.dispatch({
        effects: [
          seedTrackedChanges.of({ changes: [substitution(doc, "old.md", "new.md")] }),
          setDisplayMode.of(mode),
        ],
      });
      press(links(view)[0], { ctrlKey: true });
      expect(open).toHaveBeenCalledExactlyOnceWith(address);
    }
  });
});

describe("editor/linkOpening — the tip and the held modifier (`17f`, #492)", () => {
  const hover = (element: Element) =>
    element.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
  const leave = (element: Element) =>
    element.dispatchEvent(new MouseEvent("mouseout", { bubbles: true, relatedTarget: document.body }));
  const tip = (view: EditorView) => view.dom.querySelector('[role="tooltip"]');

  it("shows the tip after 500ms with the words for the system and the link's address", () => {
    vi.useFakeTimers();
    for (const [platform, words] of [
      ["win", "Ctrl+click to open"],
      ["mac", "⌘-click to open"],
    ] as const) {
      const { view } = mount(`[a](notes/b.md)${END}`, { platform });
      hover(links(view)[0]);
      vi.advanceTimersByTime(499);
      expect(tip(view)).toBeNull();
      vi.advanceTimersByTime(1);
      expect(Array.from(tip(view)!.children, (line) => line.textContent)).toEqual([words, "notes/b.md"]);
      leave(links(view)[0]);
      expect(tip(view)).toBeNull();
    }
  });

  it("shows no tip once the pointer has left, or where nothing can open the link", () => {
    vi.useFakeTimers();
    const left = mount(`[a](b.md)${END}`);
    hover(links(left.view)[0]);
    vi.advanceTimersByTime(300);
    leave(links(left.view)[0]);
    const reviewer = mount(`[a](b.md)${END}`, { openable: false });
    hover(links(reviewer.view)[0]);
    vi.advanceTimersByTime(1_000);
    expect([tip(left.view), tip(reviewer.view)]).toEqual([null, null]);
  });

  it("marks the editor while the system's modifier is held", () => {
    for (const [platform, key, init] of [
      ["win", "Control", { ctrlKey: true }],
      ["mac", "Meta", { metaKey: true }],
    ] as const) {
      const { view } = mount(`[a](b.md)${END}`, { platform });
      const held = () => view.dom.classList.contains("cm-linkModifierHeld");
      window.dispatchEvent(new KeyboardEvent("keydown", { key, ...init }));
      expect(held()).toBe(true);
      window.dispatchEvent(new KeyboardEvent("keyup", { key }));
      expect(held()).toBe(false);
      window.dispatchEvent(new KeyboardEvent("keydown", { key, ...init }));
      window.dispatchEvent(new Event("blur"));
      expect(held()).toBe(false);
    }
  });
});
