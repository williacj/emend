// ABOUTME: The frontend markdown *structural* parser (TD-13) — a `@lezer/markdown` (GFM) grammar
// ABOUTME: wrapped as a CM6 `Language`, plus stable heading classes for the gated rich projection.
import { defineLanguageFacet, HighlightStyle, Language, languageDataProp } from "@codemirror/language";
import { tags } from "@lezer/highlight";
import { GFM, InlineContext, type InlineParser, parser } from "@lezer/markdown";

/**
 * Structural markdown parsing (headings, emphasis, lists, blockquotes — the rest of CommonMark/GFM)
 * is a render-only concern per **TD-13**: it never crosses MCP, never mutates the source-of-truth
 * string (TD-2/P1), so it lives here in the frontend `editor/` module rather than in Rust
 * `textops/`, which stays the canonical-coordinate authority (TD-6) for CriticMarkup, anchors, and
 * diffs. `textops::critic` remains the source of truth for any CriticMarkup redline layered on top
 * of these decorations — this parser never touches CriticMarkup syntax.
 *
 * `@lezer/markdown`'s `MarkdownParser` is a plain `Parser`, not the `LRParser` `LRLanguage.define`
 * expects (it wraps an inner LR parser for block/inline mixing) — so this wires the base `Language`
 * class directly, the same seam `@codemirror/lang-markdown` itself builds on, attaching a language
 * data facet to the parser's top node via `languageDataProp`.
 */
const markdownLanguageData = defineLanguageFacet();
const stockParser = parser.configure(GFM);

/** How many characters after a `]` the stock parser takes into the link: an address or a label. */
function linkTail(rest: string): number {
  return stockParser.parseInline(`[x]${rest}`, 0)[0].to - 3;
}

/**
 * Closes a bracket pair on its own, taking no label, where the stock parser would decide too much.
 * Which of `[a][b][c]` pair up depends on the document's definitions, which a parser never sees, and
 * brackets inside link text (`[the [draft] guide](guide.md)`) must not stop the outer `[` opening the
 * link: the stock parser gives up on it once an inner pair is a link. The decorations decide both.
 * Image text is left to the stock parser.
 */
const bareBrackets: InlineParser = {
  name: "BareBrackets",
  before: "LinkEnd",
  parse(cx, next, pos) {
    if (next !== 93 /* ] */) return -1;
    const inner = cx.findOpeningDelimiter(InlineContext.linkStart);
    const image = cx.findOpeningDelimiter(InlineContext.imageStart);
    if (inner === null || (image ?? -1) > inner) return -1;
    let outer = inner - 1;
    while (outer >= 0 && cx.getDelimiterAt(outer)?.type !== InlineContext.linkStart) outer--;
    const after = cx.char(pos + 1);
    // With no link text around it, only a pair that another bracket follows is in question.
    if (outer < 0 && (after !== 91 /* [ */ || image !== null)) return -1;
    // A pair with an address is a link in its own right.
    if (after === 40 /* ( */ && linkTail(cx.slice(pos + 1, cx.end)) > 0) return -1;
    const { from, to } = cx.getDelimiterAt(inner)!;
    // The stock parser leaves a lone `[]` as text.
    if (pos === to && after !== 40 && after !== 91) return -1;
    const content = cx.takeContent(inner);
    const children = [cx.elt("LinkMark", from, to), ...content, cx.elt("LinkMark", pos, pos + 1)];
    return cx.addElement(cx.elt("Link", from, pos + 1, children));
  },
};
const markdownParser = parser.configure([
  GFM,
  { parseInline: [bareBrackets] },
  { props: [languageDataProp.add((type) => (type.isTop ? markdownLanguageData : undefined))] },
]);
export const markdownLanguage = new Language(markdownLanguageData, markdownParser, [], "markdown");

/**
 * Stable heading classes via CM6's `HighlightStyle`/`syntaxHighlighting` mechanism, per SPIKE-3's
 * production note: line decorations for heading size cost CM6 an extra layout-measure pass per its
 * own docs, so the sanctioned alternative — tag-based highlighting over the syntax tree — is used.
 * `structuralTheme` owns their rich-view typography and gates it from Markdown/source view.
 */
export const headingHighlightStyle = HighlightStyle.define([
  { tag: tags.heading1, class: "cm-heading1" },
  { tag: tags.heading2, class: "cm-heading2" },
  { tag: tags.heading3, class: "cm-heading3" },
  { tag: tags.heading4, class: "cm-heading4" },
  { tag: tags.heading5, class: "cm-heading5" },
  { tag: tags.heading6, class: "cm-heading6" },
]);
