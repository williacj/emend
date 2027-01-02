// ABOUTME: What the formatted view needs to know about a link (FR-ED-1/TD-2): which parts of its
// ABOUTME: source are syntax, and which reference labels the document defines. Reads only, never edits.
import { ensureSyntaxTree } from "@codemirror/language";
import { type EditorState, RangeSet, RangeValue, type Range, StateField, type Text } from "@codemirror/state";
import type { SyntaxNode } from "@lezer/common";

export interface LinkParts {
  /** The opening bracket. */
  open: { from: number; to: number };
  /** The closing bracket and everything after it: address and title, or reference name. */
  close: { from: number; to: number };
}

/** A written web address, as opposed to a path, an anchor or an email address. */
export const WEB_ADDRESS = /^(?:https?:\/\/|www\.)/i;

/** A line that could open a link definition: `[` after any quote and list markers. */
const DEFINITION_LINE = /^[ \t>]*(?:(?:[-*+]|\d{1,9}[.)])[ \t]+[ \t>]*)*\[/;

/** Stands at the `[` of a line that could open a link definition. */
class DefinitionCandidate extends RangeValue {}
const CANDIDATE = new DefinitionCandidate();

/** `candidates` with every line from the one holding `from` to the one holding `to` read afresh. */
function rescan(candidates: RangeSet<DefinitionCandidate>, doc: Text, from: number, to: number) {
  const first = doc.lineAt(from);
  const last = doc.lineAt(to);
  const found: Range<DefinitionCandidate>[] = [];
  let lineFrom = first.from;
  for (const text of doc.iterLines(first.number, last.number + 1)) {
    const match = DEFINITION_LINE.exec(text);
    if (match) found.push(CANDIDATE.range(lineFrom + match[0].length - 1));
    lineFrom += text.length + 1;
  }
  return candidates.update({ filter: () => false, filterFrom: first.from, filterTo: last.to, add: found });
}

/** Reads the whole document once, then only the lines an edit touches, so that finding the
 * definitions never costs a document scan per keystroke. */
export const definitionCandidatesField = StateField.define<RangeSet<DefinitionCandidate>>({
  create: (state) => rescan(RangeSet.empty, state.doc, 0, state.doc.length),
  update(value, tr) {
    if (!tr.docChanged) return value;
    let candidates = value.map(tr.changes);
    tr.changes.iterChangedRanges((_fromA, _toA, fromB, toB) => {
      candidates = rescan(candidates, tr.newDoc, fromB, toB);
    });
    return candidates;
  },
});

/** CommonMark's label matching: case-folded, with runs of whitespace (and the quote markers of a
 * label that wraps inside a quote) collapsed. */
function normalizeLabel(label: string): string {
  return label.replace(/\n[ \t>]*/g, " ").trim().replace(/\s+/g, " ").toLowerCase().toUpperCase();
}

/** A stretch of the document's source. */
export interface Span {
  from: number;
  to: number;
}

/** Each defined label with where its address is written, `null` if the definition holds none. */
export type Definitions = ReadonlyMap<string, Span | null>;

/** The labels the document defines, ignoring any before `from` (frontmatter). The parser decides
 * what is a definition; a line it cannot reach in time is read by its text alone. The first
 * definition of a label wins. */
export function definedLabels(state: EditorState, from: number): Definitions {
  const labels = new Map<string, Span | null>();
  const define = (label: string, address: Span | null) => {
    const name = normalizeLabel(label);
    if (!labels.has(name)) labels.set(name, address);
  };
  const candidates = state.field(definitionCandidatesField);
  for (const cursor = candidates.iter(from); cursor.value; cursor.next()) {
    const line = state.doc.lineAt(cursor.from);
    const tree = ensureSyntaxTree(state, line.to, 20);
    if (!tree) {
      const text = state.doc.sliceString(cursor.from, line.to);
      const match = /^(\[((?:\\.|[^\\[\]])+)\]:[ \t]*)(<[^>]*>|\S*)/.exec(text);
      if (match) {
        const address = cursor.from + match[1].length;
        define(match[2], match[3] ? { from: address, to: address + match[3].length } : null);
      }
      continue;
    }
    let node: SyntaxNode | null = tree.resolveInner(cursor.from, 1);
    while (node && node.name !== "LinkReference") node = node.parent;
    const label = node?.getChild("LinkLabel");
    if (label) {
      const url = node!.getChild("URL");
      define(
        state.doc.sliceString(label.from + 1, label.to - 1),
        url && { from: url.from, to: url.to },
      );
    }
  }
  return labels;
}

/** A link label (`[name]`), or the `[]` of a collapsed reference, at the start of the text. */
const LABEL = /^\[((?:\\[\s\S]|[^\\[\]]){0,999})\]/;

/** Where a `Link` node's brackets stand, and whether an address follows them. */
function linkMarks(node: SyntaxNode) {
  const [open, close, paren] = node.getChildren("LinkMark");
  return { open, close, address: paren !== undefined && paren.from === close.to };
}

/** How the bracket pair of a `Link` node without an address reads as a reference: the label it names,
 * and where the label or `[]` after it ends, if one belongs to it. */
function reference(node: SyntaxNode, doc: Text) {
  const { open, close } = linkMarks(node);
  const following = LABEL.exec(doc.sliceString(close.to, Math.min(node.parent!.to, close.to + 1001)));
  // A label of nothing but whitespace is not one.
  const belongs = following && (following[1] === "" || following[1].trim() !== "");
  return {
    label: (belongs && following[1]) || doc.sliceString(open.to, close.from),
    to: close.to + (belongs ? following[0].length : 0),
  };
}

function isDefined(label: string, defined: () => Definitions): boolean {
  // A footnote (`[^1]`) is not a link.
  return !label.startsWith("^") && defined().has(normalizeLabel(label));
}

/** Whether a reference link before this pair takes its brackets as the label. As in CommonMark,
 * adjacent pairs are read from the left. */
function isTakenAsLabel(node: SyntaxNode, doc: Text, defined: () => Definitions): boolean {
  const run = [node];
  for (let before = node.prevSibling; before?.name === "Link"; before = before.prevSibling) {
    const { close, address } = linkMarks(before);
    if (address || close.to !== run[0].from) break;
    run.unshift(before);
  }
  let takenTo = 0;
  for (const pair of run.slice(0, -1)) {
    if (pair.from >= takenTo) takenTo = ownLinkEnd(pair, doc, defined) ?? takenTo;
  }
  return node.from < takenTo;
}

/** Every node under `node`, at any depth, in document order. */
export function* descendants(node: SyntaxNode): Generator<SyntaxNode> {
  for (let child = node.firstChild; child; child = child.nextSibling) {
    yield child;
    yield* descendants(child);
  }
}

/** `ownLinkEnd` answers by where a pair starts, kept for as long as one reading of the definitions
 * is, so that nested brackets are not judged again at every level around them. */
const ownEnds = new WeakMap<() => Definitions, Map<number, number | null>>();

/** `linkEnd`, for a pair known not to be the label of an earlier one. */
function ownLinkEnd(node: SyntaxNode, doc: Text, defined: () => Definitions): number | null {
  let known = ownEnds.get(defined);
  if (!known) ownEnds.set(defined, (known = new Map()));
  let end = known.get(node.from);
  if (end === undefined) known.set(node.from, (end = judgeLinkEnd(node, doc, defined)));
  return end;
}

function judgeLinkEnd(node: SyntaxNode, doc: Text, defined: () => Definitions): number | null {
  const { open, close, address } = linkMarks(node);
  if (!open || !close) return null;
  // Links do not nest: brackets around a link, however deep it sits, are ordinary text.
  for (const inner of descendants(node)) {
    if (inner.name === "Link" && linkEnd(inner, doc, defined) !== null) return null;
  }
  if (address) return node.to;
  const { label, to } = reference(node, doc);
  return isDefined(label, defined) ? to : null;
}

/**
 * Where the link a `Link` node opens ends, or `null` if it is none: the parser calls any bracketed
 * text one, so a reference form counts only when the document defines its label.
 */
export function linkEnd(node: SyntaxNode, doc: Text, defined: () => Definitions): number | null {
  return isTakenAsLabel(node, doc, defined) ? null : ownLinkEnd(node, doc, defined);
}

/** The syntax parts of a `Link` node, or `null` where it must be shown as written: it is no link, or
 * it has no text, so that hiding its syntax would leave nothing to see. */
export function linkParts(node: SyntaxNode, doc: Text, defined: () => Definitions): LinkParts | null {
  const to = linkEnd(node, doc, defined);
  if (to === null) return null;
  const { open, close } = linkMarks(node);
  if (close.from === open.to) return null;
  return { open: { from: open.from, to: open.to }, close: { from: close.from, to } };
}

/** Where the link a `Link` node opens ends, and where its address is written (`null` where it is
 * empty). The whole answer is `null` where the node is no link. */
export function linkDestination(
  node: SyntaxNode,
  doc: Text,
  defined: () => Definitions,
): { to: number; url: Span | null } | null {
  const to = linkEnd(node, doc, defined);
  if (to === null) return null;
  const { close, address } = linkMarks(node);
  if (address) {
    // The text may hold a written address of its own, which comes before the closing bracket.
    const url = node.getChildren("URL").find((child) => child.from >= close.to);
    return { to, url: url ? { from: url.from, to: url.to } : null };
  }
  return { to, url: defined().get(normalizeLabel(reference(node, doc).label)) ?? null };
}
