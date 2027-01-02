// ABOUTME: The text code is read from in the formatted view (FR-ED-1/FR-ED-4): the document, or, where
// ABOUTME: a tracked change touches a fence, a copy without the change markers that maps back to it.
import { Text } from "@codemirror/state";
import type { Tree } from "@lezer/common";
import { markdownLanguage } from "./markdownLanguage";

interface Span {
  from: number;
  to: number;
}

/** A tracked change's whole marker, and the sides inside it. */
export interface TrackedSpan extends Span {
  strike?: Span;
  underline?: Span;
}

/** Which sides of a change the display mode shows: both (All), or those left once every change is
 * accepted or rejected. */
export type Resolution = "normal" | "accept" | "reject";

export interface CodeSource {
  tree: Tree;
  text: Text;
  /** Where `pos` in `text` is in the document: before the character at `pos` (1), or after the one
   * before it (-1). */
  at(pos: number, side: -1 | 1): number;
  /** Where the document position `pos` is in `text`. */
  of(pos: number): number;
  /** Document positions where two sides of a change were put on lines of their own. */
  breaks: readonly number[];
}

const FENCE = /```|~~~/;

/** Whether a change touches a line with a fence on it, where its markers can keep the parser from
 * reading the fence. */
export function changeTouchesFence(doc: Text, changes: readonly TrackedSpan[]): boolean {
  return changes.some((c) => FENCE.test(doc.sliceString(doc.lineAt(c.from).from, doc.lineAt(c.to).to)));
}

/** The document without its change markers, and without the side of each change that the display
 * mode does not show, so that a fence written against a marker is read as a fence. */
function withoutMarkers(doc: Text, changes: readonly TrackedSpan[], resolution: Resolution): CodeSource {
  // Each run of the document that is kept, and where it starts in the copy.
  const runs: { start: number; from: number; length: number }[] = [];
  const breaks: number[] = [];
  let text = "";
  const keep = (from: number, to: number) => {
    if (to <= from) return;
    runs.push({ start: text.length, from, length: to - from });
    text += doc.sliceString(from, to);
  };
  let done = 0;
  // Where the last side ended, and whether it ran over more than one line.
  let last = { end: -1, multiline: false };
  for (const change of [...changes].sort((a, b) => a.from - b.from)) {
    keep(done, change.from);
    const sides = [
      resolution === "accept" ? undefined : change.strike,
      resolution === "reject" ? undefined : change.underline,
    ];
    for (const side of sides) {
      if (!side || side.to <= side.from) continue;
      const multiline = doc.lineAt(side.from).number !== doc.lineAt(side.to).number;
      // Two sides with nothing between them, one of several lines, are not one run of text: joined,
      // a closing fence and the opening one after it would read as neither.
      if (last.end === text.length && (last.multiline || multiline)) {
        breaks.push(side.from);
        text += "\n";
      }
      keep(side.from, side.to);
      last = { end: text.length, multiline };
    }
    done = Math.max(done, change.to);
  }
  keep(done, doc.length);
  /** The last run that `startsBy` holds for. */
  const lastRun = (startsBy: (run: (typeof runs)[number]) => boolean) => {
    let low = 0;
    let high = runs.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (startsBy(runs[middle])) low = middle + 1;
      else high = middle;
    }
    return runs[low - 1];
  };
  return {
    tree: markdownLanguage.parser.parse(text),
    text: Text.of(text.split("\n")),
    breaks,
    at(pos, side) {
      // The run holding the character after `pos`, or the one before it.
      const char = side > 0 ? pos : pos - 1;
      const run = lastRun((each) => each.start <= char);
      return run ? run.from + Math.min(pos - run.start, run.length) : 0;
    },
    of(pos) {
      const run = lastRun((each) => each.from <= pos);
      return run ? run.start + Math.min(pos - run.from, run.length) : 0;
    },
  };
}

/** The last copy made, so that moving the cursor does not parse the document again. */
let copied: { doc: Text; changes: readonly TrackedSpan[]; resolution: Resolution; source: CodeSource } | null = null;

/** What to read code from: `doc` and its parse `tree`, unless a change gets in a fence's way. */
export function codeSource(
  doc: Text,
  tree: Tree,
  changes: readonly TrackedSpan[],
  resolution: Resolution,
): CodeSource {
  if (!changeTouchesFence(doc, changes)) {
    return { tree, text: doc, breaks: [], at: (pos) => pos, of: (pos) => pos };
  }
  if (copied?.doc !== doc || copied.changes !== changes || copied.resolution !== resolution) {
    copied = { doc, changes, resolution, source: withoutMarkers(doc, changes, resolution) };
  }
  return copied.source;
}
