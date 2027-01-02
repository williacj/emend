// @vitest-environment jsdom
// ABOUTME: Task boxes in the formatted view (FR-ED-1/FR-ED-4, ux-design §2, `17c`): what is drawn,
// ABOUTME: what a tick edits and leaves alone, its one-step undo, and where it cannot be ticked.
import { history, undo } from "@codemirror/commands";
import { forceParsing } from "@codemirror/language";
import { EditorState, Prec } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { createDocumentState, serializeDocumentState } from "./document";
import { setRevealAtCursorEnabled, structuralMarkdownExtensions } from "./structuralDecorations";
import { rangeOf } from "./testRanges";
import { redlineExtensions, seedTrackedChanges, type ParsedChange } from "./trackedChanges";
import { setDisplayMode, setSourceView, viewModeExtensions, type DisplayMode } from "./viewMode";

const views: EditorView[] = [];

afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
  document.body.innerHTML = "";
});

function mount(content: string, extra: Parameters<typeof createDocumentState>[1] = []): EditorView {
  const view = new EditorView({
    state: createDocumentState(content, [
      history(),
      ...viewModeExtensions(),
      ...structuralMarkdownExtensions(),
      ...redlineExtensions(),
      ...extra,
    ]),
    parent: document.body,
  });
  views.push(view);
  forceParsing(view, view.state.doc.length, 2_000);
  view.dispatch({ selection: { anchor: view.state.doc.length } });
  return view;
}

const boxes = (view: EditorView) =>
  Array.from(view.contentDOM.querySelectorAll<HTMLInputElement>('input[type="checkbox"]'));

const show = (view: EditorView, mode: DisplayMode) =>
  view.dispatch({ effects: setDisplayMode.of(mode) });

const DOC = "- [ ] first\n- [x] second\n\nElsewhere.\n";

describe("task boxes in the formatted view", () => {
  it("draws [ ] as an unticked checkbox and [x] or [X] as a ticked one", () => {
    const view = mount("- [ ] a\n- [x] b\n1. [X] c\n\nElsewhere.\n");
    expect(boxes(view).map((box) => box.checked)).toEqual([false, true, true]);
  });

  it("hides the list marker and draws no bullet or number for a task item", () => {
    const view = mount("- [ ] a\n1. [ ] b\n- plain\n\nElsewhere.\n");
    const markers = Array.from(view.contentDOM.querySelectorAll(".cm-listMarker"), (marker) =>
      marker.getAttribute("data-marker"),
    );
    expect(markers).toEqual(["•"]);
    const first = view.contentDOM.querySelector(".cm-line")!;
    expect(first.querySelector(".cm-markupHidden")!.textContent).toBe("- ");
    expect(first.textContent).toBe("- a");
  });

  it("ticks and unticks by a click, changing only the mark and not the cursor", () => {
    const view = mount(DOC);
    view.dispatch({ selection: { anchor: 8 } });
    boxes(view)[0].click();
    expect(view.state.doc.toString()).toBe("- [x] first\n- [x] second\n\nElsewhere.\n");
    expect(view.state.selection.main).toMatchObject({ anchor: 8, head: 8 });
    expect(boxes(view)[0].checked).toBe(true);
    boxes(view)[1].click();
    expect(view.state.doc.toString()).toBe("- [x] first\n- [ ] second\n\nElsewhere.\n");
  });

  it("keeps a CRLF file's every other byte", () => {
    const source = "---\r\ntitle: a\r\n---\r\n\r\n- [ ] first\r\n- [ ] second\r\n";
    const view = mount(source);
    boxes(view)[1].click();
    expect(serializeDocumentState(view.state)).toBe(source.replace("[ ] second", "[x] second"));
  });

  it("reverses one tick, and nothing else, with one undo", () => {
    const view = mount(DOC);
    const end = view.state.doc.length;
    view.dispatch({ changes: { from: end, insert: "typed" }, userEvent: "input.type" });
    boxes(view)[0].click();
    boxes(view)[0].click();
    boxes(view)[0].click();
    view.dispatch({ changes: { from: 11, insert: "!" }, userEvent: "input.type" });
    undo(view);
    expect(view.state.doc.toString()).toBe(`- [x] first\n- [x] second\n\nElsewhere.\ntyped`);
    undo(view);
    expect(view.state.doc.toString()).toBe(`${DOC}typed`);
    expect(boxes(view)[0].checked).toBe(false);
  });

  it("keeps the focused checkbox's element, and focus, through its own tick", () => {
    const view = mount(DOC);
    const box = boxes(view)[0];
    box.focus();
    box.click();
    expect(boxes(view)[0]).toBe(box);
    expect(document.activeElement).toBe(box);
  });

  it("names each checkbox by its item's text as the formatted view reads it", () => {
    const view = mount(
      "- [ ] read **the** [guide](guide.md) and `code`\n- [x] a long item\n  wrapped onto a second line\n- [ ] \n\nElsewhere.\n",
    );
    expect(boxes(view).map((box) => box.getAttribute("aria-label"))).toEqual([
      "read the guide and code",
      "a long item wrapped onto a second line",
      "Task with no text",
    ]);
  });

  it("renames a checkbox when its item's text changes", () => {
    const view = mount(DOC);
    view.dispatch({ changes: { from: 11, insert: " draft" } });
    expect(boxes(view)[0].getAttribute("aria-label")).toBe("first draft");
  });

  it("can be ticked in Display: All and Display: Simple", () => {
    const view = mount(DOC);
    for (const mode of ["All", "Simple"] as const) {
      show(view, mode);
      expect(boxes(view)[0].disabled).toBe(false);
      const before = boxes(view)[0].checked;
      boxes(view)[0].click();
      expect(boxes(view)[0].checked).toBe(!before);
    }
  });

  it.each(["None", "Original"] as const)(
    "in Display: %s shows its state, ignores clicks and leaves the Tab order",
    (mode) => {
      const view = mount(DOC);
      show(view, mode);
      expect(boxes(view).map((box) => [box.checked, box.disabled])).toEqual([
        [false, true],
        [true, true],
      ]);
      boxes(view)[0].click();
      expect(view.state.doc.toString()).toBe(DOC);
    },
  );

  it("explains a box that cannot be ticked in Display: Original and nowhere else", () => {
    const view = mount(DOC);
    const tips = () =>
      Array.from(view.contentDOM.querySelectorAll('[role="tooltip"]'), (tip) => tip.textContent);
    expect(tips()).toEqual([]);
    show(view, "Original");
    expect(tips()).toEqual(Array(2).fill("Ticks can't be changed in Display: Original"));
    const box = boxes(view)[0];
    const tip = view.contentDOM.querySelector('[role="tooltip"]')!;
    expect(box.getAttribute("aria-describedby")).toBe(tip.id);
    show(view, "None");
    expect(tips()).toEqual([]);
    expect(boxes(view)[0].hasAttribute("aria-describedby")).toBe(false);
  });

  // The reviewer's window (J6) draws no document yet. It is a read-only one, which is all that
  // decides whether a box can be ticked.
  it("in a read-only document, as a reviewer's is, shows its state with no explanation", () => {
    const view = mount(DOC, [
      Prec.highest(EditorState.readOnly.of(true)),
      Prec.highest(EditorView.editable.of(false)),
    ]);
    expect(boxes(view).map((box) => [box.checked, box.disabled])).toEqual([
      [false, true],
      [true, true],
    ]);
    boxes(view)[0].click();
    expect(view.state.doc.toString()).toBe(DOC);
    expect(view.contentDOM.querySelector('[role="tooltip"]')).toBeNull();
  });

  it("shows the Markdown at the cursor when Reveal markup at cursor is on, in Display: All only", () => {
    const view = mount(DOC);
    view.dispatch({ selection: { anchor: 8 }, effects: setRevealAtCursorEnabled.of(true) });
    expect(boxes(view)).toHaveLength(1);
    expect(view.contentDOM.querySelector(".cm-line")!.textContent).toBe("- [ ] first");
    show(view, "Simple");
    expect(boxes(view)).toHaveLength(2);
  });

  it("draws no checkbox in the Markdown view", () => {
    const view = mount(DOC);
    view.dispatch({ effects: setSourceView.of(true) });
    expect(boxes(view)).toEqual([]);
    expect(view.contentDOM.querySelector(".cm-line")!.textContent).toBe("- [ ] first");
  });

  it("leaves a plain list item, and brackets that are not a task mark, as they were", () => {
    const view = mount("- [y] a\n- [ ]b\n[ ] c\n- `[ ]` d\n\nElsewhere.\n");
    expect(boxes(view)).toEqual([]);
  });

  it("moves focus from box to box by Tab and Shift+Tab, and lets Tab leave after the last", () => {
    const view = mount(DOC);
    const tab = (shiftKey = false) => {
      const event = new KeyboardEvent("keydown", { key: "Tab", shiftKey, bubbles: true, cancelable: true });
      document.activeElement!.dispatchEvent(event);
      return event.defaultPrevented;
    };
    const [first, second] = boxes(view);
    first.focus();
    expect(tab()).toBe(true);
    expect(document.activeElement).toBe(second);
    expect(tab()).toBe(false);
    expect(tab(true)).toBe(true);
    expect(document.activeElement).toBe(first);
    expect(tab(true)).toBe(false);
  });

  it("does not let the cursor stop between the list marker and the checkbox", () => {
    const view = mount(DOC);
    const stops: number[] = [];
    let range = view.state.selection.main;
    view.dispatch({ selection: { anchor: 0 } });
    range = view.state.selection.main;
    for (let step = 0; step < 2; step++) {
      range = view.moveByChar(range, true);
      stops.push(range.head);
    }
    expect(stops).toEqual([6, 7]);
  });

  it("moves a selection that would fall inside a task mark to the item's text", () => {
    const view = mount(DOC);
    view.dispatch({ selection: { anchor: 2 }, userEvent: "select" });
    expect(view.state.selection.main.head).toBe(6);
    view.dispatch({ selection: { anchor: 0 }, userEvent: "select" });
    expect(view.state.selection.main.head).toBe(0);
    view.dispatch({ effects: setSourceView.of(true) });
    view.dispatch({ selection: { anchor: 2 }, userEvent: "select" });
    expect(view.state.selection.main.head).toBe(2);
  });

  it("names and draws boxes from what a tracked change lets the display mode read", () => {
    const doc = "- [ ] keep {--old--}{++new++}\n\n{--\n- [ ] gone\n--}\n\nElsewhere.\n";
    const view = mount(doc);
    const change = (kind: "insertion" | "deletion", inner: string): ParsedChange => {
      const marker = kind === "insertion" ? `{++${inner}++}` : `{--${inner}--}`;
      const full = rangeOf(doc, marker);
      return { id: inner, recorded: false, group: null, full, kind, text: { from: full.from + 3, to: full.to - 3 } };
    };
    view.dispatch({
      effects: seedTrackedChanges.of({
        changes: [change("deletion", "old"), change("insertion", "new"), change("deletion", "\n- [ ] gone\n")],
      }),
    });
    const names = () => boxes(view).map((box) => box.getAttribute("aria-label"));
    expect(names()).toEqual(["keep oldnew", "gone"]);
    show(view, "Simple");
    expect(names()).toEqual(["keep new"]);
    show(view, "Original");
    expect(names()).toEqual(["keep old", "gone"]);
  });
});
