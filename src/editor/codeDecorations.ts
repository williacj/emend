// ABOUTME: Code in the formatted view (FR-ED-1/TD-2, docs/design 17b): which backticks and fences are
// ABOUTME: hidden, the box a code block is drawn in, and its sideways scroll. Reads only, never edits.
import { cursorLineEnd, cursorLineStart, selectLineEnd, selectLineStart } from "@codemirror/commands";
import { Prec, type Range, type Text } from "@codemirror/state";
import {
  BlockWrapper,
  type Command,
  Decoration,
  EditorView,
  keymap,
  type Rect,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import type { SyntaxNode, Tree } from "@lezer/common";
import { type CodeSource, codeSource, type Resolution, type TrackedSpan } from "./codeSource";

interface Span {
  from: number;
  to: number;
}

/** What the drawing of code depends on, besides the syntax tree. */
export interface CodeContext {
  doc: Text;
  /** The cursor. */
  head: number;
  /** Whether the reveal preference is on and the display mode lets it take effect. */
  reveal: boolean;
  /** The live tracked changes, whatever the display mode. */
  changes: readonly TrackedSpan[];
  /** Which sides of a change the display mode shows. In All, none of a change may be hidden. */
  resolution: Resolution;
  /** The parse of the document as it is written. */
  tree: Tree;
}

/** Where the drawing of code goes. */
export interface CodeOutput {
  all: Range<Decoration>[];
  /** Collapses a run of syntax. */
  hide(from: number, to: number): void;
  /** One box per code block, keyed by where it starts. */
  boxes: Map<number, Box>;
}

interface Box {
  to: number;
  attributes: Record<string, string>;
}

const INLINE_CODE = Decoration.mark({ class: "cm-inlineCode" });
const CODE_LINE = Decoration.line({ class: "cm-codeLine" });
const OPENING_FENCE = Decoration.line({ class: "cm-codeFence cm-codeFence-open" });
const CLOSING_FENCE = Decoration.line({ class: "cm-codeFence cm-codeFence-close" });

const overlaps = (a: Span, b: Span) => a.from < b.to && a.to > b.from;
const holds = (a: Span, b: Span) => a.from <= b.from && a.to >= b.to;

/** Whether a change partly covers one of `syntax`, which is part of `code`. A change holding all of
 * `code` leaves it intact, so it reads as code inside the redline. */
function partlyCovered(context: CodeContext, code: Span, syntax: readonly Span[]): boolean {
  return context.changes.some((change) => !holds(change, code) && syntax.some((part) => overlaps(change, part)));
}

/** Draws the inline code and code blocks that fall inside `scope` and start at `after` or later. */
export function drawCode(scope: Span, after: number, context: CodeContext, out: CodeOutput): void {
  const source = codeSource(context.doc, context.tree, context.changes, context.resolution);
  source.tree.iterate({
    from: source.of(scope.from),
    to: source.of(scope.to),
    enter(node) {
      // The top node holds everything, frontmatter included.
      if (node.type.isTop) return;
      if (source.at(node.to, -1) <= after) return false;
      if (source.at(node.from, 1) < after) return;
      if (node.name === "InlineCode") drawInlineCode(node.node, source, context, out);
      else if (node.name === "FencedCode" || node.name === "CodeBlock") {
        drawCodeBlock(node.node, source, scope, context, out);
      }
    },
  });
}

const spanOf = (node: Span, source: CodeSource): Span =>
  ({ from: source.at(node.from, 1), to: source.at(node.to, -1) });

function drawInlineCode(node: SyntaxNode, source: CodeSource, context: CodeContext, out: CodeOutput): void {
  const marks = node.getChildren("CodeMark").map((mark) => spanOf(mark, source));
  const [open, close] = marks;
  if (!open || !close) return;
  const code = spanOf(node, source);
  const revealed = context.reveal && context.head >= code.from && context.head <= code.to;
  const shown = revealed || (context.resolution === "normal" && partlyCovered(context, code, marks));
  out.all.push(shown ? INLINE_CODE.range(code.from, code.to) : INLINE_CODE.range(open.to, close.from));
  if (shown) return;
  out.hide(open.from, open.to);
  out.hide(close.from, close.to);
}

/** Draws a fenced or indented code block, as far as it falls inside `scope`. */
function drawCodeBlock(
  node: SyntaxNode,
  source: CodeSource,
  scope: Span,
  context: CodeContext,
  out: CodeOutput,
): void {
  const { doc } = context;
  const code = spanOf(node, source);
  const first = doc.lineAt(code.from);
  const last = doc.lineAt(code.to);
  // Each fence with the rest of its line, which for the opening one names the language.
  const marks = node.name === "FencedCode" ? node.getChildren("CodeMark").slice(0, 2) : [];
  const fences = marks.map((mark) => {
    const line = source.text.lineAt(mark.from);
    return {
      from: source.at(mark.from, 1),
      to: source.at(line.to, -1),
      // Only list and quote syntax comes before it.
      alone: /^[ \t>]*$/.test(source.text.sliceString(line.from, mark.from)),
    };
  });
  const head = doc.lineAt(context.head).number;
  const shown = (context.reveal && head >= first.number && head <= last.number)
    || (context.resolution === "normal" && partlyCovered(context, code, fences));

  const hiddenFences = new Map<number, Decoration>();
  if (!shown) {
    for (const [index, fence] of fences.entries()) {
      out.hide(fence.from, fence.to);
      const line = doc.lineAt(fence.from);
      // A line that also carries a list marker, or the other side of a change, keeps its height.
      if (fence.alone && !source.breaks.some((pos) => pos >= line.from && pos <= line.to)) {
        hiddenFences.set(line.from, index === 0 ? OPENING_FENCE : CLOSING_FENCE);
      }
    }
  }

  const end = Math.min(last.to, scope.to);
  for (let pos = Math.max(first.from, scope.from); pos <= end;) {
    const line = doc.lineAt(pos);
    out.all.push(CODE_LINE.range(line.from));
    const fence = hiddenFences.get(line.from);
    if (fence) out.all.push(fence.range(line.from));
    pos = line.to + 1;
  }

  const attributes: Record<string, string> = { class: "cm-codeBlock" };
  const info = node.name === "FencedCode" ? node.getChild("CodeInfo") : null;
  if (info && !(context.resolution === "normal" && partlyCovered(context, code, [spanOf(info, source)]))) {
    const language = /^[^\s{}]+/.exec(source.text.sliceString(info.from, info.to))?.[0];
    if (language) attributes["data-language"] = language;
  }
  // A hidden fence line is the box's padding on that side; without one the box pads itself.
  if (!hiddenFences.has(first.from)) attributes["data-pad-top"] = "true";
  if (fences.length < 2 || !hiddenFences.has(doc.lineAt(fences[1].from).from)) {
    attributes["data-pad-bottom"] = "true";
  }
  out.boxes.set(first.from, { to: last.to, attributes });
}

/** The boxes as block wrappers. Blocks sharing a line, as the two sides of a change can, share one. */
export function codeBoxes(boxes: ReadonlyMap<number, Box>): Range<BlockWrapper>[] {
  const joined: (Box & { from: number })[] = [];
  for (const [from, box] of [...boxes].sort(([a], [b]) => a - b)) {
    const previous = joined[joined.length - 1];
    if (previous && from <= previous.to) {
      previous.to = Math.max(previous.to, box.to);
      delete previous.attributes["data-pad-bottom"];
      if (box.attributes["data-pad-bottom"]) previous.attributes["data-pad-bottom"] = "true";
    } else joined.push({ from, to: box.to, attributes: { ...box.attributes } });
  }
  return joined.map(({ from, to, attributes }) =>
    BlockWrapper.create({ tagName: CODE_BLOCK_TAG, attributes }).range(from, to));
}

const CODE_BLOCK_TAG = "emend-code-block";
interface CodeBlockElement extends HTMLElement {
  markCut(): void;
  follow(cursor: Rect): void;
}
/** The room the cursor keeps from each edge of a scrolled block: the padding, and the fade. */
const LEFT_MARGIN = 14;
const RIGHT_MARGIN = 28;

const SHADOW = `<style>
  .scroll { overflow-x: auto; overflow-y: hidden; }
  .scroll::-webkit-scrollbar { height: 5px; }
  .scroll::-webkit-scrollbar-track {
    margin: 0 14px; border-radius: 3px; background: var(--color-editor-code-block-border);
  }
  .scroll::-webkit-scrollbar-thumb { border-radius: 3px; background: var(--color-editor-code-label); }
  .fade {
    display: none; position: absolute; top: 0; bottom: 5px; right: 0; width: 28px; pointer-events: none;
    border-radius: 0 6px 0 0;
    background: linear-gradient(90deg, transparent, var(--color-editor-code-block-bg));
  }
  .fade.cut { display: block; }
</style><div class="scroll"><slot></slot></div><div class="fade" aria-hidden="true"></div>`;

/** Defines the element of one code block's box. Its lines scroll sideways inside a shadow root: the
 * editor watches its own DOM and would undo any mark made on it, and the fade must not scroll with
 * the text. */
function defineCodeBlock() {
  class Box extends HTMLElement implements CodeBlockElement {
    private readonly scroller: HTMLElement;
    private readonly fade: HTMLElement;
    private readonly resizes = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => this.markCut());

    constructor() {
      super();
      const root = this.attachShadow({ mode: "open" });
      root.innerHTML = SHADOW;
      this.scroller = root.querySelector<HTMLElement>(".scroll")!;
      this.fade = root.querySelector<HTMLElement>(".fade")!;
      this.scroller.addEventListener("scroll", () => this.markCut());
    }

    connectedCallback() {
      this.resizes?.observe(this);
    }

    disconnectedCallback() {
      this.resizes?.disconnect();
    }

    /** Shows the fade while there is more text past the right edge. */
    markCut() {
      const { scrollWidth, clientWidth, scrollLeft } = this.scroller;
      this.fade.classList.toggle("cut", scrollWidth - clientWidth - scrollLeft > 1);
    }

    /** Scrolls sideways as far as it takes to bring the cursor into view. */
    follow(cursor: Rect) {
      const box = this.scroller.getBoundingClientRect();
      const before = cursor.left - (box.left + LEFT_MARGIN);
      const after = cursor.right - (box.right - RIGHT_MARGIN);
      if (before < 0) this.scroller.scrollLeft += before;
      else if (after > 0) this.scroller.scrollLeft += after;
    }
  }

  customElements.define(CODE_BLOCK_TAG, Box);
}

if (typeof customElements !== "undefined" && !customElements.get(CODE_BLOCK_TAG)) defineCodeBlock();

/** The box holding the cursor, if it is in a code block. */
function blockAtCursor(view: EditorView): CodeBlockElement | null {
  const at = view.domAtPos(view.state.selection.main.head).node;
  return (at instanceof Element ? at : at.parentElement)?.closest<CodeBlockElement>(CODE_BLOCK_TAG) ?? null;
}

const inCodeBlock = (command: Command): Command => (view) => blockAtCursor(view) !== null && command(view);

/** The editor takes a line's ends to be where it wraps, which for a line that scrolls instead is the
 * edge of what is showing. Inside a code block, Home and End go to the ends of the line itself. */
export const codeKeymap = Prec.high(keymap.of([
  { key: "Home", run: inCodeBlock(cursorLineStart), shift: inCodeBlock(selectLineStart) },
  { key: "End", run: inCodeBlock(cursorLineEnd), shift: inCodeBlock(selectLineEnd) },
  { mac: "Cmd-ArrowLeft", run: inCodeBlock(cursorLineStart), shift: inCodeBlock(selectLineStart) },
  { mac: "Cmd-ArrowRight", run: inCodeBlock(cursorLineEnd), shift: inCodeBlock(selectLineEnd) },
]));

/** The editor scrolls only its own scroller to the cursor, so this brings it into view inside a code
 * block, and keeps each block's fade right as its text changes. */
export const codeBlockScroll = ViewPlugin.fromClass(class {
  update(update: ViewUpdate) {
    const moved = update.selectionSet || update.docChanged;
    if (!moved && !update.viewportChanged && !update.geometryChanged) return;
    update.view.requestMeasure({
      key: this,
      read: (view) => {
        const blocks = Array.from(view.contentDOM.querySelectorAll<CodeBlockElement>(CODE_BLOCK_TAG));
        if (!moved || blocks.length === 0) return { blocks };
        const { head, assoc } = view.state.selection.main;
        const block = blockAtCursor(view);
        return { blocks, block, cursor: block ? view.coordsAtPos(head, assoc || 1) : null };
      },
      write: ({ blocks, block, cursor }) => {
        if (block && cursor) block.follow(cursor);
        for (const each of blocks) each.markCut();
      },
    });
  }
});

/** 17b. A box's lines never wrap, and grow with their text so that its padding follows it. */
export const codeTheme = EditorView.baseTheme({
  ".cm-inlineCode": {
    font: '400 13.5px/1 "IBM Plex Mono", monospace',
    padding: "2px 5px",
    borderRadius: "4px",
    color: "var(--color-editor-code-fg)",
    backgroundColor: "var(--color-editor-inline-code-bg)",
  },
  ".cm-link .cm-inlineCode": { color: "var(--color-editor-link)" },
  // The fill would cover a change's own, which must stay visible.
  ".cm-redlineInsert .cm-inlineCode, .cm-redlineDelete .cm-inlineCode": {
    color: "inherit",
    backgroundColor: "transparent",
  },
  ".cm-codeBlock": {
    display: "block",
    position: "relative",
    // A long line must scroll inside the box rather than widen the column.
    contain: "inline-size",
    margin: "0 2px 0 6px",
    border: "1px solid var(--color-editor-code-block-border)",
    borderRadius: "6px",
    backgroundColor: "var(--color-editor-code-block-bg)",
  },
  ".cm-codeBlock[data-pad-top]": { paddingTop: "12px" },
  ".cm-codeBlock[data-pad-top][data-language]": { paddingTop: "24px" },
  ".cm-codeBlock[data-pad-bottom]": { paddingBottom: "12px" },
  ".cm-codeBlock[data-language]::before": {
    content: "attr(data-language)",
    position: "absolute",
    zIndex: "2",
    top: "6px",
    right: "10px",
    paddingLeft: "6px",
    font: '500 10.5px "IBM Plex Mono", monospace',
    letterSpacing: ".04em",
    color: "var(--color-editor-code-label)",
    backgroundColor: "var(--color-editor-code-block-bg)",
  },
  ".cm-codeBlock .cm-line.cm-codeLine": {
    // Not positioned, so that the comment icons beyond the box are not clipped by its scroll.
    position: "static",
    boxSizing: "border-box",
    width: "max-content",
    minWidth: "100%",
    padding: "0 14px",
    font: '400 13px/1.6 "IBM Plex Mono", monospace',
    color: "var(--color-editor-code-fg)",
    whiteSpace: "pre",
    wordBreak: "normal",
    overflowWrap: "normal",
  },
  ".cm-codeBlock .cm-line.cm-codeFence": { height: "12px", lineHeight: "12px" },
  ".cm-codeBlock[data-language] .cm-line.cm-codeFence-open": { height: "24px", lineHeight: "24px" },
  // An icon's offset is measured from its line, which here is not its containing block.
  ".cm-codeBlock .cm-commentGutterIcon": { top: "auto !important", marginTop: "var(--comment-icon-top)" },
});
