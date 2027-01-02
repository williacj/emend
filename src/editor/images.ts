// ABOUTME: Images in the formatted view (FR-ED-1/TD-35, §3.3b): what an image's Markdown names, and
// ABOUTME: the widget that draws it or its `17e` placeholder. Reads only, never edits the document.
import { type Extension, Facet, StateEffect, StateField, type Text } from "@codemirror/state";
import { EditorView, WidgetType } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { type ImageReply, loadImage } from "./ipc";
import { normalizeLabel } from "./linkDecorations";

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

const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };

/** CommonMark's backslash escapes and the common character references. */
function unescapeMarkdown(text: string): string {
  return text.replace(
    /\\([!-/:-@[-`{-~])|&(?:#(\d{1,7})|#[xX]([\da-fA-F]{1,6})|(amp|lt|gt|quot|apos));/g,
    (whole, escaped?: string, decimal?: string, hex?: string, name?: string) => {
      if (escaped) return escaped;
      if (name) return ENTITIES[name];
      const code = decimal ? Number(decimal) : parseInt(hex!, 16);
      return code <= 0x10ffff ? String.fromCodePoint(code) : whole;
    },
  );
}

/** The text between `from` and `to` less the Markdown syntax of anything inside it. */
function plainText(node: SyntaxNode, doc: Text, from: number, to: number): string {
  let text = "";
  let at = from;
  const skipSyntax = (parent: SyntaxNode) => {
    for (let child = parent.firstChild; child; child = child.nextSibling) {
      if (child.to <= from || child.from >= to) continue;
      const syntax = /Mark$|^LinkTitle$|^LinkLabel$/.test(child.name)
        // A web address written in the text is text; one a link points at is not.
        || (child.name === "URL" && (parent.name === "Link" || parent.name === "Image"));
      if (!syntax) {
        skipSyntax(child);
        continue;
      }
      text += doc.sliceString(at, Math.max(at, child.from));
      at = Math.max(at, child.to);
    }
  };
  skipSyntax(node);
  text += doc.sliceString(at, to);
  return unescapeMarkdown(text.replace(/\n[ \t>]*/g, " "));
}

/** The address and alternative text of an `Image` node, or `null` where it is to be shown as
 * written: a reference the document does not define. */
export function imageParts(
  node: SyntaxNode,
  doc: Text,
  definitions: () => ReadonlyMap<string, string | null>,
): ImageParts | null {
  const [open, close, paren] = node.getChildren("LinkMark");
  if (!open || !close) return null;
  const alt = plainText(node, doc, open.to, close.from);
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
  return { address: unescapeMarkdown(destination.replace(/^<([\s\S]*)>$/, "$1")), alt };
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
