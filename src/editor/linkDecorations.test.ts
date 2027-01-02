// @vitest-environment jsdom
// ABOUTME: Links in the formatted view (FR-ED-1/TD-2): what a mounted editor shows, colours, reveals
// ABOUTME: and skips over for inline, reference and web-address links, and what it never changes.
import { cursorCharLeft, cursorCharRight } from "@codemirror/commands";
import { forceParsing } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it, vi } from "vitest";
import { setRevealAtCursorEnabled, structuralMarkdownExtensions } from "./structuralDecorations";
import { rangeOf } from "./testRanges";
import {
  decideChange,
  redlineExtensions,
  seedTrackedChanges,
  trackedChanges,
  type ParsedChange,
} from "./trackedChanges";
import { setDisplayMode, setSourceView, viewModeExtensions } from "./viewMode";

const views: EditorView[] = [];
afterEach(() => {
  for (const view of views.splice(0)) view.destroy();
});

/** A mounted editor wired as `DocumentSurface` orders these layers, with a complete parse. */
function mount(doc: string, { cursor = doc.length, reveal = false } = {}): EditorView {
  const view = new EditorView({
    state: EditorState.create({
      doc,
      selection: { anchor: cursor },
      extensions: [...viewModeExtensions(), ...structuralMarkdownExtensions(), ...redlineExtensions()],
    }),
    parent: document.body,
  });
  views.push(view);
  if (!forceParsing(view, view.state.doc.length, 2_000)) throw new Error("parse did not complete");
  view.dispatch({ effects: setRevealAtCursorEnabled.of(reveal) });
  return view;
}

/** The text a reader sees: every line, less whatever is collapsed. */
function shown(view: EditorView): string {
  return Array.from(view.contentDOM.querySelectorAll(".cm-line"), (line) => {
    const copy = line.cloneNode(true) as HTMLElement;
    for (const collapsed of copy.querySelectorAll(".cm-markupHidden")) collapsed.remove();
    return copy.textContent;
  }).join("\n");
}

/** The text drawn in the link colour, one entry per rendered span. */
function coloured(view: EditorView): string[] {
  return Array.from(view.contentDOM.querySelectorAll(".cm-link"), (span) => {
    if (span.closest(".cm-markupHidden")) return "";
    const copy = span.cloneNode(true) as HTMLElement;
    for (const collapsed of copy.querySelectorAll(".cm-markupHidden")) collapsed.remove();
    return copy.textContent ?? "";
  }).filter((text) => text !== "");
}

const END = "\n\nEnd.";

describe("editor/linkDecorations — what a link shows (#328)", () => {
  it("shows an inline link's text and hides its brackets, address and title", () => {
    const view = mount(`Read [the guide](guide.md) and [more](more.md "The title").${END}`);
    expect(shown(view)).toBe(`Read the guide and more.${END}`);
    expect(coloured(view)).toEqual(["the guide", "more"]);
  });

  it("shows link text that itself holds brackets", () => {
    const view = mount(`[the [draft] guide](guide.md)${END}`);
    expect(shown(view)).toBe(`the [draft] guide${END}`);
  });

  it("renders a link whose text holds reference-shaped text that is no link", () => {
    for (const inner of [
      "[draft][missing]",
      "[draft][]",
      "[][missing]",
      "**[draft][missing]**",
      "[draft](not an address)",
      "[draft][not [a] label]",
      "[a][b][c]",
    ]) {
      for (const [source, rest] of [
        [`[see ${inner} guide](guide.md)`, ""],
        [`[see ${inner} guide][g]`, "\n\n[g]: guide.md"],
      ]) {
        const view = mount(source + rest + END);
        const read = `see ${inner.split("**").join("")} guide`;
        expect({ source, shown: shown(view).split("\n")[0], coloured: coloured(view).join("") })
          .toEqual({ source, shown: read, coloured: read });
      }
    }
  });

  it("leaves the outer brackets as written when the inner pair is itself a defined link", () => {
    for (const [inner, read] of [
      ["[g]", "g"],
      ["**[g]**", "g"],
      ["*~~**[g]**~~*", "~~g~~"],
      ["[a **[g]** b]", "[a g b]"],
      ["![a [g]](i.png)", "![a [g]](i.png)"],
      ["[a][g]", "a"],
      ["[g][]", "g"],
      ["[][g]", "[][g]"],
      ["[a](b.md)", "a"],
      ["[a][none](b.md)", "[a]none"],
    ]) {
      const view = mount(`[see ${inner} here](u.md)\n\n[g]: g.md${END}`);
      expect(shown(view).split("\n")[0]).toBe(`[see ${read} here](u.md)`);
    }
  });

  it("shows a defined reference link's text in its full, collapsed and shortcut forms", () => {
    const definitions = '[g]: guide.md\n[The  Notes]: notes.md "t"';
    const view = mount(`[the guide][g], [g][] and [the notes].\n\n${definitions}${END}`);
    expect(shown(view)).toBe(`the guide, g and the notes.\n\n${definitions}${END}`);
    expect(coloured(view)).toEqual(["the guide", "g", "the notes"]);

    // Adjacent brackets pair by what the document defines, not by which come first.
    for (const [source, read, link] of [
      ["[foo][bar][baz]", "[foo]bar", "bar"],
      ["[a][b][bar][baz]", "[a][b]bar", "bar"],
      ["[foo][baz][bar]", "foo[bar]", "foo"],
      ["[foo][bar][baz][]", "[foo]bar[]", "bar"],
      // `[][baz]` is a reference with no text to show, so it stays as written.
      ["[foo][][baz]", "[foo][][baz]", ""],
      ["[foo][bar][baz](u.md)", "[foo]bar(u.md)", "bar"],
      ["[foo][bar](u.md)", "[foo]bar", "bar"],
      ["[foo][**bar**][baz]", "[foo]bar", "bar"],
      // Brackets around a link are no link, so they take no label.
      ["[[baz]][baz]", "[baz]baz", "baz baz"],
      ["[see [foo][bar][baz] here](u.md)", "[see [foo]bar here](u.md)", "bar"],
    ]) {
      const chained = mount(`${source}\n\n[baz]: /url${END}`);
      expect({ source, shown: shown(chained).split("\n")[0], coloured: coloured(chained).join(" ") })
        .toEqual({ source, shown: read, coloured: link });
    }
  });

  it("finds a definition inside a quote and follows it being added and removed", () => {
    const view = mount(`[a][q] [b][late]\n\n> [q]: q.md${END}`);
    expect(shown(view).split("\n")[0]).toBe("a [b][late]");
    view.dispatch({ changes: { from: view.state.doc.length, insert: "\n\n[late]: late.md" } });
    expect(shown(view).split("\n")[0]).toBe("a b");
    const added = rangeOf(view.state.doc.toString(), "[late]: late.md");
    view.dispatch({ changes: added });
    expect(shown(view).split("\n")[0]).toBe("a [b][late]");
  });

  it("shows bracketed text with no matching definition exactly as written", () => {
    const doc = `[TODO] [a][none] [[wiki]] note[^1] [](x.md)\n\n\`\`\`\n[TODO]: no.md\n\`\`\`\n\n[^1]: footnote${END}`;
    const view = mount(doc);
    expect(shown(view).split("\n")[0]).toBe("[TODO] [a][none] [[wiki]] note[^1] [](x.md)");
    expect(coloured(view)).toEqual([]);
  });

  it("keeps web addresses written in the text visible in full, in the link colour", () => {
    const doc = `<https://a.example/x> https://b.example/y_z www.c.example me@d.example${END}`;
    const view = mount(doc);
    expect(shown(view)).toBe(doc);
    expect(coloured(view)).toEqual(["https://a.example/x", "https://b.example/y_z", "www.c.example"]);
  });

  it("keeps bold and italic inside link text", () => {
    const view = mount(`[**bold** and *slanted*](x.md)${END}`);
    expect(shown(view)).toBe(`bold and slanted${END}`);
    const inLink = (selector: string) =>
      view.contentDOM.querySelector(`.cm-link ${selector}, ${selector} .cm-link`)?.textContent;
    expect(inLink(".cm-strong")).toContain("bold");
    expect(inLink(".cm-emphasis")).toContain("slanted");
  });

  it("leaves link syntax in frontmatter, inline code and code blocks as written", () => {
    const body = "`[a](b.md) http://c.example`\n\n```\n[d](e.md) http://f.example\n```";
    const doc = `---\nk: "[g](h.md) http://i.example"\n---\n\n${body}${END}`;
    const view = mount(doc);
    view.contentDOM.querySelector<HTMLButtonElement>(".cm-frontmatterFold")!.click();
    expect(shown(view)).toContain('k: "[g](h.md) http://i.example"');
    expect(shown(view)).toContain("`[a](b.md) http://c.example`");
    expect(shown(view)).toContain("[d](e.md) http://f.example");
    expect(coloured(view)).toEqual([]);
  });

  it("draws an image as before, on its own or as a link's text", () => {
    const view = mount(`![a chart](chart.png) ![w](https://x.example/c.png) [![i](i.png)](to.md)${END}`);
    expect(shown(view)).toBe(`![a chart](chart.png) ![w](https://x.example/c.png) ![i](i.png)${END}`);
    expect(coloured(view)).toEqual([]);

    const wrapped = mount(`[**![a](a.png)** and *![b](b.png)![c](c.png)*](to.md)${END}`);
    expect(shown(wrapped)).toBe(`![a](a.png) and ![b](b.png)![c](c.png)${END}`);
    expect(coloured(wrapped)).toEqual([" and "]);
  });
});

describe("editor/linkDecorations — reveal, Markdown view and interaction (#328)", () => {
  const doc = `[the guide](guide.md "T") here\nand [r][g]\n\n[g]: http://x.example${END}`;

  it("shows the brackets and address of links on the cursor's line when reveal is on in All", () => {
    const view = mount(doc, { cursor: 2, reveal: true });
    expect(shown(view).split("\n").slice(0, 2)).toEqual(['[the guide](guide.md "T") here', "and r"]);
    view.dispatch({ selection: { anchor: doc.indexOf("and") } });
    expect(shown(view).split("\n").slice(0, 2)).toEqual(["the guide here", "and [r][g]"]);
    view.dispatch({ effects: setDisplayMode.of("Simple") });
    expect(shown(view).split("\n")[1]).toBe("and r");
  });

  it("keeps them hidden wherever the cursor is when reveal is off", () => {
    const view = mount(doc);
    for (let cursor = 0; cursor <= doc.indexOf("\n\n"); cursor++) {
      view.dispatch({ selection: { anchor: cursor } });
      expect(shown(view).split("\n").slice(0, 2)).toEqual(["the guide here", "and r"]);
    }
  });

  it("shows every link as written, with no link colour, in the Markdown view", () => {
    const view = mount(doc);
    view.dispatch({ effects: setSourceView.of(true) });
    expect(shown(view)).toBe(doc);
    expect(coloured(view)).toEqual([]);
  });

  it("never stops the Left and Right arrow keys inside a link's hidden text", () => {
    // The only places to stop: each side of the text's characters, and after each hidden run.
    const cases: [string, number[]][] = [
      ['[ab](guide.md "T") x', [0, 1, 2, 3, 18, 19, 20]],
      ["# [**ab**](u.md) x", [0, 5, 6, 7, 16, 17, 18]],
      ["[ab][g] x\n\n[g]: u.md", [0, 1, 2, 3, 7, 8, 9]],
    ];
    for (const [source, stops] of cases) {
      const line = source.split("\n")[0];
      const view = mount(source, { cursor: 0 });
      const walked = [0];
      while (view.state.selection.main.head < line.length) {
        cursorCharRight(view);
        walked.push(view.state.selection.main.head);
      }
      expect({ source, walked }).toEqual({ source, walked: stops });
      for (const expected of walked.slice(0, -1).reverse()) {
        cursorCharLeft(view);
        expect({ source, head: view.state.selection.main.head }).toEqual({ source, head: expected });
      }
    }
  });

  it("draws no anchor the window could follow, and opens nothing on a plain click", () => {
    const open = vi.spyOn(window, "open").mockImplementation(() => null);
    const view = mount(`[a](https://x.example) https://y.example${END}`);
    for (const span of view.contentDOM.querySelectorAll<HTMLElement>(".cm-link")) {
      for (const type of ["mousedown", "mouseup", "click"]) {
        span.dispatchEvent(new MouseEvent(type, { bubbles: true }));
      }
    }
    expect(view.contentDOM.querySelector("a[href]")).toBeNull();
    expect(open).not.toHaveBeenCalled();
    open.mockRestore();
  });

  it("changes no character of the document through showing, revealing and switching views", () => {
    const view = mount(doc, { cursor: 2, reveal: true });
    view.dispatch({ effects: setSourceView.of(true) });
    view.dispatch({ effects: setSourceView.of(false) });
    expect(view.state.doc.toString()).toBe(doc);
  });
});

/** A substitution of the first `{~~before~>after~~}` in `doc`, as the backend would report it. */
function substitution(doc: string, before: string, after: string): ParsedChange {
  const full = rangeOf(doc, `{~~${before}~>${after}~~}`);
  return {
    id: "c1",
    recorded: false,
    group: null,
    full,
    kind: "substitution",
    old: { from: full.from + 3, to: full.from + 3 + before.length },
    new: { from: full.to - 3 - after.length, to: full.to - 3 },
  };
}

describe("editor/linkDecorations — tracked changes inside links (FR-ED-4, #328)", () => {
  /** Shows the change in All, then decides it each way. */
  function seesAndDecides(doc: string, before: string, after: string, all: string) {
    for (const decision of ["accept", "reject"] as const) {
      const view = mount(doc + END);
      view.dispatch({ effects: seedTrackedChanges.of({ changes: [substitution(doc, before, after)] }) });
      expect(shown(view).split("\n")[0]).toBe(all);
      expect(view.contentDOM.querySelector(".cm-redlineInsert")?.textContent).toBe(after);
      expect(view.contentDOM.querySelector(".cm-redlineDelete")?.textContent).toBe(before);

      expect(decideChange(view, "c1", decision)).toBe(true);

      expect(trackedChanges(view.state)).toEqual([]);
      const decided = doc.replace(`{~~${before}~>${after}~~}`, decision === "accept" ? after : before);
      expect(view.state.doc.toString()).toBe(decided + END);
    }
  }

  it("keeps a change to a link's text visible in All, to accept or reject", () => {
    seesAndDecides("[the {~~old~>new~~} guide](g.md)", "old", "new", "the oldnew guide");
  });

  it("keeps a change to a link's address visible in All, to accept or reject", () => {
    seesAndDecides("[guide]({~~old.md~>new.md~~})", "old.md", "new.md", "[guide](old.mdnew.md)");
  });

  it("keeps a change spanning a link's text and address visible in All, to accept or reject", () => {
    seesAndDecides("[gui{~~de](a~>de](b~~}.md)", "de](a", "de](b", "[guide](ade](b.md)");
  });

  it("still hides the address of a whole link inside a tracked insertion", () => {
    const doc = `{++see [a](b.md)++}${END}`;
    const full = rangeOf(doc, "{++see [a](b.md)++}");
    const view = mount(doc);
    view.dispatch({
      effects: seedTrackedChanges.of({
        changes: [
          { id: "c1", recorded: false, group: null, full, kind: "insertion", text: { from: full.from + 3, to: full.to - 3 } },
        ],
      }),
    });
    expect(shown(view).split("\n")[0]).toBe("see a");
  });
});

describe("editor/linkDecorations — link colour tokens (specs/formatted-view.md, `17f`)", () => {
  it("draws links, their hover tint and their tip in the colours of 17f, light and dark", () => {
    const stylesheet = readFileSync(
      join(dirname(fileURLToPath(import.meta.url)), "..", "styles.css"),
      "utf8",
    );
    const values = (selector: string) => {
      const start = stylesheet.indexOf(`\n${selector} {`);
      const body = stylesheet.slice(start, stylesheet.indexOf("\n}", start));
      return Object.fromEntries(
        [...body.matchAll(/--color-editor-link([\w-]*):\s*([^;]+);/g)].map(([, name, value]) => [name, value]),
      );
    };
    expect(values(":root")).toEqual({
      "": "#4f46e5", "-hover": "#e8e7f9", "-tip-bg": "#1f1d1a", "-tip-fg": "#fcfbf8",
    });
    expect(values(':root[data-theme="dark"]')).toEqual({
      "": "#b7c0ff", "-hover": "#23284d", "-tip-bg": "#e6e7ea", "-tip-fg": "#1e1f22",
    });
  });
});
