// @vitest-environment jsdom
// ABOUTME: Images in the formatted view (FR-ED-1/TD-35): what a mounted editor draws for each image,
// ABOUTME: what it asks the backend for, and what it never loads or changes.
import { forceParsing } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { imageDocumentPathField, imageLoader, setImageDocumentPath } from "./images";
import type { ImageReply } from "./ipc";
import { setRevealAtCursorEnabled, structuralMarkdownExtensions } from "./structuralDecorations";
import { rangeOf } from "./testRanges";
import { redlineExtensions, seedTrackedChanges, type ParsedChange } from "./trackedChanges";
import { setDisplayMode, setSourceView, viewModeExtensions } from "./viewMode";

const DATA_URL = "data:image/png;base64,iVBORw0KGgo=";
const SERVED: ImageReply = { outcome: "served", dataUrl: DATA_URL };
const END = "\n\nend";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
});

interface MountOptions {
  replies?: Record<string, ImageReply>;
  documentPath?: string | null;
  cursor?: number;
  reveal?: boolean;
}

/** A mounted editor whose backend answers each address from `replies`, and `served` otherwise. */
async function mount(doc: string, { replies = {}, documentPath = "docs/a.md", cursor, reveal = false }: MountOptions = {}) {
  const load = vi.fn(async (_path: string, address: string) => replies[address] ?? SERVED);
  const view = new EditorView({
    state: EditorState.create({
      doc,
      selection: { anchor: cursor ?? doc.length },
      extensions: [
        ...viewModeExtensions(),
        ...structuralMarkdownExtensions(),
        ...redlineExtensions(),
        imageLoader.of(load),
        imageDocumentPathField.init(() => documentPath),
      ],
    }),
    parent: document.body,
  });
  views.push(view);
  if (!forceParsing(view, view.state.doc.length, 2_000)) throw new Error("parse did not complete");
  view.dispatch({ effects: setRevealAtCursorEnabled.of(reveal) });
  await settle();
  return { view, load };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

const images = (view: EditorView) => Array.from(view.contentDOM.querySelectorAll<HTMLImageElement>("img.cm-image-picture"));

/** Each placeholder as its lines of text: heading, detail and, where there is one, alternative text. */
const placeholders = (view: EditorView) =>
  Array.from(view.contentDOM.querySelectorAll(".cm-imagePlaceholder"), (frame) =>
    Array.from(frame.querySelectorAll(".cm-imagePlaceholder-text > span"), (line) => line.textContent),
  );

describe("editor/images — an image in the formatted view (FR-ED-1, TD-35)", () => {
  it("shows a project image named by its alternative text", async () => {
    const doc = `![a *dawn* \\[harbor\\]](../images/a.png "Title")${END}`;
    const { view, load } = await mount(doc);
    const [image] = images(view);
    expect(image.getAttribute("src")).toBe(DATA_URL);
    expect(image.alt).toBe("a dawn [harbor]");
    expect(placeholders(view)).toEqual([]);
    expect(load).toHaveBeenCalledExactlyOnceWith("docs/a.md", "../images/a.png");
    expect(view.contentDOM.textContent).not.toContain("images/a.png");
  });

  it("a web image shows its address and alternative text and no control that loads it", async () => {
    const doc = `![one](https://x.example/c.png) ![two](HTTP://x.example/d.png) ![](//x.example/e.png)${END}`;
    const { view, load } = await mount(doc);
    const detail = "Emend doesn’t load images from the web. ";
    expect(placeholders(view)).toEqual([
      ["Web image, not loaded", `${detail}https://x.example/c.png`, "“one”"],
      ["Web image, not loaded", `${detail}HTTP://x.example/d.png`, "“two”"],
      ["Web image, not loaded", `${detail}//x.example/e.png`],
    ]);
    expect(load).not.toHaveBeenCalled();
    // CodeMirror's own zero-size `cm-widgetBuffer` images aside.
    const controls = "img:not(.cm-widgetBuffer), button, a, input, [role=button], [tabindex]";
    expect(view.contentDOM.querySelector(controls)).toBeNull();
  });

  it("a missing image shows its path and alternative text", async () => {
    const { view } = await mount(`![Cover sketch](images/cover.png)${END}`, {
      replies: { "images/cover.png": { outcome: "missing" } },
    });
    expect(placeholders(view)).toEqual([
      ["Image not found", "images/cover.png isn’t in the project.", "“Cover sketch”"],
    ]);
    expect(images(view)).toEqual([]);
  });

  it("an image outside the project shows the same placeholder as a missing one", async () => {
    const { view, load } = await mount(`![out](../../a.png)${END}`, {
      replies: { "../../a.png": { outcome: "missing" } },
    });
    expect(load).toHaveBeenCalledWith("docs/a.md", "../../a.png");
    expect(placeholders(view)).toEqual([["Image not found", "../../a.png isn’t in the project.", "“out”"]]);
  });

  it("a file that is not a readable image shows its path and alternative text", async () => {
    const { view } = await mount(`![scan](images/scan.heic)${END}`, {
      replies: { "images/scan.heic": { outcome: "unreadable" } },
    });
    expect(placeholders(view)).toEqual([
      ["Can’t show this image", "images/scan.heic isn’t an image Emend can read.", "“scan”"],
    ]);
  });

  it("an image over the size limit or at another kind of address shows the placeholder for an image Emend cannot show", async () => {
    const data = "data:image/png;base64,AAAA";
    const { view, load } = await mount(`![big](big.png) ![d](${data}) ![m](mailto:a@b.example)${END}`, {
      replies: { "big.png": { outcome: "too_large" } },
    });
    const reason = " isn’t an image Emend can read.";
    expect(placeholders(view)).toEqual([
      ["Can’t show this image", `big.png${reason}`, "“big”"],
      ["Can’t show this image", `${data}${reason}`, "“d”"],
      ["Can’t show this image", `mailto:a@b.example${reason}`, "“m”"],
    ]);
    expect(load.mock.calls).toEqual([["docs/a.md", "big.png"]]);
    expect(images(view)).toEqual([]);
  });

  it("asks the backend about a Windows drive path, which is not a scheme", async () => {
    const { load } = await mount(`![c](C:/a.png)${END}`);
    expect(load).toHaveBeenCalledWith("docs/a.md", "C:/a.png");
  });

  it("shows an image the webview cannot decode as one Emend cannot show", async () => {
    const { view } = await mount(`![broken](b.png)${END}`);
    images(view)[0].dispatchEvent(new Event("error"));
    expect(images(view)).toEqual([]);
    expect(placeholders(view)).toEqual([
      ["Can’t show this image", "b.png isn’t an image Emend can read.", "“broken”"],
    ]);
  });

  it("shows an image Emend cannot show when the backend call fails", async () => {
    const { view, load } = await mount("end");
    load.mockRejectedValue(new Error("gone"));
    view.dispatch({ changes: { from: 0, insert: "![x](x.png)\n\n" } });
    await settle();
    expect(placeholders(view)[0][0]).toBe("Can’t show this image");
  });

  it("an image address starts from the document's folder", async () => {
    const { load } = await mount(`![a](./a.png) ![b](<my pictures/b.png>)${END}`, { documentPath: "one/two.md" });
    expect(load.mock.calls).toEqual([
      ["one/two.md", "./a.png"],
      ["one/two.md", "my pictures/b.png"],
    ]);
  });

  it("an image with a relative address in an untitled document shows as not found", async () => {
    const { view, load } = await mount(`![a](a.png)${END}`, { documentPath: null });
    expect(placeholders(view)).toEqual([["Image not found", "a.png isn’t in the project.", "“a”"]]);
    expect(load).not.toHaveBeenCalled();

    view.dispatch({ effects: setImageDocumentPath.of("saved.md") });
    await settle();
    expect(load).toHaveBeenCalledWith("saved.md", "a.png");
    expect(images(view)).toHaveLength(1);
  });

  it("shows a reference-style image by the definition the document gives", async () => {
    const doc = "![full][Pic] ![pic][] ![PIC] ![none][nowhere] ![bare]\n\n[pic]: img/p.png \"t\"" + END;
    const { view, load } = await mount(doc);
    expect(load.mock.calls.map(([, address]) => address)).toEqual(["img/p.png", "img/p.png", "img/p.png"]);
    expect(images(view).map((image) => image.alt)).toEqual(["full", "pic", "PIC"]);
    expect(view.contentDOM.textContent).toContain("![none][nowhere] ![bare]");
  });

  it("resolves character references in an image's address and alternative text", async () => {
    const doc = "![Copyright &copy; &#233;&#x41; &hellip;](cover&copy;.png \"t\") ![b][pic]\n\n[pic]: <a&eacute;&#32;b.png>" + END;
    const { view, load } = await mount(doc);
    expect(load.mock.calls.map(([, address]) => address)).toEqual(["cover©.png", "aé b.png"]);
    expect(images(view).map((image) => image.alt)).toEqual(["Copyright © éA …", "b"]);
  });

  it("leaves as written what is not a character reference", async () => {
    const written = "\\&copy; &nosuch; &copyx; &copy &#12345678; `&copy; \\*`";
    const { view } = await mount(`![${written} &semi; &#0;](a.png)${END}`);
    expect(images(view)[0].alt).toBe("&copy; &nosuch; &copyx; &copy &#12345678; &copy; \\* ; \uFFFD");
  });

  it("keeps the brackets that are literal text in an image's alternative text", async () => {
    const doc = [
      "![a [chart] [x][nowhere]](a.png)",
      "![see [the *map*](m.md) and [key][pic] [pic]](b.png)",
      "![[[in](i.md)](o.md) ![dot](d.png)](c.png)",
      "",
      "[pic]: p.png",
    ].join("\n") + END;
    const { view } = await mount(doc);
    expect(images(view).map((image) => image.alt)).toEqual([
      "a [chart] [x][nowhere]",
      "see the map and key pic",
      "[in](o.md) dot",
    ]);
  });

  it("draws an image that is a link's text, and leaves code and frontmatter as written", async () => {
    const doc = "---\nk: ![f](f.png)\n---\n\n[![i](i.png)](to.md) `![c](c.png)`\n\n```\n![d](d.png)\n```" + END;
    const { view, load } = await mount(doc);
    expect(load.mock.calls.map(([, address]) => address)).toEqual(["i.png"]);
    expect(view.contentDOM.textContent).toContain("![c](c.png)");
    expect(view.contentDOM.textContent).toContain("![d](d.png)");
    const hidden = Array.from(view.contentDOM.querySelectorAll(".cm-markupHidden"), (span) => span.textContent);
    expect(hidden).toEqual(expect.arrayContaining(["[", "](to.md)"]));
  });

  it("draws an image whose alternative text wraps onto a second line", async () => {
    const { view } = await mount(`![two\nlines](a.png)${END}`);
    expect(images(view).map((image) => image.alt)).toEqual(["two lines"]);
  });

  it("asks for an image only once the formatted view draws it", async () => {
    const doc = "![a](a.png)\n";
    const { view, load } = await mount("end");
    view.dispatch({ effects: setSourceView.of(true) });
    view.dispatch({ changes: { from: 0, insert: doc } });
    await settle();
    expect(load).not.toHaveBeenCalled();
    view.dispatch({ effects: setSourceView.of(false) });
    await settle();
    expect(load).toHaveBeenCalledOnce();
  });

  it("gives an element no source but the data URL the backend returned, and draws an SVG only as an image", async () => {
    const svg = "data:image/svg+xml;base64,PHN2Zz48c2NyaXB0Lz48L3N2Zz4=";
    const { view } = await mount(`![s](s.svg) ![w](https://x.example/w.svg) ![m](m.svg)${END}`, {
      replies: { "s.svg": { outcome: "served", dataUrl: svg }, "m.svg": { outcome: "missing" } },
    });
    const sourced = view.contentDOM.querySelectorAll("[src], [srcset], [href], [data]");
    expect(Array.from(sourced, (element) => [element.tagName, element.getAttribute("src")])).toEqual([["IMG", svg]]);
    expect(view.contentDOM.querySelector("svg, object, embed, iframe, frame")).toBeNull();
  });
});

describe("editor/images — reveal, view modes and the document (#491)", () => {
  const doc = "![a](a.png) text\nmore ![w](https://x.example/w.png)" + END;

  it("shows an image's Markdown at the cursor when reveal is on in All and in no other display mode", async () => {
    const { view } = await mount(doc, { cursor: 0, reveal: true });
    expect(view.contentDOM.textContent).toContain("![a](a.png)");
    expect(images(view)).toEqual([]);
    expect(placeholders(view)).toHaveLength(1);

    for (const mode of ["Simple", "None", "Original"] as const) {
      view.dispatch({ effects: setDisplayMode.of(mode) });
      await settle();
      expect(images(view), mode).toHaveLength(1);
    }
    view.dispatch({ effects: setDisplayMode.of("All"), selection: { anchor: doc.length } });
    await settle();
    expect(images(view)).toHaveLength(1);
  });

  it("keeps an image drawn with the cursor on its line when reveal is off", async () => {
    const { view } = await mount(doc, { cursor: 0 });
    expect(images(view)).toHaveLength(1);
  });

  it("shows an image as written in the Markdown view", async () => {
    const { view } = await mount(doc);
    view.dispatch({ effects: setSourceView.of(true) });
    expect(images(view)).toEqual([]);
    expect(placeholders(view)).toEqual([]);
    expect(Array.from(view.contentDOM.querySelectorAll(".cm-line"), (l) => l.textContent).join("\n")).toBe(doc);
  });

  it("changes no character of a document by showing its images", async () => {
    const { view } = await mount(doc);
    view.dispatch({ effects: setSourceView.of(true) });
    view.dispatch({ effects: setSourceView.of(false) });
    await settle();
    expect(view.state.doc.toString()).toBe(doc);
  });

  it("shows an image that a tracked change partly covers as written, and drops one that a mode removes", async () => {
    const source = `![a]({~~a.png~>b.png~~}) {--![c](c.png)--}${END}`;
    const substitution = rangeOf(source, "{~~a.png~>b.png~~}");
    const deletion = rangeOf(source, "{--![c](c.png)--}");
    const changes: ParsedChange[] = [
      {
        id: "one",
        recorded: false,
        group: null,
        kind: "substitution",
        full: substitution,
        old: rangeOf(source, "a.png"),
        new: rangeOf(source, "b.png"),
      },
      { id: "two", recorded: false, group: null, kind: "deletion", full: deletion, text: rangeOf(source, "![c](c.png)") },
    ];
    const { view } = await mount("end");
    view.dispatch({ changes: { from: 0, to: 3, insert: source } });
    view.dispatch({ effects: seedTrackedChanges.of({ changes, generation: null }) });
    await settle();
    expect(images(view).map((image) => image.alt)).toEqual(["c"]);

    view.dispatch({ effects: setDisplayMode.of("Simple") });
    await settle();
    expect(images(view)).toEqual([]);
  });
});
