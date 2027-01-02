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
import type { SyntaxNode } from "@lezer/common";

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
  changes: readonly Span[];
  /** Whether the display mode shows both sides of a change, so that none may be hidden (All). */
  showsChanges: boolean;
}

/** Where the drawing of code goes. */
export interface CodeOutput {
  all: Range<Decoration>[];
  /** Collapses a run of syntax. */
  hide(from: number, to: number): void;
  /** One box per code block, keyed by where it starts. */
  wrappers: Map<number, Range<BlockWrapper>>;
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

export function drawInlineCode(node: SyntaxNode, context: CodeContext, out: CodeOutput): void {
  const [open, close] = node.getChildren("CodeMark");
  if (!open || !close) return;
  const revealed = context.reveal && context.head >= node.from && context.head <= node.to;
  const shown = revealed || (context.showsChanges && partlyCovered(context, node, [open, close]));
  out.all.push(shown ? INLINE_CODE.range(node.from, node.to) : INLINE_CODE.range(open.to, close.from));
  if (shown) return;
  out.hide(open.from, open.to);
  out.hide(close.from, close.to);
}

/** Draws a fenced or indented code block, as far as it falls inside `scope`. */
export function drawCodeBlock(node: SyntaxNode, scope: Span, context: CodeContext, out: CodeOutput): void {
  const { doc } = context;
  // A change that starts outside the block and ends inside it holds what the parser took for the
  // opening fence, such as the `` ```++} `` that closes an inserted block. That is no block to draw.
  if (context.changes.some((c) => c.from < node.from && c.to > node.from && c.to < node.to)) return;

  const first = doc.lineAt(node.from);
  const last = doc.lineAt(node.to);
  const [open, close] = node.name === "FencedCode" ? node.getChildren("CodeMark") : [];
  // Each fence with the rest of its line, which for the opening one names the language.
  const fences = [open, close].flatMap((mark) => (mark ? [{ from: mark.from, to: doc.lineAt(mark.from).to }] : []));
  const head = doc.lineAt(context.head).number;
  const shown = (context.reveal && head >= first.number && head <= last.number)
    || (context.showsChanges && partlyCovered(context, node, fences));

  const hiddenFences = new Map<number, Decoration>();
  if (!shown) {
    for (const [index, fence] of fences.entries()) {
      out.hide(fence.from, fence.to);
      const line = doc.lineAt(fence.from);
      // A line that also carries a list marker keeps its height, so that the marker shows.
      if (/^[ \t>]*$/.test(doc.sliceString(line.from, fence.from))) {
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
  if (info && !partlyCovered(context, node, [info])) {
    const language = /^[^\s{}]+/.exec(doc.sliceString(info.from, info.to))?.[0];
    if (language) attributes["data-language"] = language;
  }
  // A hidden fence line is the box's padding on that side; without one the box pads itself.
  if (!hiddenFences.has(first.from)) attributes["data-pad-top"] = "true";
  if (!close || !hiddenFences.has(doc.lineAt(close.from).from)) attributes["data-pad-bottom"] = "true";
  out.wrappers.set(
    first.from,
    BlockWrapper.create({ tagName: CODE_BLOCK_TAG, attributes }).range(first.from, last.to),
  );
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
