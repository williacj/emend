// ABOUTME: Structural markdown decorations (TD-13/TD-2/§3.3) — headings, emphasis, lists, links,
// ABOUTME: blockquotes and task boxes as CM6 decorations over a `@lezer/markdown` (GFM) parse, plus
// ABOUTME: the collapsed/expandable frontmatter projection and P2a-4 reveal-at-cursor polish. Every
// ABOUTME: view operation is effect/decorations only and never mutates the source document (P1).
import { ensureSyntaxTree, syntaxHighlighting, syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  EditorState,
  Facet,
  type Extension,
  type Range,
  RangeSet,
  RangeValue,
  StateEffect,
  StateField,
  type Transaction,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { isMac } from "./keymap";
import { definedLabels, definitionCandidatesField, descendants, linkParts, WEB_ADDRESS } from "./linkDecorations";
import { headingHighlightStyle, markdownLanguage } from "./markdownLanguage";
import { focusTaskBox, TaskCheckboxWidget, taskCheckboxTheme, taskName } from "./taskCheckboxes";
import {
  decorationsEnabled,
  displayModeAllowsMarkupReveal,
  redlineResolution,
  viewModeChanged,
} from "./viewMode";

/**
 * Hides markup characters (`#`, `**`, `-`/`1.`, `>`) via a `Decoration.mark` whose CSS collapses it
 * to zero width (rather than a `Decoration.replace`, which removes the text node outright) — the
 * same element persists across the hidden↔revealed toggle so `structuralTheme`'s `max-width`/
 * `opacity` transition actually has something to animate (SPIKE-3 residual: "reveal-pop reflow",
 * the entering/leaving-a-decorated-line jump). `aria-hidden` keeps the collapsed markup out of the
 * accessibility tree the way a true `replace` would have. `REVEALED` marks the identical range when
 * the cursor is on it, expanding it back to natural width. Cursor traversal atomicity over the
 * hidden span (arrow keys must not step through its interior) is a separate concern, handled by
 * `structuralDecorationsPlugin`'s `atomic` set / `EditorView.atomicRanges` below — CSS alone doesn't
 * affect it.
 */
const HIDDEN = Decoration.mark({ class: "cm-markupHidden", attributes: { "aria-hidden": "true" } });
const REVEALED = Decoration.mark({ class: "cm-markupRevealed" });
const EMPHASIS = Decoration.mark({ class: "cm-emphasis" });
const STRONG = Decoration.mark({ class: "cm-strong" });
const LINK = Decoration.mark({ class: "cm-link" });

/** The source ranges of the live tracked changes, provided by the redline layer. A link whose syntax
 * one of them partly covers is shown as written in Display: All, so the change can be seen. */
export const trackedChangeSpans = Facet.define<readonly OffsetRange[], readonly OffsetRange[]>({
  combine: (values) => values.flat(),
});

/** The source ranges of tracked changes that the display mode shows nothing of, provided by the
 * redline layer. A task box is neither drawn nor named from them. */
export const trackedChangeHiddenSpans = Facet.define<readonly OffsetRange[], readonly OffsetRange[]>({
  combine: (values) => values.flat(),
});

/** Wraps a collapsed list marker with the bullet or written number that stands in for it. The text
 * is CSS generated content outside the flow, so it is no part of the document, of a copy, or of the
 * horizontal positions vertical cursor motion reads. */
const listMarker = (text: string) =>
  Decoration.mark({ class: "cm-listMarker", attributes: { "data-marker": text } });

/** A line's start as far as its list markers go: indentation, list markers and quote marks, which
 * CommonMark lets alternate (`- > 1.`). The lookahead leaves out thematic breaks (`* * *`). */
const LIST_LINE_START =
  /^(?![ \t>]*(?:(?:-[ \t]*){3,}|(?:\*[ \t]*){3,})$)[ \t>]*(?:(?:[-*+]|\d{1,9}[.)])(?:[ \t][ \t>]*|$))+/;
/** The list markers in such a start; joined by spaces they are the line's stand-in. */
const LIST_MARKERS = /[-*+]|\d{1,9}[.)]/g;

/** Stands at the first marker of a line that reads like a list item. */
class ListLine extends RangeValue {}
const LIST_LINE = new ListLine();

/** The lines that read like list items, grouped by the length of their stand-in. */
type ListLines = ReadonlyMap<number, RangeSet<ListLine>>;

/** `lines` with every line from the one holding `from` to the one holding `to` read afresh. */
function rescanListLines(lines: ListLines, doc: EditorState["doc"], from: number, to: number): ListLines {
  const first = doc.lineAt(from);
  const last = doc.lineAt(to);
  const found = new Map<number, Range<ListLine>[]>();
  let lineFrom = first.from;
  for (const text of doc.iterLines(first.number, last.number + 1)) {
    const match = LIST_LINE_START.exec(text);
    if (match) {
      const length = match[0].match(LIST_MARKERS)!.join(" ").length;
      const marker = LIST_LINE.range(lineFrom + match[0].search(/[-*+\d]/));
      const same = found.get(length);
      if (same) same.push(marker);
      else found.set(length, [marker]);
    }
    lineFrom += text.length + 1;
  }
  const next = new Map(lines);
  for (const length of new Set([...lines.keys(), ...found.keys()])) {
    const set = (lines.get(length) ?? RangeSet.empty).update({
      filter: () => false,
      filterFrom: first.from,
      filterTo: last.to,
      add: found.get(length),
    });
    if (set.size > 0) next.set(length, set);
    else next.delete(length);
  }
  return next;
}

/** Reads the whole document once, then only the lines an edit touches. */
const listLinesField = StateField.define<ListLines>({
  create: (state) => rescanListLines(new Map(), state.doc, 0, state.doc.length),
  update(value, tr) {
    if (!tr.docChanged) return value;
    let lines: ListLines = new Map(Array.from(value, ([length, set]) => [length, set.map(tr.changes)]));
    tr.changes.iterChangedRanges((_fromA, _toA, fromB, toB) => {
      lines = rescanListLines(lines, tr.newDoc, fromB, toB);
    });
    return lines;
  },
});

/** Publishes the length of the document's longest stand-in, so CSS can move the whole text column
 * right by whatever the margin cannot hold. The column keeps its width, so lines wrap where they did,
 * and every line moves alike, which keeps the positions vertical cursor motion reads; lines off
 * screen count so scrolling moves nothing. The parser rules out what only looks like a list, such as
 * a paragraph line opening `255.`; a line it cannot reach in time counts, and only costs some room. */
const listMarkerRoom = EditorView.editorAttributes.compute(
  ["doc", listLinesField],
  (state): Record<string, string> => {
    const longestFirst = Array.from(state.field(listLinesField)).sort(([a], [b]) => b - a);
    for (const [length, set] of longestFirst) {
      for (const line = set.iter(); line.value; line.next()) {
        const tree = ensureSyntaxTree(state, line.from + 1, 20);
        if (tree && tree.resolveInner(line.from, 1).name !== "ListMark") continue;
        return { style: `--list-marker-chars: ${length}` };
      }
    }
    return {};
  },
);

/**
 * TD-26's app-global reveal preference. Display mode is an independent projection input: this
 * field records only what the user chose, while `displayModeAllowsMarkupReveal` decides whether
 * that choice is currently effective. Defaults off per #2389.
 */
export const setRevealAtCursorEnabled = StateEffect.define<boolean>();

/** Holds the current suppression state `buildStructural` (and everything built on it) reads. */
export const revealAtCursorEnabledField = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setRevealAtCursorEnabled)) value = effect.value;
    }
    return value;
  },
});

/**
 * YAML frontmatter's byte range, mirrored from `textops::critic`'s exclusion rule (only when the
 * very first line is exactly `---`, closed by a later line that is exactly `---` or `...`) so the
 * two parsers agree on where frontmatter starts and ends. Returns the offset just past the closing
 * delimiter's line, or `0` if the document has no frontmatter (§3.3: frontmatter is folded/opaque
 * and never decorated by this layer).
 *
 * Exported as the single home of that rule: `spellcheck.ts` suppresses the webview's native
 * spellchecker over exactly this range, and a second copy of the "where does frontmatter end"
 * predicate is precisely the drift risk CLAUDE.md's no-copy-paste rule exists to prevent.
 */
type FrontmatterRange =
  | { kind: "none"; end: 0 }
  | { kind: "unclosed"; end: 0 }
  | { kind: "closed"; end: number };

const NO_FRONTMATTER: FrontmatterRange = { kind: "none", end: 0 };
const UNCLOSED_FRONTMATTER: FrontmatterRange = { kind: "unclosed", end: 0 };

function detectFrontmatter(doc: EditorState["doc"]): FrontmatterRange {
  if (doc.lines < 1) return NO_FRONTMATTER;
  const first = doc.line(1);
  if (first.text !== "---") return NO_FRONTMATTER;
  for (let n = 2; n <= doc.lines; n++) {
    const line = doc.line(n);
    if (line.text === "---" || line.text === "...") {
      return { kind: "closed", end: Math.min(line.to + 1, doc.length) };
    }
  }
  return UNCLOSED_FRONTMATTER;
}

export function frontmatterEnd(doc: EditorState["doc"]): number {
  return detectFrontmatter(doc).end;
}

/**
 * Finds a newly-created closing delimiter near the changed text of a document that was previously
 * known to have an unclosed opener. Since no closing delimiter existed before the transaction, an
 * unchanged line cannot become one; inspecting the changed lines and their join boundaries keeps
 * ordinary body typing O(changed lines), even when malformed frontmatter extends to EOF.
 */
function closerIntroducedBy(tr: Transaction): FrontmatterRange {
  let earliestEnd: number | null = null;
  tr.changes.iterChangedRanges((_fromA, _toA, fromB, toB) => {
    const startLine = tr.newDoc.lineAt(Math.max(0, fromB - 1)).number;
    const endLine = tr.newDoc.lineAt(Math.min(tr.newDoc.length, toB + 1)).number;
    for (let number = Math.max(2, startLine); number <= endLine; number++) {
      const line = tr.newDoc.line(number);
      if (line.text !== "---" && line.text !== "...") continue;
      const end = Math.min(line.to + 1, tr.newDoc.length);
      if (earliestEnd === null || end < earliestEnd) earliestEnd = end;
    }
  });
  return earliestEnd === null ? UNCLOSED_FRONTMATTER : { kind: "closed", end: earliestEnd };
}

/** One initial scan, then incremental maintenance at the actual state-update load-bearing path. */
const frontmatterRangeField = StateField.define<FrontmatterRange>({
  create: (state) => detectFrontmatter(state.doc),
  update(value, tr) {
    if (!tr.docChanged) return value;
    if (tr.newDoc.line(1).text !== "---") return NO_FRONTMATTER;

    if (value.kind === "unclosed") return closerIntroducedBy(tr);
    if (value.kind === "none") return detectFrontmatter(tr.newDoc);

    let touchesFrontmatter = false;
    tr.changes.iterChangedRanges((fromA) => {
      if (fromA < value.end) touchesFrontmatter = true;
    });
    return touchesFrontmatter ? detectFrontmatter(tr.newDoc) : value;
  },
});

/** Cached in the production extension bundle; falls back to the canonical rule for isolated users. */
export function frontmatterEndFromState(state: EditorState): number {
  return state.field(frontmatterRangeField, false)?.end ?? frontmatterEnd(state.doc);
}

export type StructuralEditorPlatform = "win" | "mac";

const structuralEditorPlatform = Facet.define<StructuralEditorPlatform, StructuralEditorPlatform>({
  combine: (values) => values[0] ?? (isMac ? "mac" : "win"),
});

/** Expand/collapse is view state only (TD-2/P1): the effect never carries a document change. */
export const setFrontmatterExpanded = StateEffect.define<boolean>();

/** Whether rich view currently shows the raw YAML block instead of its compact metadata row. */
export const frontmatterExpandedField = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setFrontmatterExpanded)) value = effect.value;
    }
    return value;
  },
});

/** The one DOM affordance used in both fold states. Collapse may move selection, but never the doc. */
class FrontmatterFoldWidget extends WidgetType {
  constructor(
    readonly expanded: boolean,
    readonly platform: StructuralEditorPlatform,
  ) {
    super();
  }

  eq(other: FrontmatterFoldWidget): boolean {
    return other.expanded === this.expanded && other.platform === this.platform;
  }

  toDOM(view: EditorView): HTMLElement {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "cm-frontmatterFold";
    button.dataset.platform = this.platform;
    button.setAttribute("aria-expanded", String(this.expanded));
    button.setAttribute(
      "aria-label",
      this.expanded ? "Collapse document metadata" : "Expand document metadata",
    );

    const disclosure = document.createElement("span");
    disclosure.className = "cm-frontmatterFold-disclosure";
    disclosure.setAttribute("aria-hidden", "true");
    button.append(disclosure, document.createTextNode("Metadata"));

    // The button owns this pointer action; collapse below relocates a selection the fold would hide.
    button.addEventListener("mousedown", (event) => event.preventDefault());
    button.addEventListener("click", () => {
      const expanding = !this.expanded;
      if (expanding) {
        view.dispatch({ effects: setFrontmatterExpanded.of(true) });
        return;
      }

      const end = frontmatterEndFromState(view.state);
      let selectionChanged = false;
      const ranges = view.state.selection.ranges.map((range) => {
        const hidden = range.empty
          ? range.head > 0 && range.head < end
          : range.from < end && range.to > 0;
        if (!hidden) return range;
        selectionChanged = true;
        return EditorSelection.cursor(end);
      });
      view.dispatch({
        effects: setFrontmatterExpanded.of(false),
        selection: selectionChanged
          ? EditorSelection.create(ranges, view.state.selection.mainIndex)
          : view.state.selection,
      });
    });
    return button;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

interface FrontmatterFoldDecorationState {
  view: DecorationSet;
  atomic: DecorationSet;
}

/** Builds the rich-view projection from the shared `frontmatterEnd` range rule above. */
function computeFrontmatterFoldState(state: EditorState): FrontmatterFoldDecorationState {
  const end = frontmatterEndFromState(state);
  if (end === 0 || !decorationsEnabled(state)) {
    return { view: Decoration.none, atomic: Decoration.none };
  }

  const expanded = state.field(frontmatterExpandedField);
  const widget = new FrontmatterFoldWidget(expanded, state.facet(structuralEditorPlatform));
  if (expanded) {
    return {
      view: Decoration.set([Decoration.widget({ widget, block: true, side: -1 }).range(0)]),
      atomic: Decoration.none,
    };
  }

  const folded = Decoration.set([Decoration.replace({ widget, block: true }).range(0, end)]);
  return { view: folded, atomic: folded };
}

function frontmatterFoldInputsChanged(tr: Transaction): boolean {
  return (
    tr.docChanged ||
    viewModeChanged(tr) ||
    tr.effects.some((effect) => effect.is(setFrontmatterExpanded))
  );
}

/** A state-backed decoration source because CM6 requires block replacements to come directly from
 * state, never from a view plugin. The fold is document-wide and needs no viewport measurement. */
const frontmatterFoldDecorationsField = StateField.define<FrontmatterFoldDecorationState>({
  create: computeFrontmatterFoldState,
  update(value, tr) {
    return frontmatterFoldInputsChanged(tr) ? computeFrontmatterFoldState(tr.state) : value;
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.view),
});

/** A collapsed opaque block cannot receive text changes until the user expands it (TD-2 §3.4). */
const protectCollapsedFrontmatter = EditorState.changeFilter.of((tr) => {
  if (!tr.docChanged) return true;
  if (!decorationsEnabled(tr.startState) || tr.startState.field(frontmatterExpandedField)) return true;
  if (
    !tr.isUserEvent("input") &&
    !tr.isUserEvent("delete") &&
    !tr.isUserEvent("undo") &&
    !tr.isUserEvent("redo")
  ) {
    return true;
  }

  const end = frontmatterEndFromState(tr.startState);
  if (end === 0) return true;

  let touchesInterior = false;
  tr.changes.iterChangedRanges((from, to) => {
    if (from === to) {
      if (from > 0 && from < end) touchesInterior = true;
      return;
    }
    if (from < end && to > 0) touchesInterior = true;
  });
  return !touchesInterior;
});

/** The line number the caret sits on — the one piece of selection state the active-line markup
 * reveal depends on, shared between `buildStructural` and `structuralInputsChanged`'s rebuild
 * short-circuit below so both read it the same way. */
function activeLineNumber(state: EditorState): number {
  return state.doc.lineAt(state.selection.main.head).number;
}

/** The two decoration sets one syntax-tree walk produces, kept as sibling arrays rather than two
 * separate walks (CLAUDE.md: no duplicated traversal logic) — `all` is everything the view renders;
 * `hidden` is the strict subset of `all` that is actually collapsed (the `HIDDEN`-class ranges),
 * which is exactly what `EditorView.atomicRanges` must treat as one cursor-motion unit (SPIKE-3
 * residual: arrow-key/click traversal must never land inside a hidden marker's interior). */
interface StructuralDecorationRanges {
  all: Range<Decoration>[];
  hidden: Range<Decoration>[];
  /** List stand-ins, kept apart because they must wrap the hidden marker (`outerDecorations`). */
  markers: Range<Decoration>[];
}

/** A half-open offset range — the shape both `EditorView.viewport`/`.visibleRanges` and this
 * module's own scoping use, kept structural (no CM6 import needed) so `buildStructural` stays
 * callable from plain-`EditorState` tests that never construct a real view. */
interface OffsetRange {
  from: number;
  to: number;
}

/**
 * Walks `state`'s `@lezer/markdown` parse (TD-13) once and collects both decoration sets above — a
 * pure function of the document string and its parse: it only ever *reads* `state`, never dispatches
 * a transaction, so it cannot drift the doc (P1). Frontmatter (per the byte range above) is never
 * descended into or decorated (§3.3 carried rule). Heading classes ride the separate
 * `syntaxHighlighting(headingHighlightStyle)` extension (SPIKE-3 production note); `structuralTheme`
 * below styles those classes only in rich view. This walk hides heading markers and handles
 * emphasis/list/blockquote markup and styling.
 *
 * `ranges` scopes the syntax-tree walk to the given offset spans (TD-13/SPIKE-3: the live decoration
 * layer passes `view.visibleRanges` so build cost is bounded by what's on screen, not by document
 * size). Defaults to the whole document — every caller that only has an `EditorState` (no mounted
 * `EditorView`, e.g. `buildStructuralDecorations`/`buildAtomicMarkupRanges` and the state-level tests
 * built on them) keeps walking the full tree, which is exactly what makes those pure-`EditorState`
 * correctness checks meaningful without needing DOM measurement to pick a viewport. `tree.iterate`'s
 * own `{from, to}` skips only subtrees that don't overlap a scope; an ancestor node straddling a
 * scope boundary (e.g. a blockquote opened above the viewport) still gets its `enter`/`leave` called,
 * so `blockquoteDepth` stays correct per scope.
 */
function buildStructural(state: EditorState, ranges?: readonly OffsetRange[]): StructuralDecorationRanges {
  // Source view (P2a-8, §3.3 "Source view = decorations off"): raw markdown shown verbatim, no
  // marker hiding/reveal, no emphasis/strong styling, no blockquote lines — a pure early return, the
  // doc itself is never touched.
  if (!decorationsEnabled(state)) return { all: [], hidden: [], markers: [] };
  const { doc } = state;
  const tree = syntaxTree(state);
  const fmEnd = frontmatterEndFromState(state);
  const activeLine = activeLineNumber(state);
  const revealEnabled =
    state.field(revealAtCursorEnabledField) && displayModeAllowsMarkupReveal(state);
  const scopes: readonly OffsetRange[] = ranges && ranges.length > 0 ? ranges : [{ from: 0, to: doc.length }];
  const all: Range<Decoration>[] = [];
  const hidden: Range<Decoration>[] = [];
  const linkSyntax = new Set<Range<Decoration>>();
  const reviewed = redlineResolution(state) === "normal" ? state.facet(trackedChangeSpans) : [];
  let labels: ReadonlySet<string> | undefined;
  const defined = () => (labels ??= definedLabels(state, fmEnd));
  const blockquoteLineDepth = new Map<number, number>();
  // Quote lines whose bar is drawn where list markers hang: a quote that holds a list, or that
  // opens after a list marker.
  const outdentedBarLines = new Set<number>();
  // One stand-in per line: `- - item` opens two items at one text position, so their markers join.
  const listMarkerLines = new Map<number, { from: number; to: number; text: string }>();

  // Reveal is per-line (§3.3 Typora convention) and gated by the suppression hook above — when
  // suppressed, nothing is ever "active" and every construct stays hidden regardless of the cursor.
  const isActiveAt = (pos: number): boolean => revealEnabled && doc.lineAt(pos).number === activeLine;

  // Marks a markup node — the whole run, marker plus (for headings/lists/blockquotes) the single
  // space separating it from the content (Typora convention: "## " disappears as a unit, not just
  // the "##"; emphasis marks like `*`/`**` sit directly against their text, so they take none) — as
  // either revealed (cursor on it) or hidden. Both cases decorate the *same* range with a `mark` (not
  // an add/remove of a `replace` widget) so the hidden↔revealed toggle is a class change on a
  // persisting element — what lets `structuralTheme`'s CSS transition actually animate instead of
  // popping (SPIKE-3's "reveal-pop reflow" residual).
  const hideMark = (node: SyntaxNode, { trailingSpace = false } = {}) => {
    let end = node.to;
    if (trailingSpace) {
      const line = doc.lineAt(node.from);
      const rest = doc.sliceString(node.to, line.to);
      end += rest.length - rest.trimStart().length;
    }
    if (isActiveAt(node.from)) {
      all.push(REVEALED.range(node.from, end));
      return end;
    }
    const range = HIDDEN.range(node.from, end);
    all.push(range);
    hidden.push(range);
    return end;
  };

  // Hides a link's syntax unless the cursor reveals it or a tracked change partly covers it. A
  // change holding the whole link leaves it intact, so it reads as a link inside the redline. Shown
  // link syntax takes no revealed mark: an address must wrap with its line, not sit in a capped box.
  const decorateLink = (node: SyntaxNode) => {
    const parts = linkParts(node, doc, defined);
    if (!parts) return;
    // A reference link runs past its node, over the label.
    const { to } = parts.close;
    let textFrom = parts.open.to;
    // An image inside the text keeps its own appearance, and so do any images inside that one.
    for (const image of descendants(node)) {
      if (image.name !== "Image" || image.from < textFrom) continue;
      if (image.from > textFrom) all.push(LINK.range(textFrom, image.from));
      textFrom = image.to;
    }
    if (parts.close.from > textFrom) all.push(LINK.range(textFrom, parts.close.from));

    const revealed = revealEnabled
      && doc.lineAt(node.from).number <= activeLine
      && doc.lineAt(to).number >= activeLine;
    const partlyChanged = reviewed.some(
      (change) =>
        !(change.from <= node.from && change.to >= to)
        && [parts.open, parts.close].some((syntax) => change.from < syntax.to && change.to > syntax.from),
    );
    if (revealed || partlyChanged) return;
    for (const syntax of [parts.open, parts.close]) {
      const range = HIDDEN.range(syntax.from, syntax.to);
      all.push(range);
      hidden.push(range);
      linkSyntax.add(range);
    }
  };

  const unread = state.facet(trackedChangeHiddenSpans);
  // Replaces `[ ]` or `[x]`, and the space after it, with a checkbox.
  const drawTaskBox = (marker: SyntaxNode) => {
    if (unread.some((span) => span.from < marker.to && span.to > marker.from)) return;
    const task = marker.parent!;
    const end = /[ \t]/.test(doc.sliceString(marker.to, marker.to + 1)) ? marker.to + 1 : marker.to;
    const widget = new TaskCheckboxWidget(
      doc.sliceString(marker.from + 1, marker.from + 2) !== " ",
      state.readOnly,
      // `17c` words this for Display: Original only.
      state.readOnly && redlineResolution(state) === "reject"
        ? "Ticks can't be changed in Display: Original"
        : null,
      taskName(state, task, unread),
      taskBoxPositions,
    );
    all.push(Decoration.replace({ widget }).range(marker.from, end));
    // One cursor step from the list marker to the text, so nothing can be typed between them.
    const listMark = task.parent?.getChild("ListMark");
    const sameLine = listMark && doc.lineAt(listMark.from).number === doc.lineAt(marker.from).number;
    hidden.push(HIDDEN.range(sameLine ? listMark.from : marker.from, end));
  };

  for (const { from, to } of scopes) {
    let blockquoteDepth = 0;
    let imageDepth = 0;
    const barMeetsMarker: boolean[] = [];
    tree.iterate({
      from,
      to,
      enter(node) {
        // Frontmatter is opaque: skip the subtree entirely, no decoration ever originates from it.
        if (node.to <= fmEnd) return false;

        switch (node.name) {
          case "Image":
            imageDepth++;
            return;
          case "Link":
            if (imageDepth === 0 && node.from >= fmEnd) decorateLink(node.node);
            return;
          case "URL":
            if (imageDepth === 0 && node.from >= fmEnd
              && WEB_ADDRESS.test(doc.sliceString(node.from, Math.min(node.to, node.from + 8)))) {
              all.push(LINK.range(node.from, node.to));
            }
            return;
          case "ATXHeading1":
          case "ATXHeading2":
          case "ATXHeading3":
          case "ATXHeading4":
          case "ATXHeading5":
          case "ATXHeading6": {
            const mark = node.node.getChild("HeaderMark");
            if (mark) hideMark(mark, { trailingSpace: true });
            return;
          }
          case "Emphasis":
            all.push(EMPHASIS.range(node.from, node.to));
            return;
          case "StrongEmphasis":
            all.push(STRONG.range(node.from, node.to));
            return;
          case "EmphasisMark":
            hideMark(node.node);
            return;
          case "ListMark": {
            const to = hideMark(node.node, { trailingSpace: true });
            // A task item's checkbox takes the place of its bullet or number.
            if (isActiveAt(node.from) || node.node.nextSibling?.name === "Task") return;
            const written = doc.sliceString(node.from, node.to);
            const text = /^\d/.test(written) ? written : "•";
            const lineFrom = doc.lineAt(node.from).from;
            const earlier = listMarkerLines.get(lineFrom);
            if (earlier) earlier.text += ` ${text}`;
            else listMarkerLines.set(lineFrom, { from: node.from, to, text });
            return;
          }
          case "TaskMarker":
            if (!isActiveAt(node.from)) drawTaskBox(node.node);
            return;
          case "Blockquote": {
            blockquoteDepth++;
            const before = doc.sliceString(doc.lineAt(node.from).from, node.from);
            barMeetsMarker.push(
              barMeetsMarker.includes(true)
                || /(?:[-*+]|\d[.)])[ \t]/.test(before)
                || node.node.getChild("BulletList") !== null
                || node.node.getChild("OrderedList") !== null,
            );
            return;
          }
          case "QuoteMark": {
            const mark = node.node;
            hideMark(mark, { trailingSpace: true });
            const line = doc.lineAt(mark.from);
            const depth = Math.max(blockquoteLineDepth.get(line.from) ?? 0, blockquoteDepth);
            blockquoteLineDepth.set(line.from, depth);
            if (barMeetsMarker.includes(true)) outdentedBarLines.add(line.from);
            return;
          }
          default:
            return;
        }
      },
      leave(node) {
        if (node.name === "Image") imageDepth--;
        if (node.name !== "Blockquote") return;
        blockquoteDepth--;
        barMeetsMarker.pop();
      },
    });
  }

  for (const [lineFrom, depth] of blockquoteLineDepth) {
    const attributes: Record<string, string> = { "data-depth": String(depth) };
    if (outdentedBarLines.has(lineFrom)) attributes["data-bar-outdented"] = "true";
    all.push(Decoration.line({ class: "cm-blockquoteLine", attributes }).range(lineFrom));
  }

  const markers = Array.from(listMarkerLines.values(), ({ from, to, text }) =>
    listMarker(text).range(from, to),
  );
  return { all, hidden: joinAroundLinks(hidden, linkSyntax), markers };
}

/** Where every checkbox in the document is, including those outside the rendered range. */
function taskBoxPositions(state: EditorState): number[] {
  return buildStructural(state)
    .all.filter((range) => range.value.spec.widget instanceof TaskCheckboxWidget)
    .map((range) => range.from)
    .sort((a, b) => a - b);
}

/** A line that could hold a task item, up to its text; the group ends where its list marker starts. */
const TASK_LINE_START = /^([ \t>]*)(?:[-*+]|\d{1,9}[.)])[ \t]+\[[ xX]\][ \t]/;

/** Moves a cursor that a key or the pointer would leave inside a drawn task item's mark to the
 * item's text. `atomicRanges` alone does not: `Home` and a click beside the box both land between
 * the list marker and `[ ]`, where typing would stop the line being a task. */
const keepCursorOutOfTaskMarks = EditorState.transactionFilter.of((tr) => {
  if (!tr.selection || !tr.isUserEvent("select")) return tr;
  const { state } = tr;
  const revealed = state.field(revealAtCursorEnabledField) && displayModeAllowsMarkupReveal(state);
  if (!decorationsEnabled(state) || revealed) return tr;

  const outside = (pos: number) => {
    const line = state.doc.lineAt(pos);
    const match = TASK_LINE_START.exec(line.text);
    if (!match) return pos;
    const text = line.from + match[0].length;
    if (pos <= line.from + match[1].length || pos >= text) return pos;
    return syntaxTree(state).resolveInner(text - 2, 1).name === "TaskMarker" ? text : pos;
  };
  let moved = false;
  const ranges = state.selection.ranges.map((range) => {
    const anchor = outside(range.anchor);
    const head = outside(range.head);
    if (anchor === range.anchor && head === range.head) return range;
    moved = true;
    return EditorSelection.range(anchor, head);
  });
  return moved
    ? [tr, { selection: EditorSelection.create(ranges, state.selection.mainIndex), sequential: true }]
    : tr;
});

/** `Tab` from the text goes to the document's first checkbox, so that every one follows it in the
 * Tab order. The browser's own order would start at the cursor, and see only what is rendered. */
const tabToTaskBox = EditorView.domEventHandlers({
  keydown(event, view) {
    if (event.key !== "Tab" || event.shiftKey || event.ctrlKey || event.metaKey || event.altKey) return false;
    if (event.target !== view.contentDOM) return false;
    return focusTaskBox(view, taskBoxPositions, -1, 1);
  },
});

/** Joins link syntax to any hidden marker touching it (`[**`, `**](…)`), so that the cursor treats
 * the run as one unit and cannot stop between them. */
function joinAroundLinks(
  hidden: Range<Decoration>[],
  linkSyntax: ReadonlySet<Range<Decoration>>,
): Range<Decoration>[] {
  if (linkSyntax.size === 0) return hidden;
  const joined: { from: number; to: number; link: boolean }[] = [];
  for (const range of [...hidden].sort((a, b) => a.from - b.from || a.to - b.to)) {
    const link = linkSyntax.has(range);
    const last = joined[joined.length - 1];
    if (last && range.from <= last.to && (link || last.link)) {
      last.to = Math.max(last.to, range.to);
      last.link ||= link;
    } else joined.push({ from: range.from, to: range.to, link });
  }
  return joined.map(({ from, to }) => HIDDEN.range(from, to));
}

/** The decorations the view renders, list stand-ins aside: hidden/revealed markup marks,
 * emphasis/strong styling, and blockquote line decorations, walked over the whole document. See
 * `buildStructural` for the shared (optionally range-scoped) tree walk
 * `structuralDecorationsPlugin` uses for its viewport-scoped build. */
export function buildStructuralDecorations(state: EditorState): DecorationSet {
  return Decoration.set(buildStructural(state).all, true);
}

/**
 * The strict subset of `buildStructuralDecorations`'s output that is actually hidden — the exact
 * ranges `EditorView.atomicRanges` must treat as a single cursor-motion unit (SPIKE-3 residual:
 * arrow-key/click-based cursor movement across a hidden marker must be atomic; a hidden range's
 * *interior* positions must never be a landing spot). Ranges revealed by the active-line cursor are
 * ordinary visible text at that point and are deliberately excluded — there is nothing to skip over.
 */
export function buildAtomicMarkupRanges(state: EditorState): DecorationSet {
  return Decoration.set(buildStructural(state).hidden, true);
}

/** Whether `tr` could have changed the suppression hook's value — the one thing besides doc/active-
 * line/viewport changes that `buildStructural`'s output depends on, so `structuralDecorationsPlugin`'s
 * rebuild short-circuit below must also rebuild when it fires (a facet-only reconfigure carries no
 * doc change and may not move the caret). */
function revealSuppressionChanged(tr: Transaction): boolean {
  return tr.effects.some((effect) => effect.is(setRevealAtCursorEnabled));
}

/** `structuralDecorationsPlugin`'s value: the view-rendered set alongside the atomic-traversal subset
 * (SPIKE-3 residual) — computed together from one `buildStructural` walk so a transaction that needs
 * to rebuild one rebuilds both in the same viewport-scoped pass rather than walking the tree twice. */
interface StructuralDecorationState {
  /** Everything the view renders: hidden/revealed markup marks, emphasis/strong styling, blockquote
   * lines. Fed to `EditorView.decorations` via the plugin's `decorations` option. */
  view: DecorationSet;
  /** The exact hidden-marker ranges `EditorView.atomicRanges` (wired below) must treat as a single
   * cursor-motion unit — arrow-key/click-based movement across one must never land inside it. */
  atomic: DecorationSet;
  /** The list bullets and numbers, fed to `EditorView.outerDecorations`. */
  markers: DecorationSet;
}

/** Builds `StructuralDecorationState` scoped to `ranges` (defaults to the whole doc — see
 * `buildStructural`) from one shared tree walk. */
function computeStructuralDecorationState(
  state: EditorState,
  ranges?: readonly OffsetRange[],
): StructuralDecorationState {
  const { all, hidden, markers } = buildStructural(state, ranges);
  return {
    view: Decoration.set(all, true),
    atomic: Decoration.set(hidden, true),
    markers: Decoration.set(markers, true),
  };
}

/**
 * Whether `update` could have changed `buildStructural`'s output for `structuralDecorationsPlugin`:
 * a doc edit, a viewport move (scroll/resize — TD-13/SPIKE-3, the reason this is a `ViewPlugin` and
 * not the `StateField` #153 shipped), the active line changing, the reveal-suppression/view-mode
 * effects firing, or the syntax tree itself advancing (#391). A transaction that does none of these
 * — e.g. a same-line selection nudge with the viewport unchanged — leaves the previous decoration
 * sets in place, so the common keystroke/cursor path skips the rebuild exactly as the prior
 * `StateField.update` short-circuit did.
 *
 * The `syntaxTree` check (#391) is what makes a completed background parse visible: CM6's
 * `ParseWorker` (`@codemirror/language`) publishes a finished tree via a bare `Language.setState`
 * effect that trips none of the other gates — no doc change, no viewport move, no active-line move,
 * none of this module's own effects. Without it, a document whose initial parse was truncated by
 * `LanguageState.init`'s 20ms wall-clock budget (`Work.Apply`) stayed rendered as raw markup forever,
 * recovering only on the next unrelated edit/scroll/cross-line caret move. `syntaxTree()` returns
 * the tree the language field last *published*, so comparing it identity-wise across a transaction
 * is cheap (a field read, not a re-parse) and only actually differs when that field republishes —
 * rare on the keystroke path, so this does not defeat the SPIKE-3/TD-13 short-circuit that path
 * relies on (measured keystroke p95 <6.2ms) — see `tests/perf/structuralDecorationsViewport.perf.test.ts`.
 */
function structuralInputsChanged(update: ViewUpdate): boolean {
  if (update.docChanged || update.viewportChanged) return true;
  if (activeLineNumber(update.startState) !== activeLineNumber(update.state)) return true;
  if (syntaxTree(update.startState) !== syntaxTree(update.state)) return true;
  if (update.startState.facet(trackedChangeSpans) !== update.state.facet(trackedChangeSpans)) return true;
  if (update.startState.facet(trackedChangeHiddenSpans) !== update.state.facet(trackedChangeHiddenSpans)) return true;
  if (update.startState.readOnly !== update.state.readOnly) return true;
  return update.transactions.some((tr) => revealSuppressionChanged(tr) || viewModeChanged(tr));
}

/**
 * The live decoration layer: a `ViewPlugin`, not a `StateField` (migrated from #153's `StateField` —
 * TD-13/SPIKE-3, #216). A `StateField` only ever sees `EditorState`, which has no notion of "what's
 * currently on screen", so #153's version had to walk the *entire* syntax tree on every rebuild —
 * O(doc) on the keystroke path regardless of document size, inheriting none of SPIKE-3's
 * viewport-scoped guarantee (measured keystroke p95 <6.2ms). A `ViewPlugin` is constructed with (and
 * `update`d alongside) the live `EditorView`, so it can read `view.visibleRanges` and hand
 * `buildStructural` only the on-screen offset spans — rebuild cost is now bounded by what's rendered,
 * not by document length. `structuralInputsChanged` gates the rebuild exactly as the old
 * `StateField.update` short-circuit did, plus the new `viewportChanged` trigger a scroll/resize needs.
 */
class StructuralDecorationsPluginValue {
  view: DecorationSet;
  atomic: DecorationSet;
  markers: DecorationSet;

  constructor(editorView: EditorView) {
    const state = computeStructuralDecorationState(editorView.state, editorView.visibleRanges);
    this.view = state.view;
    this.atomic = state.atomic;
    this.markers = state.markers;
  }

  update(update: ViewUpdate) {
    if (!structuralInputsChanged(update)) return;
    const state = computeStructuralDecorationState(update.state, update.view.visibleRanges);
    this.view = state.view;
    this.atomic = state.atomic;
    this.markers = state.markers;
  }
}

export const structuralDecorationsPlugin = ViewPlugin.fromClass(StructuralDecorationsPluginValue, {
  decorations: (plugin) => plugin.view,
});

/** CSS for structural projection classes — rich-view heading typography, italic/bold text, a
 * quote-style left border whose indent grows with nesting depth, and the hidden↔revealed markup
 * transition (SPIKE-3 "reveal-pop reflow" residual). Heading selectors follow view-mode state from
 * the editor root, so Markdown/source view inherits body typography while keeping every source byte
 * visible. Final reveal-transition feel remains the owner hands-on check SPIKE-3 flags as a residual
 * headless tests cannot close. */
const structuralTheme = EditorView.baseTheme({
  '&:not([data-emend-source-view="true"]) .cm-heading1': {
    fontSize: "1.8em",
    fontWeight: "bold",
  },
  '&:not([data-emend-source-view="true"]) .cm-heading2': {
    fontSize: "1.5em",
    fontWeight: "bold",
  },
  '&:not([data-emend-source-view="true"]) .cm-heading3': {
    fontSize: "1.3em",
    fontWeight: "bold",
  },
  '&:not([data-emend-source-view="true"]) .cm-heading4': {
    fontSize: "1.15em",
    fontWeight: "bold",
  },
  '&:not([data-emend-source-view="true"]) .cm-heading5': {
    fontSize: "1.05em",
    fontWeight: "bold",
  },
  '&:not([data-emend-source-view="true"]) .cm-heading6': {
    fontSize: "1em",
    fontWeight: "bold",
  },
  ".cm-frontmatterFold": {
    appearance: "none",
    display: "inline-flex",
    alignItems: "center",
    gap: "6px",
    margin: "2px 0 8px",
    padding: "4px 9px",
    backgroundColor: "var(--color-frontmatter-fold-bg)",
    color: "var(--color-frontmatter-fold-fg)",
    font: '500 12px/1.4 "IBM Plex Sans", sans-serif',
    cursor: "pointer",
  },
  '.cm-frontmatterFold[data-platform="win"]': {
    border: "1px solid var(--color-frontmatter-fold-win-border)",
    borderRadius: "6px",
    boxShadow: "none",
  },
  '.cm-frontmatterFold[data-platform="mac"]': {
    border: "none",
    borderRadius: "7px",
    boxShadow: "0 0 0 1px var(--color-frontmatter-fold-mac-border)",
  },
  ".cm-frontmatterFold:hover": { color: "var(--color-frontmatter-fold-hover-fg)" },
  ".cm-frontmatterFold:focus-visible": {
    outline: "2px solid var(--color-frontmatter-fold-accent)",
    outlineOffset: "2px",
  },
  ".cm-frontmatterFold-disclosure": {
    width: "0",
    height: "0",
    borderTop: "4px solid transparent",
    borderBottom: "4px solid transparent",
    borderLeft: "5px solid currentColor",
    transition: "transform 100ms ease-out",
  },
  '.cm-frontmatterFold[aria-expanded="true"] .cm-frontmatterFold-disclosure': {
    transform: "rotate(90deg)",
  },
  ".cm-emphasis": { fontStyle: "italic" },
  ".cm-strong": { fontWeight: "bold" },
  ".cm-link": { color: "var(--color-editor-link)" },
  ".cm-markupHidden, .cm-markupRevealed": {
    display: "inline-block",
    overflow: "hidden",
    verticalAlign: "top",
    transition: "max-width 120ms ease-out, opacity 100ms ease-out",
  },
  ".cm-markupHidden": { maxWidth: "0px", opacity: "0", whiteSpace: "pre" },
  ".cm-markupRevealed": { maxWidth: "12ch", opacity: "1" },
  ".cm-listMarker": { position: "relative" },
  ".cm-listMarker::before": {
    content: "attr(data-marker)",
    // No `top`: the static position keeps the marker on the line's own baseline.
    position: "absolute",
    right: "0",
    marginRight: "0.35em",
    whiteSpace: "pre",
  },
  // A display mode that collapses a tracked change nests a second hidden span around the marker.
  ".cm-listMarker:has(.cm-markupHidden .cm-markupHidden)::before": { display: "none" },
  ".cm-blockquoteLine": {
    borderLeft: "3px solid #a0a0a0",
    paddingLeft: "0.6em",
    color: "#666",
  },
  '.cm-blockquoteLine[data-depth="2"]': { paddingLeft: "1.2em" },
  '.cm-blockquoteLine[data-depth="3"]': { paddingLeft: "1.8em" },
  // The bar is redrawn further left, clear of the markers; the text does not move.
  ".cm-blockquoteLine[data-bar-outdented]": { position: "relative", borderLeftColor: "transparent" },
  ".cm-blockquoteLine[data-bar-outdented]::after": {
    content: '""',
    position: "absolute",
    top: "0",
    bottom: "0",
    // Further left still for a long number: its reach, less the quote's padding, plus the bar.
    left: "min(-2em, 0.6em - var(--list-marker-reach, 0px) - 3px)",
    borderLeft: "3px solid #a0a0a0",
  },
});

/**
 * The exact frontmatter state/filter/decoration sub-bundle. Kept composable so its malformed-file
 * state-update cost can be benchmarked independently of Lezer's own unclosed-block parse cost.
 */
export function frontmatterFoldExtensions(
  platform: StructuralEditorPlatform = isMac ? "mac" : "win",
): Extension[] {
  return [
    frontmatterRangeField,
    structuralEditorPlatform.of(platform),
    frontmatterExpandedField,
    protectCollapsedFrontmatter,
    frontmatterFoldDecorationsField,
    EditorView.atomicRanges.of((view) => view.state.field(frontmatterFoldDecorationsField).atomic),
  ];
}

/**
 * The full structural-markdown extension bundle `editor/` wires into a document's `EditorState`:
 * the `@lezer/markdown` (GFM) language (so `syntaxTree`/`syntaxHighlighting` have something to read),
 * the heading `HighlightStyle`, this module's marker-hiding/emphasis/list/blockquote decorations
 * (the viewport-scoped `structuralDecorationsPlugin`), the reveal-suppression hook's field, the
 * atomic-hidden-marker `EditorView.atomicRanges` wiring (P2a-4/SPIKE-3), and the CSS they rely on.
 * `view.plugin()` can return `undefined` for a state momentarily without a mounted view (e.g. between
 * `EditorState.create` and the first `new EditorView`); `atomicRanges` falls back to `Decoration.none`
 * for that instant rather than throwing.
 */
export function structuralMarkdownExtensions(
  platform: StructuralEditorPlatform = isMac ? "mac" : "win",
): Extension[] {
  return [
    markdownLanguage.extension,
    syntaxHighlighting(headingHighlightStyle),
    revealAtCursorEnabledField,
    ...frontmatterFoldExtensions(platform),
    definitionCandidatesField,
    structuralDecorationsPlugin,
    listLinesField,
    listMarkerRoom,
    EditorView.outerDecorations.of(
      (view) => view.plugin(structuralDecorationsPlugin)?.markers ?? Decoration.none,
    ),
    EditorView.atomicRanges.of((view) => view.plugin(structuralDecorationsPlugin)?.atomic ?? Decoration.none),
    structuralTheme,
    taskCheckboxTheme,
    tabToTaskBox,
    keepCursorOutOfTaskMarks,
  ];
}
