// @vitest-environment jsdom
// ABOUTME: Tables in the formatted view (FR-ED-1/FR-ED-4, `17d`): drawn while the cursor is outside,
// ABOUTME: pipe text while it is in, with tracked changes, alignment and an unchanged document (P1).
import { forceParsing } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { commentHighlightExtensions, placeCommentAnchor, setSelectedCommentThread } from "./commentHighlights";
import { setRevealAtCursorEnabled, structuralMarkdownExtensions } from "./structuralDecorations";
import { tableClickHandler, tableExtensions } from "./tables";
import { decideChange, type ParsedChange, redlineExtensions, seedTrackedChanges } from "./trackedChanges";
import { type DisplayMode, setDisplayMode, setSourceView, viewModeExtensions } from "./viewMode";

const TABLE = [
  "| Section | Words | Status |",
  "|:--------|------:|:------:|",
  "| **Opening** | 640 | [Drafted](draft.md) |",
  "| A \\| B | 1,120 |  |",
].join("\n");
const DOC = `Before.\n\n${TABLE}\n\nAfter.\n`;

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
  document.body.replaceChildren();
});

function mount(doc: string): EditorView {
  const view = new EditorView({
    state: EditorState.create({
      doc,
      extensions: [
        ...viewModeExtensions(),
        ...structuralMarkdownExtensions(),
        ...redlineExtensions(),
        ...tableExtensions(),
      ],
    }),
    parent: document.body,
  });
  views.push(view);
  forceParsing(view, view.state.doc.length, 2_000);
  return view;
}

const moveTo = (view: EditorView, text: string) =>
  view.dispatch({ selection: { anchor: view.state.doc.toString().indexOf(text) } });
const drawn = (view: EditorView) => view.dom.querySelector<HTMLTableElement>("table.cm-table");
const pipeLines = (view: EditorView) =>
  [...view.dom.querySelectorAll(".cm-line.cm-tableSource")].map((line) => line.textContent);
const caption = (view: EditorView) => view.dom.querySelector(".cm-tableCaption")?.textContent;
const rows = (view: EditorView) =>
  [...drawn(view)!.rows].map((row) => [...row.cells].map((cell) => cell.textContent));
const mode = (view: EditorView, displayMode: DisplayMode) =>
  view.dispatch({ effects: setDisplayMode.of(displayMode) });

/** Finds the CriticMarkup of `doc` as the backend would report it, for plain, unnested markers. */
function changesIn(doc: string): ParsedChange[] {
  return [...doc.matchAll(/\{\+\+([\s\S]*?)\+\+\}|\{--([\s\S]*?)--\}|\{~~([\s\S]*?)~>([\s\S]*?)~~\}/g)].map(
    (match, index) => {
      const full = { from: match.index, to: match.index + match[0].length };
      const identity = { id: `snap:${index}`, recorded: false, group: null, full };
      const inner = (from: number, text: string) => ({ from, to: from + text.length });
      if (match[1] !== undefined) return { ...identity, kind: "insertion", text: inner(full.from + 3, match[1]) };
      if (match[2] !== undefined) return { ...identity, kind: "deletion", text: inner(full.from + 3, match[2]) };
      const old = inner(full.from + 3, match[3]);
      return { ...identity, kind: "substitution", old, new: inner(old.to + 2, match[4]) };
    },
  );
}

function mountChanged(doc: string): EditorView {
  const view = mount(doc);
  view.dispatch({ effects: seedTrackedChanges.of({ changes: changesIn(doc) }) });
  return view;
}

describe("a table in the formatted view", () => {
  it("draws a table while the cursor is outside it", () => {
    const view = mount(DOC);
    expect(rows(view)).toEqual([
      ["Section", "Words", "Status"],
      ["Opening", "640", "Drafted"],
      ["A | B", "1,120", ""],
    ]);
    expect(pipeLines(view)).toEqual([]);
    expect(view.dom.textContent).not.toContain("|--");
  });

  it("is a table with header cells to assistive technology", () => {
    const table = drawn(mount(DOC))!;
    expect([...table.tHead!.querySelectorAll("th")].map((cell) => cell.getAttribute("scope")))
      .toEqual(["col", "col", "col"]);
    expect(table.tBodies[0].querySelectorAll("td")).toHaveLength(6);
    expect(table.closest("[aria-hidden]")).toBeNull();
  });

  it("aligns each column as its Markdown says", () => {
    const view = mount(DOC);
    for (const row of drawn(view)!.rows) {
      expect([...row.cells].map((cell) => cell.style.textAlign)).toEqual(["left", "right", "center"]);
    }
  });

  it("styles emphasis and links in a cell and hides their syntax", () => {
    const table = drawn(mount(DOC))!;
    expect(table.querySelector(".cm-strong")?.textContent).toBe("Opening");
    expect(table.querySelector(".cm-link")?.textContent).toBe("Drafted");
  });

  it("shows the whole table's pipe text while the cursor is in it, with reveal on and off, in All and Simple", () => {
    for (const displayMode of ["All", "Simple"] as const) {
      for (const reveal of [false, true]) {
        const view = mount(DOC);
        mode(view, displayMode);
        view.dispatch({ effects: setRevealAtCursorEnabled.of(reveal) });
        moveTo(view, "640");
        expect(drawn(view)).toBeNull();
        expect(pipeLines(view)).toEqual(TABLE.split("\n"));
        expect(view.dom.querySelector(".cm-tableSource .cm-markupHidden")).toBeNull();
        expect(caption(view)).toBe("Markdown table · shown as text while the cursor is in it");
      }
    }
  });

  it("draws the table again when the cursor leaves it", () => {
    const view = mount(DOC);
    moveTo(view, "640");
    moveTo(view, "After.");
    expect(drawn(view)).not.toBeNull();
    expect(caption(view)).toBeUndefined();
  });

  it("stays drawn wherever the cursor is in None and Original", () => {
    for (const displayMode of ["None", "Original"] as const) {
      const view = mount(DOC);
      mode(view, displayMode);
      moveTo(view, "640");
      expect(drawn(view)).not.toBeNull();
      expect(pipeLines(view)).toEqual([]);
    }
  });

  // Reviewer mode has no document surface yet; what it shares with None and Original is that text
  // cannot be typed.
  it("stays drawn wherever the cursor is in a read-only editor, as a reviewer's is", () => {
    const view = new EditorView({
      state: EditorState.create({
        doc: DOC,
        selection: { anchor: DOC.indexOf("640") },
        extensions: [
          ...structuralMarkdownExtensions(),
          ...redlineExtensions(),
          ...tableExtensions(),
          EditorState.readOnly.of(true),
        ],
      }),
      parent: document.body,
    });
    views.push(view);
    expect(drawn(view)).not.toBeNull();
    expect(pipeLines(view)).toEqual([]);
  });

  it("shows pipe text in the Markdown view", () => {
    const view = mount(DOC);
    view.dispatch({ effects: setSourceView.of(true) });
    expect(drawn(view)).toBeNull();
    expect(caption(view)).toBeUndefined();
    expect(view.contentDOM.textContent).toContain(TABLE.split("\n")[1]);
  });

  it("places the cursor in the table a click lands on", () => {
    const view = mount(DOC);
    moveTo(view, "After.");
    const cell = [...drawn(view)!.querySelectorAll("td")].find((td) => td.textContent === "1,120")!;
    cell.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(view.state.selection.main.head).toBe(DOC.indexOf("1,120") + "1,120".length);
    expect(pipeLines(view)).toHaveLength(4);
  });

  it("leaves the cursor alone on a click where text cannot be typed", () => {
    const view = mount(DOC);
    mode(view, "Original");
    drawn(view)!.querySelector("td")!
      .dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(view.state.selection.main.head).toBe(0);
    expect(drawn(view)).not.toBeNull();
  });

  it("changes no character of the document by drawing it or moving through it", () => {
    const view = mount(DOC);
    for (const at of ["640", "After.", "| Section", "Before."]) moveTo(view, at);
    expect(view.state.sliceDoc()).toBe(DOC);
  });

  it("draws a table that sits in a list item or a quote", () => {
    const view = mount("x\n\n- | a |\n  |---|\n  | 1 |\n\n> | b |\n> |---|\n> | 2 |\n");
    const tables = [...view.dom.querySelectorAll<HTMLElement>(".cm-tableBlock")];
    expect(tables.map((block) => block.querySelector("table")!.textContent)).toEqual(["a1", "b2"]);
    expect(tables[0].querySelector(".cm-tableMarker")?.textContent).toBe("•");
    expect(tables[1].dataset.quoteDepth).toBe("1");
  });
});

describe("a comment on a table's text", () => {
  it("keeps its mark in the drawn table, and a click on it selects the thread", () => {
    const selected: (string | undefined)[] = [];
    const view = new EditorView({
      state: EditorState.create({
        doc: DOC,
        extensions: [
          ...structuralMarkdownExtensions(),
          ...redlineExtensions(),
          ...tableExtensions(),
          ...commentHighlightExtensions(() => {}),
          tableClickHandler.of(({ threadId }) => selected.push(threadId)),
        ],
      }),
      parent: document.body,
    });
    views.push(view);
    const from = DOC.indexOf("120");
    view.dispatch({ effects: placeCommentAnchor.of({ threadId: "t1", state: "open", from, to: from + 3 }) });

    const mark = drawn(view)!.querySelector<HTMLElement>("[data-comment-thread='t1']")!;
    expect(mark.textContent).toBe("120");
    expect(mark.className).toContain("cm-commentHighlight-open");

    // Selecting and clearing changes the fill in place, so a scrolled table stays where it was.
    const table = drawn(view);
    view.dispatch({ effects: setSelectedCommentThread.of("t1") });
    expect(mark.className).toBe("cm-commentHighlight cm-commentHighlight-open cm-commentHighlight-selected");
    view.dispatch({ effects: setSelectedCommentThread.of(null) });
    expect(mark.className).toBe("cm-commentHighlight cm-commentHighlight-open");
    expect(drawn(view)).toBe(table);

    mark.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(selected).toEqual(["t1"]);
    expect(mark.className).toContain("cm-commentHighlight-selected");
  });

  it("draws an already selected thread's mark as selected", () => {
    const view = new EditorView({
      state: EditorState.create({
        doc: DOC,
        extensions: [...structuralMarkdownExtensions(), ...tableExtensions(), ...commentHighlightExtensions()],
      }),
      parent: document.body,
    });
    views.push(view);
    const from = DOC.indexOf("120");
    view.dispatch({ effects: setSelectedCommentThread.of("t1") });
    view.dispatch({ effects: placeCommentAnchor.of({ threadId: "t1", state: "resolved", from, to: from + 3 }) });

    expect(drawn(view)!.querySelector("[data-comment-thread='t1']")!.className)
      .toBe("cm-commentHighlight cm-commentHighlight-resolved cm-commentHighlight-selected");
  });
});

describe("tracked changes in a drawn table", () => {
  const HEAD = "x\n\n| a | b |\n|---|---|\n";
  const marked = (view: EditorView, selector: string) =>
    [...drawn(view)!.querySelectorAll(selector)].map((element) => element.textContent);

  it("marks an insertion and a deletion inside a cell as each display mode does", () => {
    const view = mountChanged(`${HEAD}| one {++two++} | three{-- four--} |\n`);
    expect(marked(view, "ins.cm-redlineInsert")).toEqual(["two"]);
    expect(marked(view, "del.cm-redlineDelete")).toEqual([" four"]);
    mode(view, "Simple");
    expect(rows(view)[1]).toEqual(["one two", "three"]);
    expect(marked(view, "ins, del")).toEqual([]);
    mode(view, "Original");
    expect(rows(view)[1]).toEqual(["one", "three four"]);
  });

  it("marks each cell of an inserted row as inserted, wherever the marker starts", () => {
    for (const body of [
      "| 1 | 2 |\n{++| 3 | 4 |\n++}| 5 | 6 |\n",
      "| 1 | 2 |{++\n| 3 | 4 |++}\n| 5 | 6 |\n",
    ]) {
      const view = mountChanged(HEAD + body);
      const inserted = drawn(view)!.tBodies[0].rows[1];
      expect([...inserted.cells].map((cell) => cell.className)).toEqual([
        "cm-tableCell-inserted",
        "cm-tableCell-inserted",
      ]);
      expect(marked(view, "ins")).toEqual(["3", "4"]);
      expect(rows(view)).toEqual([["a", "b"], ["1", "2"], ["3", "4"], ["5", "6"]]);
      mode(view, "Original");
      expect(rows(view)).toEqual([["a", "b"], ["1", "2"], ["5", "6"]]);
    }
  });

  it("marks each cell of a deleted row as deleted, and drops the row in Simple", () => {
    const view = mountChanged(`${HEAD}| 1 | 2 |\n{--| 3 |   |\n--}| 5 | 6 |\n`);
    const deleted = drawn(view)!.tBodies[0].rows[1];
    expect([...deleted.cells].map((cell) => cell.className)).toEqual([
      "cm-tableCell-deleted",
      "cm-tableCell-deleted",
    ]);
    mode(view, "Simple");
    expect(rows(view)).toEqual([["a", "b"], ["1", "2"], ["5", "6"]]);
  });

  it("draws a replaced row as a deleted row and an inserted one", () => {
    const view = mountChanged(`${HEAD}{~~| 1 | 2 |~>| 3 | 4 |~~}\n`);
    expect(rows(view)).toEqual([["a", "b"], ["1", "2"], ["3", "4"]]);
    expect([...drawn(view)!.tBodies[0].rows].map((row) => row.cells[0].className)).toEqual([
      "cm-tableCell-deleted",
      "cm-tableCell-inserted",
    ]);
  });

  it("draws a wholly inserted table", () => {
    const view = mountChanged("x\n\n{++| a |\n|---|\n| 1 |++}\n\ny\n");
    expect(rows(view)).toEqual([["a"], ["1"]]);
    expect(marked(view, "ins")).toEqual(["a", "1"]);
  });

  it("accepts a change inside a table from its pipe text", () => {
    const view = mountChanged(`${HEAD}| {++new++} | 2 |\n`);
    moveTo(view, "new");
    expect(pipeLines(view)).toHaveLength(3);
    expect(view.dom.querySelector(".cm-tableSource .cm-redlineInsert")?.textContent).toBe("new");
    expect(decideChange(view, "snap:0", "accept")).toBe(true);
    expect(view.state.sliceDoc()).toBe(`${HEAD}| new | 2 |\n`);
    moveTo(view, "x");
    expect(rows(view)[1]).toEqual(["new", "2"]);
    expect(marked(view, "ins")).toEqual([]);
  });

  it("marks a whole-row insertion in the pipe text with the insertion mark, not a paragraph rule", () => {
    const view = mountChanged(`${HEAD}{++| 3 | 4 |++}\n`);
    moveTo(view, "3");
    expect(view.dom.querySelector(".cm-redlineParagraph")).toBeNull();
    expect(view.dom.querySelector(".cm-tableSource .cm-redlineInsert")?.textContent).toBe("| 3 | 4 |");
  });
});
