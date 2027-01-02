// ABOUTME: Opening a link from the formatted view (FR-ED-1, `17f`): Ctrl/Cmd+click, the hover tip and
// ABOUTME: the held-modifier look. It reads the document and never changes it.
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { type EditorState, type Extension, Prec, StateEffect, StateField } from "@codemirror/state";
import { EditorView, showTooltip, type Tooltip, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { createContext } from "react";
import { definedLabels, linkDestination, type Span } from "./linkDecorations";
import { frontmatterEndFromState } from "./structuralDecorations";
import { redlineResolution, viewModeChanged } from "./viewMode";
import { trackedChanges } from "./trackedChanges";

export type LinkPlatform = "win" | "mac";

/** Opens the address a link in the document at `documentPath` (`null`: untitled) names. */
export type LinkOpener = (documentPath: string | null, address: string) => void;

/** Provided only where links open: an author's project. Reviewer mode provides none (UXR-Q37.1). */
export const LinkOpenerContext = createContext<LinkOpener | null>(null);

const HOVER_DELAY_MS = 500;

export interface LinkAt {
  from: number;
  address: string;
}

/** The text of `span` as the display mode resolves the tracked changes lying partly in `link`. */
function resolvedText(state: EditorState, span: Span, link: Span): string {
  const reject = redlineResolution(state) === "reject";
  let text = "";
  let at = span.from;
  const changes = [...trackedChanges(state)].sort((a, b) => a.full.from - b.full.from);
  for (const change of changes) {
    const { full } = change;
    // A change holding the whole link leaves its address as written.
    if (full.to <= at || full.from >= span.to || (full.from <= link.from && full.to >= link.to)) continue;
    text += state.doc.sliceString(at, Math.max(at, full.from));
    const kept = reject ? change.strike : change.underline;
    if (kept) {
      const from = Math.max(kept.from, span.from);
      text += state.doc.sliceString(from, Math.max(from, Math.min(kept.to, span.to)));
    }
    at = full.to;
  }
  return text + state.doc.sliceString(Math.min(at, span.to), span.to);
}

const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };

/** CommonMark's reading of a written destination: angle brackets, backslash escapes, entities. */
function destinationText(written: string): string {
  return written
    .replace(/^<([\s\S]*)>$/, "$1")
    .replace(
      /\\([!-/:-@[-`{-~])|&(?:#(\d{1,7})|#x([0-9a-f]{1,6})|(amp|lt|gt|quot|apos));/gi,
      (match, escaped?: string, decimal?: string, hex?: string, name?: string) => {
        if (escaped) return escaped;
        if (name) return ENTITIES[name.toLowerCase()];
        const code = decimal ? Number(decimal) : parseInt(hex!, 16);
        return code <= 0x10ffff ? String.fromCodePoint(code) : match;
      },
    );
}

/** The address of a bare or angle-bracketed address written in the text. */
function autolinkAddress(written: string): string {
  if (/^www\./i.test(written)) return `http://${written}`;
  return written.includes(":") ? written : `mailto:${written}`;
}

/** The link at `pos` and the address it leads to, or `null` where there is no link. */
export function linkAt(state: EditorState, pos: number): LinkAt | null {
  const fmEnd = frontmatterEndFromState(state);
  if (pos < fmEnd) return null;
  const tree = ensureSyntaxTree(state, state.doc.lineAt(pos).to, 200) ?? syntaxTree(state);
  const labels = definedLabels(state, fmEnd);
  let written: SyntaxNode | null = null;
  let inImage = false;
  for (let node: SyntaxNode | null = tree.resolveInner(pos, 1); node; node = node.parent) {
    if (node.name === "Link") {
      const destination = linkDestination(node, state.doc, () => labels);
      if (destination) {
        const link = { from: node.from, to: destination.to };
        const text = destination.url ? resolvedText(state, destination.url, link) : "";
        return { from: node.from, address: destinationText(text) };
      }
    } else if (node.name === "Image") {
      inImage = true;
    } else if (node.name === "Autolink" || (node.name === "URL" && !written)) {
      written = node;
    }
  }
  if (!written || inImage) return null;
  const url = written.name === "Autolink" ? written.getChild("URL") : written;
  if (!url) return null;
  return { from: written.from, address: autolinkAddress(resolvedText(state, url, written)) };
}

/** The link drawn under `target`. */
function linkUnder(view: EditorView, target: EventTarget | null): LinkAt | null {
  if (!(target instanceof Node)) return null;
  const element = target instanceof Element ? target : target.parentElement;
  const drawn = element?.closest(".cm-link, .cm-linkImage");
  if (!drawn || !view.contentDOM.contains(drawn)) return null;
  return linkAt(view.state, view.posAtDOM(drawn));
}

function tipTooltip(platform: LinkPlatform, link: LinkAt): Tooltip {
  return {
    pos: link.from,
    create() {
      const dom = document.createElement("div");
      dom.className = "cm-linkTip";
      dom.setAttribute("role", "tooltip");
      for (const [className, text] of [
        ["cm-linkTip-how", platform === "mac" ? "⌘-click to open" : "Ctrl+click to open"],
        ["cm-linkTip-address", link.address],
      ]) {
        const line = dom.appendChild(document.createElement("span"));
        line.className = className;
        line.textContent = text;
      }
      return { dom };
    },
  };
}

const setTip = StateEffect.define<Tooltip | null>();

const tipField = StateField.define<Tooltip | null>({
  create: () => null,
  update(tip, tr) {
    for (const effect of tr.effects) if (effect.is(setTip)) return effect.value;
    // The link the tip names may be gone or lead elsewhere.
    return tr.docChanged || viewModeChanged(tr) ? null : tip;
  },
  provide: (field) => showTooltip.from(field),
});

const setModifierHeld = StateEffect.define<boolean>();

const modifierHeldField = StateField.define<boolean>({
  create: () => false,
  update(held, tr) {
    for (const effect of tr.effects) if (effect.is(setModifierHeld)) return effect.value;
    return held;
  },
  provide: (field) => EditorView.editorAttributes.from(field, (held) =>
    ({ class: held ? "cm-linkModifierHeld" : "" })),
});

const linkTheme = EditorView.baseTheme({
  "&.cm-linkModifierHeld .cm-link:hover": { cursor: "pointer", textDecorationThickness: "2px" },
  "&.cm-linkModifierHeld .cm-linkImage:hover": { cursor: "pointer" },
  ".cm-tooltip.cm-linkTip": {
    display: "flex",
    flexDirection: "column",
    gap: "2px",
    maxWidth: "320px",
    padding: "6px 9px",
    border: "none",
    borderRadius: "6px",
    backgroundColor: "var(--color-editor-link-tip-bg)",
    color: "var(--color-editor-link-tip-fg)",
    font: '400 11.5px/1.4 "IBM Plex Sans", system-ui, sans-serif',
    boxShadow: "0 6px 18px rgba(31, 29, 26, 0.14)",
  },
  ".cm-linkTip-how": { fontWeight: "500" },
  ".cm-linkTip-address": {
    opacity: "0.85",
    whiteSpace: "nowrap",
    overflow: "hidden",
    textOverflow: "ellipsis",
  },
});

/** `opener` answers at the time of each event, so a surface that gains or loses one needs no remount. */
export function linkOpeningExtension(
  platform: LinkPlatform,
  opener: () => ((address: string) => void) | null,
): Extension {
  const modifierKey = platform === "mac" ? "metaKey" : "ctrlKey";

  /** The link a modified click would open, and the function that would open it. */
  const clicked = (event: MouseEvent, view: EditorView) => {
    const open = opener();
    if (!open || event.button !== 0 || !event[modifierKey]) return null;
    const link = linkUnder(view, event.target);
    return link && { link, open };
  };

  const plugin = ViewPlugin.fromClass(
    class {
      /** Where the link the pointer is over starts. */
      over: number | null = null;
      private timer: ReturnType<typeof setTimeout> | undefined;

      constructor(private readonly view: EditorView) {
        window.addEventListener("keydown", this.onKey);
        window.addEventListener("keyup", this.onKey);
        window.addEventListener("blur", this.onBlur);
      }

      private readonly onKey = (event: KeyboardEvent) => this.hold(event[modifierKey]);
      private readonly onBlur = () => this.hold(false);

      hold(held: boolean) {
        if (held !== this.view.state.field(modifierHeldField)) {
          this.view.dispatch({ effects: setModifierHeld.of(held) });
        }
      }

      enter(link: LinkAt | null) {
        if (link && link.from === this.over) return;
        this.leave();
        if (!link || !opener()) return;
        this.over = link.from;
        this.timer = setTimeout(() => {
          this.view.dispatch({ effects: setTip.of(tipTooltip(platform, link)) });
        }, HOVER_DELAY_MS);
      }

      leave() {
        clearTimeout(this.timer);
        this.over = null;
        if (this.view.state.field(tipField)) this.view.dispatch({ effects: setTip.of(null) });
      }

      update(update: ViewUpdate) {
        if (update.docChanged) {
          clearTimeout(this.timer);
          this.over = null;
        }
      }

      destroy() {
        clearTimeout(this.timer);
        window.removeEventListener("keydown", this.onKey);
        window.removeEventListener("keyup", this.onKey);
        window.removeEventListener("blur", this.onBlur);
      }
    },
    {
      eventHandlers: {
        mouseover(event, view) {
          this.enter(linkUnder(view, event.target));
        },
        mouseout(event, view) {
          if (linkUnder(view, event.relatedTarget)?.from !== this.over) this.leave();
        },
        mousemove(event) {
          this.hold(event[modifierKey]);
        },
        mousedown() {
          this.leave();
        },
      },
    },
  );

  // Ahead of every other handler: a modified click on a link moves no cursor and no focus, and
  // opens no comment or redline popover.
  const clicks = Prec.highest(EditorView.domEventHandlers({
    mousedown: (event, view) => clicked(event, view) !== null,
    click(event, view) {
      const found = clicked(event, view);
      found?.open(found.link.address);
      return found !== null;
    },
  }));

  return [tipField, modifierHeldField, clicks, plugin, linkTheme];
}
