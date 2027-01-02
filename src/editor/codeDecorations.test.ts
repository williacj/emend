// @vitest-environment jsdom
// ABOUTME: Code in the formatted view (FR-ED-1/TD-2): what a mounted editor shows, hides and boxes
// ABOUTME: for inline code and code blocks, how tracked changes show in them, and what never changes.
import { forceParsing } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it } from "vitest";
import { setRevealAtCursorEnabled, structuralMarkdownExtensions } from "./structuralDecorations";
import { rangeOf } from "./testRanges";
import {
  decideChange,
  redlineExtensions,
  seedTrackedChanges,
  trackedChanges,
  type ParsedChange,
} from "./trackedChanges";
import { type DisplayMode, setDisplayMode, setSourceView, viewModeExtensions } from "./viewMode";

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

const blocks = (view: EditorView) => Array.from(view.contentDOM.querySelectorAll<HTMLElement>(".cm-codeBlock"));
const inline = (view: EditorView) =>
  Array.from(view.contentDOM.querySelectorAll(".cm-inlineCode"), (span) => span.textContent);

const END = "\n\nEnd.";
const DOC = `Run \`make draft\` or \`\`a \` b\`\` now.\n\n\`\`\`json title\n{\n}\n\`\`\`\n\n~~~\nplain\n~~~${END}`;
const HIDDEN = "Run make draft or a ` b now.\n\n\n{\n}\n\n\n\nplain\n\n\nEnd.";

describe("editor/codeDecorations — what code shows (#487)", () => {
  it("hides the backticks around inline code and the fences around a code block", () => {
    const view = mount(DOC);
    expect(shown(view)).toBe(HIDDEN);
    expect(inline(view)).toEqual(["make draft", "a ` b"]);
    expect(blocks(view).map((block) => block.textContent?.includes("plain"))).toEqual([false, true]);
    for (const line of blocks(view)[0].querySelectorAll(".cm-line")) {
      expect(line.classList).toContain("cm-codeLine");
    }
  });

  it("labels a block with the language its fence names, and no other block", () => {
    const view = mount(DOC);
    expect(blocks(view).map((block) => block.getAttribute("data-language"))).toEqual(["json", null]);
  });

  it("draws an indented block and an unclosed fence as code blocks", () => {
    const view = mount("a\n\n    indented\n\nb\n\n```sh\nleft open\n");
    expect(blocks(view).map((block) => block.textContent)).toEqual([
      expect.stringContaining("indented"),
      expect.stringContaining("left open"),
    ]);
    expect(shown(view)).not.toContain("```");
  });

  it("hides the fences of a block inside a quote and a list", () => {
    const view = mount(`> \`\`\`\n> quoted\n> \`\`\`\n\n- item\n\n  \`\`\`js\n  listed\n  \`\`\`${END}`);
    expect(shown(view)).not.toContain("`");
    expect(blocks(view)).toHaveLength(2);
  });

  it("leaves frontmatter alone", () => {
    const view = mount(`---\nk: "\`v\`"\n---\n\nbody${END}`);
    view.contentDOM.querySelector<HTMLButtonElement>(".cm-frontmatterFold")!.click();
    expect(shown(view)).toContain('k: "`v`"');
    expect(inline(view)).toEqual([]);
  });
});

describe("editor/codeDecorations — reveal and views (#487)", () => {
  it("keeps backticks and fences hidden with the cursor in the code when reveal is off", () => {
    const view = mount(DOC);
    for (let cursor = 0; cursor <= DOC.length; cursor++) {
      view.dispatch({ selection: { anchor: cursor } });
      expect(shown(view)).toBe(HIDDEN);
    }
  });

  it("shows backticks and fences at the cursor when reveal is on in All and in no other display mode", () => {
    const view = mount(DOC, { cursor: DOC.indexOf("draft"), reveal: true });
    expect(shown(view)).toBe(HIDDEN.replace("make draft", "`make draft`"));
    view.dispatch({ selection: { anchor: DOC.indexOf(" b``") } });
    expect(shown(view)).toBe(HIDDEN.replace("a ` b", "``a ` b``"));
    view.dispatch({ selection: { anchor: DOC.indexOf("{") } });
    expect(shown(view)).toContain("```json title\n{\n}\n```\n\n\nplain\n");
    for (const mode of ["Simple", "None", "Original"] as const) {
      view.dispatch({ effects: setDisplayMode.of(mode) });
      for (const word of ["{", "draft"]) {
        view.dispatch({ selection: { anchor: DOC.indexOf(word) } });
        expect(shown(view)).toBe(HIDDEN);
      }
    }
    view.dispatch({ effects: setDisplayMode.of("All"), selection: { anchor: DOC.indexOf("{") } });
    expect(shown(view)).toContain("```json title");
  });

  it("shows code as written in the Markdown view", () => {
    const view = mount(DOC);
    view.dispatch({ effects: setSourceView.of(true) });
    expect(shown(view)).toBe(DOC);
    expect(inline(view)).toEqual([]);
    expect(blocks(view)).toEqual([]);
  });

  it("draws code the same in a pane that cannot be edited", () => {
    const view = mount(DOC);
    view.dispatch({ effects: setDisplayMode.of("None") });
    expect(view.state.readOnly).toBe(true);
    expect(shown(view)).toBe(HIDDEN);
    expect(blocks(view)).toHaveLength(2);
  });

  it("changes no character of a document by showing its code", () => {
    const view = mount(DOC, { cursor: 5, reveal: true });
    view.dispatch({ selection: { anchor: DOC.indexOf("{") } });
    view.dispatch({ effects: setSourceView.of(true) });
    view.dispatch({ effects: setSourceView.of(false) });
    expect(view.state.doc.toString()).toBe(DOC);
    const at = DOC.indexOf("draft");
    view.dispatch({ changes: { from: at, insert: "x" } });
    expect(view.state.doc.toString()).toBe(DOC.slice(0, at) + "x" + DOC.slice(at));
  });
});

/** The CriticMarkup `marker` in `doc`, as the backend would report it. */
function change(doc: string, marker: string): ParsedChange {
  const full = rangeOf(doc, marker);
  const base = { id: "c1", recorded: false, group: null, full };
  const inner = { from: full.from + 3, to: full.to - 3 };
  if (marker.startsWith("{++")) return { ...base, kind: "insertion", text: inner };
  if (marker.startsWith("{--")) return { ...base, kind: "deletion", text: inner };
  const arrow = full.from + marker.indexOf("~>");
  return {
    ...base,
    kind: "substitution",
    old: { from: inner.from, to: arrow },
    new: { from: arrow + 2, to: inner.to },
  };
}

describe("editor/codeDecorations — tracked changes on code (FR-ED-4, #487)", () => {
  it.each([
    ["an opening backtick", "a {++`co++}de` z", "{++`co++}"],
    ["a closing backtick", "a `co{--de`--} z", "{--de`--}"],
    ["an opening fence", "```{~~js~>ts~~}\nx\n```", "{~~js~>ts~~}"],
    ["a closing fence", "```js\nx\n{~~```~>````~~}", "{~~```~>````~~}"],
  ])("keeps a change covering %s visible, and decidable, in All", (_name, source, marker) => {
    for (const decision of ["accept", "reject"] as const) {
      const doc = source + END;
      const view = mount(doc);
      const parsed = change(doc, marker);
      view.dispatch({ effects: seedTrackedChanges.of({ changes: [parsed] }) });
      if (parsed.kind === "substitution") expect(shown(view)).toContain(doc.slice(parsed.new.from, parsed.new.to));
      else for (const line of doc.slice(parsed.text.from, parsed.text.to).split("\n")) expect(shown(view)).toContain(line);

      expect(decideChange(view, "c1", decision)).toBe(true);

      expect(trackedChanges(view.state)).toEqual([]);
      const accepted = decision === "accept";
      const kept = parsed.kind === "substitution"
        ? accepted ? parsed.new : parsed.old
        : (parsed.kind === "insertion") === accepted ? parsed.text : { from: 0, to: 0 };
      expect(view.state.doc.toString())
        .toBe(doc.slice(0, parsed.full.from) + doc.slice(kept.from, kept.to) + doc.slice(parsed.full.to));
    }
  });

  it("keeps the backticks hidden around a change that covers none of them", () => {
    const doc = "a `{~~old~>new~~}` z" + END;
    const view = mount(doc);
    view.dispatch({ effects: seedTrackedChanges.of({ changes: [change(doc, "{~~old~>new~~}")] }) });
    expect(shown(view).split("\n")[0]).toBe("a oldnew z");
  });

  it("draws a wholly inserted block as a code block with its fences hidden", () => {
    const doc = "{++\n```js\nx\n```\n++}" + END;
    const view = mount(doc);
    view.dispatch({ effects: seedTrackedChanges.of({ changes: [change(doc, "{++\n```js\nx\n```\n++}")] }) });
    expect(shown(view)).not.toContain("`");
    expect(blocks(view)[0].getAttribute("data-language")).toBe("js");
  });
});

describe("editor/codeDecorations — markers on a block's fence lines (FR-ED-4, #487)", () => {
  /** A document holding the changes `markers`, each seeded, shown in `mode`. */
  function tracked(doc: string, markers: string[], mode: DisplayMode, options = {}): EditorView {
    const view = mount(doc, options);
    const changes = markers.map((marker, index) => ({ ...change(doc, marker), id: `c${index}` }));
    view.dispatch({ effects: [seedTrackedChanges.of({ changes }), setDisplayMode.of(mode)] });
    return view;
  }

  const languages = (view: EditorView) => blocks(view).map((block) => block.getAttribute("data-language"));
  /** What a reader sees, less the lines left empty. */
  const words = (view: EditorView) => shown(view).split("\n").filter(Boolean);

  const ON_FENCE_LINES = [
    ["inserted", "{++```js\nx\n```++}", ["All", "Simple", "None"]],
    ["inserted, closing on its own line", "{++```js\nx\n```\n++}", ["All", "Simple", "None"]],
    ["inserted, opening on its own line", "{++\n```js\nx\n```++}", ["All", "Simple", "None"]],
    ["deleted", "{--```js\nx\n```--}", ["All", "Original"]],
  ] as const;

  it.each(ON_FENCE_LINES.flatMap(([name, marker, modes]) => modes.map((mode) => [name, mode, marker] as const)))(
    "boxes a block %s with its fences hidden in %s, reveal off and on",
    (_name, mode, marker) => {
      for (const reveal of [false, true]) {
        // In All, reveal shows the fences of the code at the cursor, which the next test covers.
        const cursor = reveal && mode === "All" ? undefined : marker.indexOf("x");
        const view = tracked(marker + END, [marker], mode, { cursor, reveal });
        expect(words(view)).toEqual(["x", "End."]);
        expect(languages(view)).toEqual(["js"]);
      }
    },
  );

  it("shows the fences of such a block at the cursor when reveal is on in All", () => {
    const marker = "{++```js\nx\n```++}";
    const view = tracked(marker + END, [marker], "All", { reveal: true });
    expect(words(view)).toEqual(["x", "End."]);
    view.dispatch({ selection: { anchor: marker.indexOf("x") } });
    expect(shown(view)).toContain("```js");
    expect(languages(view)).toEqual(["js"]);
    view.dispatch({ selection: { anchor: view.state.doc.length } });
    expect(words(view)).toEqual(["x", "End."]);
  });

  it.each([
    ["{++```js\nx\n```++}", "All"],
    ["{--```js\nx\n```--}", "Original"],
  ] as const)("reads what follows %j as prose again", (marker, mode) => {
    const view = tracked(`${marker}\n\nRun \`it\`.`, [marker], mode);
    expect(inline(view)).toEqual(["it"]);
    expect(blocks(view)).toHaveLength(1);
  });

  it.each([
    ["{++```js\nx\n```++}", "Original"],
    ["{--```js\nx\n```--}", "None"],
  ] as const)("draws no box for %j where the display mode leaves it out", (marker, mode) => {
    const view = tracked(marker + END, [marker], mode);
    expect(words(view)).toEqual(["End."]);
    expect(blocks(view)).toEqual([]);
  });

  it("boxes both sides of a substituted block, with no fence showing", () => {
    const marker = "{~~```js\nx\n```~>```sh\ny\n```~~}";
    const view = tracked(marker + END, [marker], "All");
    expect(words(view)).toEqual(["x", "y", "End."]);
    expect(blocks(view)).toHaveLength(1);
    view.dispatch({ effects: setDisplayMode.of("None") });
    expect(words(view)).toEqual(["y", "End."]);
    expect(languages(view)).toEqual(["sh"]);
  });

  it("boxes a deleted block and the block inserted in its place", () => {
    const markers = ["{--```js\nx\n```--}", "{++```sh\ny\n```++}"];
    const view = tracked(markers.join("") + END, markers, "All");
    expect(words(view)).toEqual(["x", "y", "End."]);
  });

  it("keeps the prose that replaces a block visible", () => {
    const marker = "{~~```js\nx\n```~>plain words~~}";
    const view = tracked(marker + END, [marker], "All");
    expect(words(view)).toEqual(["x", "plain words", "End."]);
  });

  it("draws the accepted language of a fence whose language changed", () => {
    const view = tracked("```{~~js~>ts~~}\nx\n```" + END, ["{~~js~>ts~~}"], "None");
    expect(words(view)).toEqual(["x", "End."]);
    expect(languages(view)).toEqual(["ts"]);
  });

  it("decides a block inserted with markers on its fence lines, and changes no character before that", () => {
    const marker = "{++```js\nx\n```++}";
    for (const decision of ["accept", "reject"] as const) {
      const view = tracked(marker + END, [marker], "None", { reveal: true });
      view.dispatch({ effects: setDisplayMode.of("All"), selection: { anchor: marker.indexOf("x") } });
      expect(view.state.doc.toString()).toBe(marker + END);
      expect(decideChange(view, "c0", decision)).toBe(true);
      expect(view.state.doc.toString()).toBe((decision === "accept" ? "```js\nx\n```" : "") + END);
    }
  });
});
