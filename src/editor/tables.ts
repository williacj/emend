// ABOUTME: Draws tables in the formatted view (FR-ED-1/FR-ED-4, TD-2; `17d`): a drawn table while the
// ABOUTME: cursor is outside it, its pipe text while the cursor is in it. Decorations only (P1).
import { syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  type EditorState,
  type Extension,
  Facet,
  Prec,
  type Range,
  StateField,
  type Transaction,
} from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, keymap, WidgetType } from "@codemirror/view";
import { commentAnchors, highlightClass, selectCommentThread, selectedCommentThread } from "./commentHighlights";
import { tableSpans, tableTextSpans } from "./structuralDecorations";
import { readTables, type TableCellModel, type TableModel, type TableRowModel } from "./tableModel";
import { trackedChangesField } from "./trackedChanges";
import { decorationsEnabled, viewModeChanged } from "./viewMode";

/** Told of a click that put the cursor into a table, and of the comment thread under it. */
export interface TableClick {
  position?: number;
  threadId?: string;
}

export const tableClickHandler = Facet.define<(click: TableClick) => void>();

const CAPTION = "Markdown table · shown as text while the cursor is in it";

/** A comment thread's mark over a stretch of a table, counted from the table's start. */
interface CellHighlight {
  from: number;
  to: number;
  className: string;
  threadId: string;
  selected: boolean;
}

/** The document offset under a click within `run`, as far as the browser can tell. */
function offsetInRun(event: MouseEvent, run: HTMLElement): number {
  const document = run.ownerDocument as Document & {
    caretPositionFromPoint?: (x: number, y: number) => { offsetNode: Node; offset: number } | null;
  };
  const position = document.caretPositionFromPoint?.(event.clientX, event.clientY);
  if (position && position.offsetNode === run.firstChild) return position.offset;
  const range = document.caretRangeFromPoint?.(event.clientX, event.clientY);
  return range && range.startContainer === run.firstChild ? range.startOffset : 0;
}

/** What each drawn table's DOM shows, apart from which thread is selected. */
const drawnKeys = new WeakMap<HTMLElement, string>();

class TableWidget extends WidgetType {
  private readonly key: string;
  private readonly selection: string;

  constructor(
    readonly table: TableModel,
    readonly highlights: readonly CellHighlight[],
  ) {
    super();
    const { from: _from, to: _to, ...drawn } = table;
    this.key = JSON.stringify([drawn, highlights.map(({ selected: _selected, ...mark }) => mark)]);
    this.selection = JSON.stringify(highlights.map(({ selected }) => selected));
  }

  eq(other: TableWidget): boolean {
    return other.key === this.key && other.selection === this.selection;
  }

  /** A change of selected thread recolours the marks in place, so a scrolled table stays put. */
  updateDOM(dom: HTMLElement): boolean {
    if (drawnKeys.get(dom) !== this.key) return false;
    for (const piece of dom.querySelectorAll<HTMLElement>("[data-comment-thread]")) {
      const at = Number(piece.dataset.at);
      piece.classList.toggle(
        "cm-commentHighlight-selected",
        this.highlights.some(({ from, to, selected }) => selected && from <= at && at < to),
      );
    }
    return true;
  }

  toDOM(view: EditorView): HTMLElement {
    const block = document.createElement("div");
    block.className = "cm-tableBlock";
    drawnKeys.set(block, this.key);
    if (this.table.quoteDepth > 0) block.dataset.quoteDepth = String(this.table.quoteDepth);
    if (this.table.marker) {
      const marker = block.appendChild(document.createElement("span"));
      marker.className = "cm-tableMarker";
      marker.textContent = this.table.marker;
    }
    const frame = block.appendChild(document.createElement("div"));
    frame.className = "cm-tableFrame";
    const scroll = frame.appendChild(document.createElement("div"));
    scroll.className = "cm-tableScroll";
    const table = scroll.appendChild(document.createElement("table"));
    table.className = "cm-table";
    this.appendRow(table.createTHead(), this.table.header, "th");
    const body = table.createTBody();
    for (const row of this.table.rows) this.appendRow(body, row, "td");

    // The fade marks a cut edge, so it goes once the table is scrolled to its end.
    const fade = () => {
      frame.classList.toggle("cm-tableFrame-cut", scroll.scrollLeft + scroll.clientWidth < scroll.scrollWidth - 1);
    };
    scroll.addEventListener("scroll", fade, { passive: true });
    if (typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(() => {
        fade();
        view.requestMeasure();
      });
      observer.observe(scroll);
      observer.observe(table);
      observers.set(block, observer);
    }

    block.addEventListener("mousedown", (event) => this.click(event, view, block));
    return block;
  }

  destroy(dom: HTMLElement) {
    observers.get(dom)?.disconnect();
  }

  ignoreEvent(): boolean {
    return true;
  }

  private appendRow(section: HTMLTableSectionElement, row: TableRowModel, tag: "th" | "td") {
    const line = section.appendChild(document.createElement("tr"));
    row.cells.forEach((cell, column) => {
      const element = line.appendChild(document.createElement(tag));
      if (tag === "th") element.setAttribute("scope", "col");
      const align = this.table.align[column];
      if (align) element.style.textAlign = align;
      element.dataset.at = String(cell.at);
      if (row.mark) element.className = `cm-tableCell-${row.mark}`;
      this.appendRuns(element, cell);
    });
  }

  private appendRuns(element: HTMLElement, cell: TableCellModel) {
    for (const run of cell.runs) {
      // A run is cut where a comment's mark starts or ends.
      const edges = [...new Set([
        run.at,
        run.at + run.text.length,
        ...this.highlights.flatMap(({ from, to }) => [from, to])
          .filter((edge) => edge > run.at && edge < run.at + run.text.length),
      ])].sort((a, b) => a - b);
      for (let index = 0; index + 1 < edges.length; index++) {
        const [from, to] = [edges[index], edges[index + 1]];
        const tag = run.mark === "inserted" ? "ins" : run.mark === "deleted" ? "del" : "span";
        const piece = element.appendChild(document.createElement(tag));
        piece.textContent = run.text.slice(from - run.at, to - run.at);
        piece.dataset.at = String(from);
        const classes = [
          run.mark === "inserted" ? "cm-redlineInsert" : run.mark === "deleted" ? "cm-redlineDelete" : "",
          run.strong ? "cm-strong" : "",
          run.emphasis ? "cm-emphasis" : "",
          run.link ? "cm-link" : "",
        ];
        for (const highlight of this.highlights) {
          if (highlight.from > from || highlight.to < to) continue;
          classes.push(highlight.className);
          if (highlight.selected) classes.push("cm-commentHighlight-selected");
          piece.dataset.commentThread = highlight.threadId;
        }
        piece.className = classes.filter(Boolean).join(" ");
      }
    }
  }

  private click(event: MouseEvent, view: EditorView, block: HTMLElement) {
    if (event.button !== 0) return;
    const target = event.target as HTMLElement;
    const threadId = target.closest<HTMLElement>("[data-comment-thread]")?.dataset.commentThread;
    const handlers = view.state.facet(tableClickHandler);
    if (threadId) selectCommentThread(view, threadId);
    // Where text cannot be typed there is no cursor to place: the table stays drawn.
    const cell = target.closest<HTMLElement>("th, td");
    if (view.state.readOnly || !cell) {
      if (threadId) handlers.forEach((handle) => handle({ threadId }));
      return;
    }
    event.preventDefault();
    const run = target.closest<HTMLElement>("[data-at]:not(th, td)");
    const from = view.posAtDOM(block);
    const position = from + (run
      ? Number(run.dataset.at) + offsetInRun(event, run)
      : Number(cell.dataset.at));
    view.focus();
    view.dispatch({ selection: EditorSelection.cursor(position), userEvent: "select.pointer" });
    handlers.forEach((handle) => handle({ position, threadId }));
  }
}

const observers = new WeakMap<HTMLElement, ResizeObserver>();

class TableCaptionWidget extends WidgetType {
  eq(): boolean {
    return true;
  }

  toDOM(): HTMLElement {
    const caption = document.createElement("div");
    caption.className = "cm-tableCaption";
    caption.textContent = CAPTION;
    return caption;
  }
}

const CAPTION_BELOW = Decoration.widget({ widget: new TableCaptionWidget(), block: true, side: 1 });
const SOURCE_LINE = Decoration.line({ class: "cm-tableSource" });

interface TablesState {
  tables: readonly TableModel[];
  /** The tables shown as their pipe text, by their place in `tables`. */
  asText: readonly number[];
  decorations: DecorationSet;
}

/** The table shows as its pipe text while the cursor is in it, where text can be typed. Display:
 * None, Display: Original and reviewer mode are read-only, so there it stays drawn. */
function tablesAsText(state: EditorState, tables: readonly TableModel[]): number[] {
  if (state.readOnly) return [];
  const { head } = state.selection.main;
  return tables.flatMap((table, index) => (head >= table.from && head <= table.to ? [index] : []));
}

function highlightsIn(state: EditorState, table: TableModel): CellHighlight[] {
  const selected = selectedCommentThread(state);
  return commentAnchors(state)
    .filter((anchor) => anchor.from < table.to && anchor.to > table.from)
    .map((anchor) => ({
      from: anchor.from - table.from,
      to: anchor.to - table.from,
      className: highlightClass(anchor.state, false),
      threadId: anchor.threadId,
      selected: anchor.threadId === selected,
    }));
}

function decorate(state: EditorState, tables: readonly TableModel[], asText: readonly number[]): TablesState {
  const ranges: Range<Decoration>[] = [];
  tables.forEach((table, index) => {
    if (!asText.includes(index)) {
      const widget = new TableWidget(table, highlightsIn(state, table));
      ranges.push(Decoration.replace({ widget, block: true }).range(table.from, table.to));
      return;
    }
    for (let pos = table.from; pos <= table.to;) {
      const line = state.doc.lineAt(pos);
      ranges.push(SOURCE_LINE.range(line.from));
      pos = line.to + 1;
    }
    ranges.push(CAPTION_BELOW.range(table.to));
  });
  return { tables, asText, decorations: Decoration.set(ranges, true) };
}

function build(state: EditorState): TablesState {
  if (!decorationsEnabled(state)) return { tables: [], asText: [], decorations: Decoration.none };
  const tables = readTables(state);
  return decorate(state, tables, tablesAsText(state, tables));
}

function contentChanged(tr: Transaction): boolean {
  return (
    tr.docChanged
    || viewModeChanged(tr)
    || syntaxTree(tr.startState) !== syntaxTree(tr.state)
    || tr.startState.field(trackedChangesField, false) !== tr.state.field(trackedChangesField, false)
  );
}

const tablesField = StateField.define<TablesState>({
  create: build,
  update(value, tr) {
    if (contentChanged(tr)) return build(tr.state);
    const asText = tablesAsText(tr.state, value.tables);
    const moved = asText.length !== value.asText.length || asText.some((index, at) => value.asText[at] !== index);
    const commented = commentAnchors(tr.startState) !== commentAnchors(tr.state)
      || selectedCommentThread(tr.startState) !== selectedCommentThread(tr.state);
    return moved || commented ? decorate(tr.state, value.tables, asText) : value;
  },
  provide: (field) => [
    EditorView.decorations.from(field, (value) => value.decorations),
    tableSpans.from(field, (value) => value.tables),
    tableTextSpans.from(field, (value) => value.asText.map((index) => value.tables[index])),
  ],
});

/** Vertical cursor motion passes over a drawn block, so a step that would pass a table goes into its
 * nearest line instead. */
function enterTable(view: EditorView, forward: boolean, extend: boolean): boolean {
  const value = view.state.field(tablesField);
  if (view.state.readOnly || value.tables.length === 0) return false;
  const range = view.state.selection.main;
  const line = view.state.doc.lineAt(range.head);
  const next = view.moveVertically(range, forward);
  const table = forward
    ? value.tables.find(({ from }) => from > line.to && next.head >= from)
    : [...value.tables].reverse().find(({ to }) => to < line.from && next.head <= to);
  if (!table) return false;
  const target = view.state.doc.lineAt(forward ? table.from : table.to);
  const head = Math.min(target.from + (range.head - line.from), target.to);
  view.dispatch({
    selection: extend ? EditorSelection.range(range.anchor, head) : EditorSelection.cursor(head),
    scrollIntoView: true,
    userEvent: "select",
  });
  return true;
}

const tableKeymap = Prec.high(
  keymap.of([
    { key: "ArrowDown", run: (view) => enterTable(view, true, false), shift: (view) => enterTable(view, true, true) },
    { key: "ArrowUp", run: (view) => enterTable(view, false, false), shift: (view) => enterTable(view, false, true) },
  ]),
);

const tableTheme = EditorView.baseTheme({
  // The block takes the column's width whatever the table holds, so a wide table scrolls inside it.
  ".cm-tableBlock": {
    display: "flex",
    gap: "6px",
    padding: "4px 0 10px",
    contain: "inline-size",
    cursor: "text",
  },
  ".cm-tableBlock[data-quote-depth]": { borderLeft: "3px solid #a0a0a0", paddingLeft: "0.6em" },
  ".cm-tableFrame": { position: "relative", flex: "1", minWidth: "0" },
  ".cm-tableFrame-cut::after": {
    content: '""',
    position: "absolute",
    top: "0",
    right: "0",
    bottom: "12px",
    width: "36px",
    background: "linear-gradient(90deg, transparent, var(--color-editor-canvas-bg))",
    pointerEvents: "none",
  },
  ".cm-tableScroll": { overflowX: "auto" },
  ".cm-tableScroll::-webkit-scrollbar": { height: "5px" },
  ".cm-tableScroll::-webkit-scrollbar-track": { background: "var(--color-border)", borderRadius: "3px" },
  ".cm-tableScroll::-webkit-scrollbar-thumb": { background: "var(--color-muted)", borderRadius: "3px" },
  ".cm-table": { borderCollapse: "collapse", minWidth: "100%" },
  ".cm-table th, .cm-table td": {
    border: "1px solid var(--color-table-grid)",
    padding: "7px 12px",
    textAlign: "left",
    verticalAlign: "top",
    whiteSpace: "nowrap",
  },
  ".cm-table th": {
    font: '600 13.5px/1.4 "IBM Plex Sans", sans-serif',
    color: "var(--color-fg)",
    backgroundColor: "var(--color-table-header-bg)",
  },
  ".cm-table td": {
    font: '400 14.5px/1.5 "Source Serif 4", Georgia, serif',
    color: "var(--color-table-fg)",
  },
  ".cm-table ins": { textDecoration: "none" },
  ".cm-table .cm-tableCell-inserted": { backgroundColor: "var(--color-redline-insert-bg)" },
  ".cm-table .cm-tableCell-deleted": { textDecoration: "line-through" },
  ".cm-line.cm-tableSource": {
    font: '400 13px/1.7 "IBM Plex Mono", ui-monospace, monospace',
    color: "var(--color-table-fg)",
    backgroundColor: "var(--color-editor-toolbar-bg)",
    borderLeft: "3px solid var(--color-accent)",
    paddingLeft: "12px",
  },
  ".cm-tableCaption": {
    font: '400 11.5px/1.4 "IBM Plex Sans", sans-serif',
    color: "var(--color-muted)",
    backgroundColor: "var(--color-editor-toolbar-bg)",
    borderLeft: "3px solid var(--color-accent)",
    padding: "6px 12px 8px",
  },
});

export function tableExtensions(): Extension[] {
  return [tablesField, tableKeymap, tableTheme];
}
