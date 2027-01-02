// ABOUTME: Reads the tables of a document for the formatted view (FR-ED-1/FR-ED-4, TD-2): rows,
// ABOUTME: cells, alignment and tracked-change marks, as the display mode shows them. Reads only.
import { syntaxTree } from "@codemirror/language";
import { type EditorState, Text } from "@codemirror/state";
import type { SyntaxNode, Tree } from "@lezer/common";
import { definedLabels, descendants, linkParts, WEB_ADDRESS } from "./linkDecorations";
import { markdownLanguage } from "./markdownLanguage";
import { frontmatterEndFromState, linkSyntaxPartlyChanged } from "./structuralDecorations";
import { delimiterSpans, type LiveChange, trackedChanges } from "./trackedChanges";
import { redlineResolution } from "./viewMode";

export type Alignment = "left" | "center" | "right" | null;
export type ChangeMark = "inserted" | "deleted" | null;

/** A stretch of one cell's text that is drawn alike. `at` counts from the table's start. */
export interface TableRun {
  text: string;
  at: number;
  mark: ChangeMark;
  strong: boolean;
  emphasis: boolean;
  link: boolean;
}

export interface TableCellModel {
  runs: TableRun[];
  /** Where a click on the cell puts the cursor, counted from the table's start. */
  at: number;
}

export interface TableRowModel {
  cells: TableCellModel[];
  /** Set where the whole row is an inserted or a deleted one. */
  mark: ChangeMark;
}

export interface TableModel {
  /** The whole lines of the document the table takes up. */
  from: number;
  to: number;
  align: Alignment[];
  header: TableRowModel;
  rows: TableRowModel[];
  /** What stands before the table on its first line: a list marker, and its quote depth. */
  marker: string;
  quoteDepth: number;
}

interface Span {
  from: number;
  to: number;
}

/** A stretch of the document as the display mode reads it: CriticMarkup delimiters and the side the
 * mode does not show are left out, so that a table is parsed from the rows the user sees. */
interface Projection {
  text: string;
  /** The document position of each character, and of the end. */
  at(pos: number): number;
}

const plain = (from: number): ((pos: number) => number) => (pos) => from + pos;

/** The document positions a change takes out of the projection. */
function removedSpans(change: LiveChange, resolution: ReturnType<typeof redlineResolution>): Span[] {
  const spans: Span[] = delimiterSpans(change);
  if (resolution === "accept" && change.strike) spans.push(change.strike);
  if (resolution === "reject" && change.underline) spans.push(change.underline);
  return spans;
}

/** Where a deleted stretch that ends a row meets an inserted one that starts a row. Both are shown
 * in Display: All, and they are two rows, not one. */
function rowJoins(state: EditorState, changes: readonly LiveChange[]): Set<number> {
  const joins = new Set<number>();
  const sides = changes.flatMap((change) => [
    ...(change.strike ? [{ ...change.strike, deleted: true }] : []),
    ...(change.underline ? [{ ...change.underline, deleted: false }] : []),
  ]);
  for (let index = 0; index + 1 < sides.length; index++) {
    const [first, second] = [sides[index], sides[index + 1]];
    if (!first.deleted || second.deleted || second.from - first.to > 6) continue;
    const before = state.sliceDoc(first.from, first.to);
    const after = state.sliceDoc(second.from, second.to);
    if (before.trimStart().startsWith("|") && before.trimEnd().endsWith("|")
      && after.trimStart().startsWith("|") && after.trimEnd().endsWith("|")) {
      joins.add(second.from);
    }
  }
  return joins;
}

function project(
  state: EditorState,
  region: Span,
  changes: readonly LiveChange[],
): Projection {
  const resolution = redlineResolution(state);
  const removed = changes
    .flatMap((change) => removedSpans(change, resolution))
    .filter((span) => span.to > region.from && span.from < region.to)
    .sort((a, b) => a.from - b.from);
  const joins = resolution === "normal" ? rowJoins(state, changes) : new Set<number>();
  const positions: number[] = [];
  let text = "";
  let next = 0;
  for (let pos = region.from; pos < region.to; pos++) {
    while (next < removed.length && removed[next].to <= pos) next++;
    if (next < removed.length && removed[next].from <= pos) continue;
    if (joins.has(pos)) {
      positions.push(pos);
      text += "\n";
    }
    positions.push(pos);
    text += state.sliceDoc(pos, pos + 1);
  }
  positions.push(region.to);
  return { text, at: (pos) => positions[pos] };
}

/** The paragraph-like stretches that a tracked change touches and that hold a pipe. Their tables
 * cannot be read from the document's own parse, which takes CriticMarkup for table text. */
function changedRegions(state: EditorState, changes: readonly LiveChange[]): Span[] {
  const { doc } = state;
  const blank = (number: number) => doc.line(number).text.trim() === "";
  const regions: Span[] = [];
  for (const change of changes) {
    const held = regions[regions.length - 1];
    if (held && change.full.from >= held.from && change.full.to <= held.to) continue;
    let first = doc.lineAt(change.full.from).number;
    let last = doc.lineAt(change.full.to).number;
    while (first > 1 && !blank(first - 1)) first--;
    while (last < doc.lines && !blank(last + 1)) last++;
    const region = { from: doc.line(first).from, to: doc.line(last).to };
    const previous = regions[regions.length - 1];
    if (previous && region.from <= previous.to + 1) previous.to = Math.max(previous.to, region.to);
    else regions.push(region);
  }
  const end = frontmatterEndFromState(state);
  return regions.filter((region) => {
    if (region.from < end || !doc.sliceString(region.from, region.to).includes("|")) return false;
    for (let node: SyntaxNode | null = syntaxTree(state).resolveInner(region.from, 1); node; node = node.parent) {
      if (node.name === "FencedCode" || node.name === "CodeBlock") return false;
    }
    return true;
  });
}

/** Blocks that can hold a table; nothing else is descended into. */
const CONTAINERS = new Set(["Document", "Blockquote", "BulletList", "OrderedList", "ListItem"]);

function tableNodes(tree: Tree): SyntaxNode[] {
  const found: SyntaxNode[] = [];
  tree.iterate({
    enter(node) {
      if (node.name === "Table") found.push(node.node);
      return CONTAINERS.has(node.name);
    },
  });
  return found;
}

/** The cells of a row, split at unescaped pipes as the GFM parser splits them. */
function splitRow(text: string): Span[] {
  const pipes: number[] = [];
  for (let index = 0; index < text.length; index++) {
    if (text[index] === "\\") index++;
    else if (text[index] === "|") pipes.push(index);
  }
  const edges = [-1, ...pipes, text.length];
  const cells = edges.slice(1).map((to, index) => ({ from: edges[index] + 1, to }));
  const blankCell = (cell: Span) => text.slice(cell.from, cell.to).trim() === "";
  if (cells.length > 1 && blankCell(cells[0])) cells.shift();
  if (cells.length > 1 && blankCell(cells[cells.length - 1])) cells.pop();
  return cells.map((cell) => {
    let { from, to } = cell;
    while (from < to && /[ \t]/.test(text[from])) from++;
    while (to > from && /[ \t]/.test(text[to - 1])) to--;
    // An empty cell takes the cursor after the space that follows its pipe.
    if (from === to) from = to = Math.min(cell.from + 1, cell.to);
    return { from, to };
  });
}

function alignmentOf(cell: string): Alignment {
  const text = cell.trim();
  const left = text.startsWith(":");
  const right = text.endsWith(":");
  if (left && right) return "center";
  return right ? "right" : left ? "left" : null;
}

interface Reading {
  state: EditorState;
  projection: Projection;
  text: Text;
  tree: Tree;
  changes: readonly LiveChange[];
  defined: () => ReadonlySet<string>;
}

/** The tracked-change mark on the document position `pos`, in Display: All. */
function markAt(reading: Reading, pos: number): ChangeMark {
  if (redlineResolution(reading.state) !== "normal") return null;
  for (const { underline, strike } of reading.changes) {
    if (underline && pos >= underline.from && pos < underline.to) return "inserted";
    if (strike && pos >= strike.from && pos < strike.to) return "deleted";
  }
  return null;
}

/** The stretches of one cell that are syntax, and the ones drawn in a style of their own. */
function cellStyles(reading: Reading, cell: Span) {
  const { tree, text, projection, changes } = reading;
  const hidden: Span[] = [];
  const styled: (Span & { style: "strong" | "emphasis" | "link" })[] = [];
  const source = text.sliceString(cell.from, cell.to);
  for (const match of source.matchAll(/\\(?=\|)/g)) {
    hidden.push({ from: cell.from + match.index, to: cell.from + match.index + 1 });
  }
  let imageTo = 0;
  tree.iterate({
    from: cell.from,
    to: cell.to,
    enter(node) {
      if (node.from < cell.from || node.to > cell.to) return;
      switch (node.name) {
        case "Image":
          imageTo = Math.max(imageTo, node.to);
          return false;
        case "Emphasis":
          styled.push({ from: node.from, to: node.to, style: "emphasis" });
          return;
        case "StrongEmphasis":
          styled.push({ from: node.from, to: node.to, style: "strong" });
          return;
        case "EmphasisMark":
          hidden.push({ from: node.from, to: node.to });
          return;
        case "Escape":
          hidden.push({ from: node.from, to: node.from + 1 });
          return;
        case "URL":
          if (node.from >= imageTo && WEB_ADDRESS.test(text.sliceString(node.from, Math.min(node.to, node.from + 8)))) {
            styled.push({ from: node.from, to: node.to, style: "link" });
          }
          return;
        case "Link": {
          const parts = linkParts(node.node, text, reading.defined);
          if (!parts) return;
          let textFrom = parts.open.to;
          for (const inner of descendants(node.node)) {
            if (inner.name !== "Image" || inner.from < textFrom) continue;
            styled.push({ from: textFrom, to: inner.from, style: "link" });
            textFrom = inner.to;
          }
          styled.push({ from: textFrom, to: parts.close.from, style: "link" });
          const inDocument = (span: Span) => ({ from: projection.at(span.from), to: projection.at(span.to) });
          const partly = redlineResolution(reading.state) === "normal" && linkSyntaxPartlyChanged(
            changes.map((change) => change.full),
            inDocument(node),
            [inDocument(parts.open), inDocument(parts.close)],
          );
          if (!partly) hidden.push(parts.open, parts.close);
          return;
        }
        default:
          return;
      }
    },
  });
  return { hidden, styled };
}

function readCell(reading: Reading, cell: Span, tableFrom: number): TableCellModel {
  const { projection, text } = reading;
  const { hidden, styled } = cellStyles(reading, cell);
  const runs: TableRun[] = [];
  for (let pos = cell.from; pos < cell.to; pos++) {
    if (hidden.some((span) => pos >= span.from && pos < span.to)) continue;
    const doc = projection.at(pos);
    const has = (style: string) =>
      styled.some((span) => span.style === style && pos >= span.from && pos < span.to);
    const run: TableRun = {
      text: text.sliceString(pos, pos + 1),
      at: doc - tableFrom,
      mark: markAt(reading, doc),
      strong: has("strong"),
      emphasis: has("emphasis"),
      link: has("link"),
    };
    const last = runs[runs.length - 1];
    if (
      last && last.at + last.text.length === run.at && last.mark === run.mark
      && last.strong === run.strong && last.emphasis === run.emphasis && last.link === run.link
    ) last.text += run.text;
    else runs.push(run);
  }
  return { runs, at: projection.at(cell.to) - tableFrom };
}

/** A row is inserted or deleted where all that its cells hold is; a row of empty cells goes by its
 * pipes. A change that starts or ends a pipe early or late therefore still marks the whole row. */
function rowMark(reading: Reading, row: Span, cells: readonly Span[]): ChangeMark {
  const marks = new Set<ChangeMark>();
  const read = (span: Span, wanted: (character: string) => boolean) => {
    for (let pos = span.from; pos < span.to; pos++) {
      if (wanted(reading.text.sliceString(pos, pos + 1))) marks.add(markAt(reading, reading.projection.at(pos)));
    }
  };
  for (const cell of cells) read(cell, (character) => !/[ \t]/.test(character));
  if (marks.size === 0) read(row, (character) => character === "|");
  return marks.size === 1 ? [...marks][0] : null;
}

function readTable(reading: Reading, node: SyntaxNode): TableModel | null {
  const { state, projection, text } = reading;
  const header = node.getChild("TableHeader");
  const delimiter = node.getChild("TableDelimiter");
  if (!header || !delimiter) return null;
  const from = state.doc.lineAt(projection.at(node.from)).from;
  const to = state.doc.lineAt(projection.at(node.to - 1)).to;
  const cellsOf = (row: Span) =>
    splitRow(text.sliceString(row.from, row.to))
      .map((cell) => ({ from: row.from + cell.from, to: row.from + cell.to }));
  const align = cellsOf(delimiter).map((cell) => alignmentOf(text.sliceString(cell.from, cell.to)));
  let columns = align.length;
  const rows = [header, ...node.getChildren("TableRow")].flatMap((row) => {
    const cells = cellsOf(row);
    const mark = rowMark(reading, row, cells);
    const read = cells.map((cell) => readCell(reading, cell, from));
    // As in GFM, cells past the last column are not drawn, unless a change would go unseen.
    read.forEach((cell, index) => {
      if (cell.runs.some((run) => run.mark)) columns = Math.max(columns, index + 1);
    });
    // A row that is nothing but what a hidden change left behind is not a row.
    if (row !== header && text.sliceString(row.from, row.to).trim() === "") return [];
    return [{ cells: read, mark, end: projection.at(row.to) - from }];
  });
  const fitted: TableRowModel[] = rows.map(({ cells, mark, end }) => ({
    mark,
    cells: Array.from({ length: columns }, (_, index) => cells[index] ?? { runs: [], at: end }),
  }));
  const prefix = text.sliceString(text.lineAt(node.from).from, node.from);
  return {
    from,
    to,
    align: Array.from({ length: columns }, (_, index) => align[index] ?? null),
    header: fitted[0],
    rows: fitted.slice(1),
    marker: /(?:^|[ \t>])([-*+]|\d{1,9}[.)])[ \t]/.exec(prefix)?.[1].replace(/^[-*+]$/, "•") ?? "",
    quoteDepth: prefix.split(">").length - 1,
  };
}

function readingOf(
  state: EditorState,
  projection: Projection,
  tree: Tree,
  changes: readonly LiveChange[],
  defined: () => ReadonlySet<string>,
): Reading {
  return { state, projection, tree, changes, defined, text: Text.of(projection.text.split("\n")) };
}

/** Every table in the parsed part of the document, in order. */
export function readTables(state: EditorState): TableModel[] {
  const changes = trackedChanges(state);
  const end = frontmatterEndFromState(state);
  let labels: ReadonlySet<string> | undefined;
  const defined = () => (labels ??= definedLabels(state, end));
  const regions = changes.length > 0 ? changedRegions(state, changes) : [];
  const tables: TableModel[] = [];
  const add = (table: TableModel | null) => {
    if (table) tables.push(table);
  };

  const tree = syntaxTree(state);
  // The tree indexes the document itself, so this reading needs no copy of the text. No change
  // touches a table read from it.
  const whole: Reading = {
    state,
    projection: { text: "", at: plain(0) },
    text: state.doc,
    tree,
    changes: [],
    defined,
  };
  for (const node of tableNodes(tree)) {
    if (node.from < end) continue;
    if (regions.some((region) => node.from <= region.to && node.to >= region.from)) continue;
    add(readTable(whole, node));
  }

  for (const region of regions) {
    const projection = project(state, region, changes);
    const parsed = markdownLanguage.parser.parse(projection.text);
    const within = changes.filter(({ full }) => full.to > region.from && full.from < region.to);
    const reading = readingOf(state, projection, parsed, within, defined);
    for (const node of tableNodes(parsed)) add(readTable(reading, node));
  }
  return tables.sort((a, b) => a.from - b.from);
}
