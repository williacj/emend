// ABOUTME: Images in the formatted view (FR-ED-1/TD-35, §3.3b): what an image's Markdown names, and
// ABOUTME: the widget that draws it or its `17e` placeholder. Reads only, never edits the document.
import { type Extension, Facet, StateEffect, StateField, type Text } from "@codemirror/state";
import { EditorView, WidgetType } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { type ImageReply, loadImage } from "./ipc";
import { linkEnd, normalizeLabel } from "./linkDecorations";

/** Asks the backend for the image `address`, as written in the document at `documentPath`. */
export type ImageLoader = (documentPath: string, address: string) => Promise<ImageReply>;

export const imageLoader = Facet.define<ImageLoader, ImageLoader>({
  // Named only when called, so that a test may replace `./ipc` without this route.
  combine: (values) => values[0] ?? ((documentPath, address) => loadImage(documentPath, address)),
});

export const setImageDocumentPath = StateEffect.define<string | null>();

/** The project-relative path of the document, or `null` while it has none (an untitled document). */
export const imageDocumentPathField = StateField.define<string | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) {
      if (effect.is(setImageDocumentPath)) value = effect.value;
    }
    return value;
  },
});

export interface ImageParts {
  address: string;
  alt: string;
}

/** A CommonMark named character reference, or `undefined` where `whole` is not one. The webview
 * holds HTML's table of names. */
function namedReference(whole: string): string | undefined {
  const reader = document.createElement("textarea");
  reader.innerHTML = whole;
  const read = reader.value;
  // HTML also reads a few names with no `;` off the front of a longer one, leaving the `;` behind.
  return read === whole || (read.endsWith(";") && whole !== "&semi;") ? undefined : read;
}

function numericReference(code: number): string {
  const valid = code > 0 && code <= 0x10ffff && (code < 0xd800 || code > 0xdfff);
  return valid ? String.fromCodePoint(code) : "\uFFFD";
}

/** CommonMark's backslash escapes and character references. */
function unescapeMarkdown(text: string): string {
  return text.replace(
    /\\([!-/:-@[-`{-~])|&(?:#(\d{1,7})|#[xX]([\da-fA-F]{1,6})|[a-zA-Z][a-zA-Z\d]{1,31});/g,
    (whole, escaped?: string, decimal?: string, hex?: string) => {
      if (escaped) return escaped;
      if (decimal) return numericReference(Number(decimal));
      if (hex) return numericReference(parseInt(hex, 16));
      return namedReference(whole) ?? whole;
    },
  );
}

type Definitions = () => ReadonlyMap<string, string | null>;

/** The alternative text written between `from` and `to`: less the syntax of any formatting, link or
 * image inside it, with escapes and references resolved outside code and autolinks. */
function plainText(node: SyntaxNode, doc: Text, from: number, to: number, definitions: Definitions): string {
  const pieces: { text: string; literal: boolean }[] = [];
  let at = from;
  const add = (text: string, literal: boolean) => {
    const last = pieces[pieces.length - 1];
    if (last?.literal === literal) last.text += text;
    else pieces.push({ text, literal });
  };
  const take = (end: number, literal: boolean) => {
    if (end <= at) return;
    add(doc.sliceString(at, end), literal);
    at = end;
  };
  const skip = (start: number, end: number, literal: boolean) => {
    take(start, literal);
    at = Math.max(at, end);
  };
  /** `bracketed` is set inside brackets that open no link or image, so that they stay as text. */
  const walk = (parent: SyntaxNode, end: number, literal: boolean, bracketed: boolean) => {
    for (let child = parent.firstChild; child && child.from < end; child = child.nextSibling) {
      if (child.to <= at) continue;
      if (bracketed && /^(?:LinkMark|LinkLabel|LinkTitle|URL)$/.test(child.name)) continue;
      if (child.name === "Link") {
        const linkTo = linkEnd(child, doc, definitions);
        const [open, close] = child.getChildren("LinkMark");
        if (linkTo === null) walk(child, child.to, literal, true);
        else {
          skip(open.from, open.to, literal);
          walk(child, close.from, literal, false);
          skip(close.from, linkTo, literal);
        }
      } else if (child.name === "Image") {
        const parts = imageParts(child, doc, definitions);
        if (parts) {
          skip(child.from, child.to, literal);
          add(parts.alt, true);
        } else walk(child, child.to, literal, true);
      } else if (child.name === "InlineCode" || child.name === "Autolink") {
        take(child.from, literal);
        walk(child, child.to, true, false);
        take(child.to, true);
      } else if (/Mark$/.test(child.name)) {
        skip(child.from, child.to, literal);
      } else {
        walk(child, child.to, literal, false);
      }
    }
  };
  walk(node, to, false, false);
  take(to, false);
  return pieces
    .map(({ text, literal }) => {
      const joined = text.replace(/\n[ \t>]*/g, " ");
      return literal ? joined : unescapeMarkdown(joined);
    })
    .join("");
}

/** The address and alternative text of an `Image` node, or `null` where it is to be shown as
 * written: a reference the document does not define. */
export function imageParts(node: SyntaxNode, doc: Text, definitions: Definitions): ImageParts | null {
  const [open, close, paren] = node.getChildren("LinkMark");
  if (!open || !close) return null;
  let destination: string | null | undefined;
  if (paren && paren.from === close.to) {
    const url = node.getChild("URL");
    destination = url ? doc.sliceString(url.from, url.to) : "";
  } else {
    const label = node.getChild("LinkLabel");
    const named = label ? doc.sliceString(label.from + 1, label.to - 1) : "";
    destination = definitions().get(normalizeLabel(named || doc.sliceString(open.to, close.from)));
  }
  if (destination === null || destination === undefined) return null;
  return {
    address: unescapeMarkdown(destination.replace(/^<([\s\S]*)>$/, "$1")),
    alt: plainText(node, doc, open.to, close.from, definitions),
  };
}

const WEB = /^(?:https?:|\/\/)/i;
/** As the backend reads it (§3.3b (1)): a single letter before the colon is a Windows drive. */
const SCHEME = /^[a-z][a-z\d+.-]+:/i;

/** The tallest an image is drawn (`17e`). */
const MAX_HEIGHT = 640;

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const created = document.createElement(tag);
  created.className = className;
  created.append(...children);
  return created;
}

function placeholder(heading: string, detail: (Node | string)[], alt: string): HTMLElement {
  const glyph = element("span", "cm-imagePlaceholder-glyph");
  glyph.setAttribute("aria-hidden", "true");
  const text = element(
    "span",
    "cm-imagePlaceholder-text",
    element("span", "cm-imagePlaceholder-heading", heading),
    element("span", "cm-imagePlaceholder-detail", ...detail),
  );
  if (alt) text.append(element("span", "cm-imagePlaceholder-alt", `“${alt}”`));
  return element("span", "cm-imagePlaceholder", glyph, text);
}

const path = (address: string) => element("code", "cm-imagePlaceholder-path", address);

const notFound = ({ address, alt }: ImageParts) =>
  placeholder("Image not found", [path(address), " isn’t in the project."], alt);

const cannotShow = ({ address, alt }: ImageParts) =>
  placeholder("Can’t show this image", [path(address), " isn’t an image Emend can read."], alt);

const webImage = ({ address, alt }: ImageParts) =>
  placeholder(
    "Web image, not loaded",
    ["Emend doesn’t load images from the web. ", element("span", "cm-imagePlaceholder-address", address)],
    alt,
  );

export class ImageWidget extends WidgetType {
  constructor(
    readonly parts: ImageParts,
    readonly documentPath: string | null,
  ) {
    super();
  }

  eq(other: ImageWidget): boolean {
    return (
      other.parts.address === this.parts.address
      && other.parts.alt === this.parts.alt
      && other.documentPath === this.documentPath
    );
  }

  /** The request is made here, so that a file is asked for only when its image is drawn. The
   * address never becomes the source of an element (§3.3b (3)). */
  toDOM(view: EditorView): HTMLElement {
    const host = element("span", "cm-image");
    const { parts, documentPath } = this;
    const show = (content: HTMLElement) => {
      host.replaceChildren(content);
      view.requestMeasure();
    };
    if (WEB.test(parts.address)) show(webImage(parts));
    else if (SCHEME.test(parts.address)) show(cannotShow(parts));
    else if (documentPath === null) show(notFound(parts));
    else {
      view.state.facet(imageLoader)(documentPath, parts.address).then(
        (reply) => {
          if (reply.outcome === "missing") return show(notFound(parts));
          if (reply.outcome !== "served") return show(cannotShow(parts));
          const picture = element("img", "cm-image-picture") as HTMLImageElement;
          picture.alt = parts.alt;
          picture.draggable = false;
          picture.addEventListener("load", () => {
            host.classList.toggle("cm-image-tall", picture.naturalHeight > MAX_HEIGHT);
            view.requestMeasure();
          });
          picture.addEventListener("error", () => show(cannotShow(parts)));
          picture.src = reply.dataUrl;
          show(picture);
        },
        () => show(cannotShow(parts)),
      );
    }
    return host;
  }

  /** A click places the cursor, as on any other text. */
  ignoreEvent(): boolean {
    return false;
  }
}

const imageTheme = EditorView.baseTheme({
  ".cm-image-picture": {
    maxWidth: "100%",
    maxHeight: `${MAX_HEIGHT}px`,
    borderRadius: "4px",
    verticalAlign: "bottom",
  },
  ".cm-image-tall": {
    display: "block",
    textAlign: "center",
    borderRadius: "4px",
    backgroundColor: "var(--color-image-tall-bg)",
  },
  ".cm-imagePlaceholder": {
    display: "flex",
    gap: "12px",
    alignItems: "flex-start",
    boxSizing: "border-box",
    padding: "14px 16px",
    border: "1px dashed var(--color-image-placeholder-border)",
    borderRadius: "6px",
    backgroundColor: "var(--color-image-placeholder-bg)",
    color: "var(--color-image-placeholder-fg)",
    font: '400 12px/1.5 "IBM Plex Sans", sans-serif',
    textAlign: "left",
    textIndent: "0",
    whiteSpace: "normal",
  },
  ".cm-imagePlaceholder-glyph": {
    flex: "none",
    position: "relative",
    width: "28px",
    height: "22px",
    boxSizing: "border-box",
    marginTop: "2px",
    border: "1.5px solid var(--color-image-placeholder-muted)",
    borderRadius: "3px",
  },
  ".cm-imagePlaceholder-glyph::after": {
    content: '""',
    position: "absolute",
    left: "4px",
    bottom: "3px",
    width: "10px",
    height: "6px",
    borderLeft: "1.5px solid var(--color-image-placeholder-muted)",
    borderTop: "1.5px solid var(--color-image-placeholder-muted)",
    transform: "skewX(-20deg)",
  },
  ".cm-imagePlaceholder-text": {
    display: "flex",
    flexDirection: "column",
    gap: "3px",
    minWidth: "0",
    overflowWrap: "anywhere",
  },
  ".cm-imagePlaceholder-heading": { font: '500 12.5px "IBM Plex Sans", sans-serif' },
  // A `data:` address can run to megabytes.
  ".cm-imagePlaceholder-detail": {
    display: "-webkit-box",
    WebkitBoxOrient: "vertical",
    WebkitLineClamp: "4",
    overflow: "hidden",
    color: "var(--color-image-placeholder-muted)",
  },
  ".cm-imagePlaceholder-path": { font: '400 12px "IBM Plex Mono", monospace' },
  ".cm-imagePlaceholder-alt": { font: 'italic 400 14.5px/1.5 "Source Serif 4", Georgia, serif' },
});

export const imageExtensions: Extension[] = [imageDocumentPathField, imageTheme];
