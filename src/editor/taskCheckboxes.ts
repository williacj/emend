// ABOUTME: The checkbox the formatted view draws for a task item's `[ ]` or `[x]` (FR-ED-1/FR-ED-4,
// ABOUTME: ux-design §2, `17c`): its name, its tick as a one-character edit, and its keyboard route.
import { isolateHistory } from "@codemirror/commands";
import { forceParsing } from "@codemirror/language";
import { type EditorState } from "@codemirror/state";
import { EditorView, runScopeHandlers, WidgetType } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";

/** What a tick writes between the brackets, by what is written there now. */
const TOGGLED: Record<string, string> = { "[ ]": "x", "[x]": " ", "[X]": " " };

/** Syntax inside an item's text that the formatted view does not show, so its name leaves it out. */
const UNSPOKEN = new Set([
  "CodeMark",
  "EmphasisMark",
  "LinkLabel",
  "LinkMark",
  "LinkTitle",
  "QuoteMark",
  "StrikethroughMark",
  "TaskMarker",
]);

interface Span {
  from: number;
  to: number;
}

/** A task item's text as the formatted view reads it: no Markdown syntax, and nothing the display
 * mode hides (`hidden`). */
export function taskName(state: EditorState, task: SyntaxNode, hidden: readonly Span[]): string {
  const skipped = hidden.filter((span) => span.from < task.to && span.to > task.from);
  const visit = (node: SyntaxNode) => {
    if (
      UNSPOKEN.has(node.name) ||
      (node.name === "URL" && (node.parent?.name === "Link" || node.parent?.name === "Image"))
    ) {
      skipped.push({ from: node.from, to: node.to });
      return;
    }
    if (node.name === "Escape") skipped.push({ from: node.from, to: node.from + 1 });
    for (let child = node.firstChild; child; child = child.nextSibling) visit(child);
  };
  visit(task);
  let text = "";
  let from = task.from;
  for (const span of skipped.sort((a, b) => a.from - b.from)) {
    if (span.from > from) text += state.doc.sliceString(from, span.from);
    from = Math.max(from, span.to);
  }
  if (task.to > from) text += state.doc.sliceString(from, task.to);
  return text.replace(/\s+/g, " ").trim() || "Task with no text";
}

/** The start of each checkbox the document draws, on screen or not, in document order. */
export type TaskBoxPositions = (state: EditorState) => number[];

const INPUT = "cm-taskBox-input";

/** Moves focus to the next checkbox after `from` (or before it), scrolling it into the rendered
 * range first. Returns false where there is none, which leaves the key to the browser. */
export function focusTaskBox(
  view: EditorView,
  positions: TaskBoxPositions,
  from: number,
  step: 1 | -1,
): boolean {
  if (view.state.readOnly) return false;
  forceParsing(view, view.state.doc.length, 200);
  const all = positions(view.state);
  const target = step === 1
    ? all.find((position) => position > from)
    : all.reverse().find((position) => position < from);
  if (target === undefined) return false;
  view.dispatch({ effects: EditorView.scrollIntoView(target) });
  const box = Array.from(view.contentDOM.querySelectorAll<HTMLInputElement>(`.${INPUT}`)).find(
    (input) => view.posAtDOM(input.parentElement!) === target,
  );
  box?.focus();
  return box !== undefined;
}

/** Ticks or unticks the item whose mark starts at `from`, as one undo step of its own that changes
 * the character between the brackets and leaves the selection where it was. */
function toggleTask(view: EditorView, from: number): void {
  const insert = TOGGLED[view.state.doc.sliceString(from, from + 3)];
  if (view.state.readOnly || insert === undefined) return;
  view.dispatch({
    changes: { from: from + 1, to: from + 2, insert },
    userEvent: "input.task",
    annotations: isolateHistory.of("full"),
  });
}

let explanations = 0;

export class TaskCheckboxWidget extends WidgetType {
  constructor(
    readonly ticked: boolean,
    readonly locked: boolean,
    readonly explanation: string | null,
    readonly name: string,
    readonly positions: TaskBoxPositions,
  ) {
    super();
  }

  eq(other: TaskCheckboxWidget): boolean {
    return other.ticked === this.ticked && other.locked === this.locked
      && other.explanation === this.explanation && other.name === this.name;
  }

  toDOM(view: EditorView): HTMLElement {
    const box = document.createElement("span");
    box.className = "cm-taskBox";
    const input = document.createElement("input");
    input.type = "checkbox";
    input.className = INPUT;
    // WebKit leaves a checkbox out of the Tab order unless it says it belongs there.
    input.tabIndex = 0;
    box.append(input);
    // A press must not move the cursor, or take focus from where it is.
    box.addEventListener("mousedown", (event) => event.preventDefault());
    // A click and `Space` on the focused box both arrive here.
    input.addEventListener("click", () => {
      const from = view.posAtDOM(box);
      toggleTask(view, from);
      input.checked = view.state.doc.sliceString(from + 1, from + 2) !== " ";
    });
    input.addEventListener("keydown", (event) => {
      if (event.key === "Tab" && !event.ctrlKey && !event.metaKey && !event.altKey) {
        const step = event.shiftKey ? -1 : 1;
        if (focusTaskBox(view, this.positions, view.posAtDOM(box), step)) event.preventDefault();
        return;
      }
      // Undo, redo, save and the other shortcuts work with focus on a box as they do in the text.
      if ((event.ctrlKey || event.metaKey) && runScopeHandlers(view, event, "editor")) {
        event.preventDefault();
        // Undo can scroll to the cursor, far enough that this box is no longer rendered.
        if (!input.isConnected) view.focus();
      }
    });
    this.updateDOM(box);
    return box;
  }

  /** Redraws in place, so that a box keeps focus through its own tick. */
  updateDOM(box: HTMLElement): boolean {
    const input = box.querySelector("input")!;
    input.checked = this.ticked;
    input.disabled = this.locked;
    input.setAttribute("aria-label", this.name);
    let tip = box.querySelector<HTMLElement>('[role="tooltip"]');
    if (this.explanation === null) {
      tip?.remove();
      input.removeAttribute("aria-describedby");
      return true;
    }
    if (!tip) {
      tip = document.createElement("span");
      tip.className = "cm-taskBox-tip";
      tip.setAttribute("role", "tooltip");
      tip.id = `cm-taskBox-tip-${++explanations}`;
      box.append(tip);
    }
    tip.textContent = this.explanation;
    input.setAttribute("aria-describedby", tip.id);
    return true;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

const tick = (colour: string) =>
  `url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 14 14'%3E%3Cpath d='M3 7.2 5.8 10 11 4.2' fill='none' stroke='%23${colour}' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'/%3E%3C/svg%3E")`;

/** `17c`. The colours are `styles.css`'s; the box hangs left of its item's text, where a list's
 * bullet hangs, so that wrapped lines align under the text. */
export const taskCheckboxTheme = EditorView.baseTheme({
  ".cm-taskBox": {
    display: "inline-block",
    position: "relative",
    width: "0",
    height: "1lh",
    verticalAlign: "top",
  },
  [`.${INPUT}`]: {
    appearance: "none",
    WebkitAppearance: "none",
    position: "absolute",
    right: "10px",
    top: "calc(50% - 8px)",
    boxSizing: "border-box",
    width: "16px",
    height: "16px",
    margin: "0",
    border: "1.5px solid var(--color-task-edge)",
    borderRadius: "4px",
    backgroundColor: "var(--color-task-fill)",
    backgroundPosition: "center",
    backgroundSize: "14px 14px",
    cursor: "pointer",
  },
  [`.${INPUT}:checked`]: {
    borderColor: "var(--color-task-accent)",
    backgroundColor: "var(--color-task-accent)",
    backgroundImage: tick("FFFFFF"),
  },
  [`&dark .${INPUT}:checked`]: { backgroundImage: tick("10131A") },
  [`.${INPUT}:enabled:hover`]: { borderColor: "var(--color-task-hover-edge)" },
  // A ticked box keeps its accent fill under the pointer, so that the tick stays visible.
  [`.${INPUT}:enabled:not(:checked):hover`]: { backgroundColor: "var(--color-task-hover-fill)" },
  [`.${INPUT}:focus-visible`]: {
    outline: "2px solid var(--color-task-accent)",
    outlineOffset: "2px",
  },
  [`.${INPUT}:disabled`]: {
    borderColor: "var(--color-task-locked-edge)",
    backgroundColor: "var(--color-task-locked-fill)",
    cursor: "default",
  },
  [`.${INPUT}:disabled:checked`]: { backgroundColor: "var(--color-task-locked-ticked)" },
  [`&dark .${INPUT}:disabled:checked`]: { backgroundImage: tick("1E1F22") },
  ".cm-taskBox-tip": {
    display: "none",
    position: "absolute",
    // Starts at the box's left edge, just under it.
    left: "-26px",
    top: "calc(50% + 14px)",
    zIndex: "10",
    padding: "6px 9px",
    borderRadius: "6px",
    backgroundColor: "var(--color-task-tip-bg)",
    color: "var(--color-task-tip-fg)",
    font: '400 11.5px/1.4 "IBM Plex Sans", sans-serif',
    boxShadow: "0 6px 18px rgba(31, 29, 26, 0.14)",
    whiteSpace: "nowrap",
  },
  ".cm-taskBox:hover .cm-taskBox-tip": { display: "block" },
});
