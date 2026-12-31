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

/** The labels the document defines, ignoring any before `from` (frontmatter). The parser decides
 * what is a definition; a line it cannot reach in time is read by its text alone. */
export function definedLabels(state: EditorState, from: number): ReadonlySet<string> {
  const labels = new Set<string>();
  const candidates = state.field(definitionCandidatesField);
  for (const cursor = candidates.iter(from); cursor.value; cursor.next()) {
    const line = state.doc.lineAt(cursor.from);
    const tree = ensureSyntaxTree(state, line.to, 20);
    if (!tree) {
      const match = /^\[((?:\\.|[^\\[\]])+)\]:/.exec(state.doc.sliceString(cursor.from, line.to));
      if (match) labels.add(normalizeLabel(match[1]));
      continue;
    }
    let node: SyntaxNode | null = tree.resolveInner(cursor.from, 1);
    while (node && node.name !== "LinkReference") node = node.parent;
    const label = node?.getChild("LinkLabel");
    if (label) labels.add(normalizeLabel(state.doc.sliceString(label.from + 1, label.to - 1)));
  }
  return labels;
}

/**
 * Whether a `Link` node really is a link: the parser calls any bracketed text one, so a reference
 * form counts only when the document defines its label. A footnote (`[^1]`) is not a link.
 */
export function isLink(node: SyntaxNode, doc: Text, defined: () => ReadonlySet<string>): boolean {
  const [open, close, paren] = node.getChildren("LinkMark");
  if (!open || !close) return false;
  if (paren && doc.sliceString(paren.from, paren.to) === "(") return true;
  const label = node.getChild("LinkLabel");
  // `[text][]` and `[text]` take their label from the text.
  const reference = label && label.to - label.from > 2
    ? doc.sliceString(label.from + 1, label.to - 1)
    : doc.sliceString(open.to, close.from);
  return !reference.startsWith("^") && defined().has(normalizeLabel(reference));
}

/** The syntax parts of a `Link` node, or `null` where it must be shown as written: it is no link, or
 * it has no text, so that hiding its syntax would leave nothing to see. */
export function linkParts(node: SyntaxNode, doc: Text, defined: () => ReadonlySet<string>): LinkParts | null {
  const [open, close] = node.getChildren("LinkMark");
  if (!isLink(node, doc, defined) || close.from === open.to) return null;
  return { open: { from: open.from, to: open.to }, close: { from: close.from, to: node.to } };
}
