// ABOUTME: Pins `batchChangeSetCardFor`: what one `Address all` run delivered, mapped onto J4
// ABOUTME: Batch's grouped-by-comment `ChangeSetCard` (FR-CMT-5).
import { describe, expect, it } from "vitest";
import type { LinkedChange } from "../comments/types";
import { thread } from "../comments/threadFixture";
import { batchChangeSetCardFor, type BatchRunDelivery } from "./batchChangeSetCard";
import { createChangeSetCard, type ChangeSetChange } from "./types";

const linked = (...ids: string[]): LinkedChange[] =>
  ids.map((change_id) => ({ change_id, decision: null, delivery_id: "d1", run_id: "run-1", delivered_at: 1 }));

const change = (id: string): ChangeSetChange => ({ id, kind: "insertion", section: "doc.md", newText: id });

const delivery = (changeSetId: string, ids: string[], generation = "rev-1") =>
  createChangeSetCard(changeSetId, "agent summary", ids.map(change), { doc: "doc.md", generation });

const build = (run: Partial<BatchRunDelivery>) =>
  batchChangeSetCardFor({ runId: "run-1", deliveries: [], replies: [], threads: [], ...run });

describe("timeline/batchChangeSetCard", () => {
  it("raises no card before the run has delivered anything", () => {
    expect(build({ threads: [thread("a"), thread("b")] })).toBeUndefined();
  });

  it("groups each delivered change under every comment its link names, counting it once", () => {
    const card = build({
      deliveries: [delivery("cs-1", ["c1", "c2"]), delivery("cs-2", ["c3"], "rev-2")],
      threads: [
        thread("a", { body: "finding A", linked_changes: linked("c1", "c2") }),
        thread("b", { body: "finding B", linked_changes: linked("c2", "c3") }),
        thread("c", { body: "untouched" }),
      ],
    });

    expect(card?.commentGroups?.map((group) => group.label)).toEqual(["finding A", "finding B"]);
    expect(card?.changes.map((c) => [c.id, c.commentIds])).toEqual([
      ["c1", ["a"]],
      ["c2", ["a", "b"]],
      ["c3", ["b"]],
    ]);
    // The latest delivery names the parse the live field now holds (UXR-Q4).
    expect(card?.doc).toBe("doc.md");
    expect(card?.generation).toBe("rev-2");
    expect(card?.changeSetIds).toEqual(["cs-1", "cs-2"]);
    expect(card?.summary).toBe("Addressed 2 comments.");
    expect(card?.id).toBe("batch-address-run-1");
    expect(card?.runId).toBe("run-1");
  });

  it("counts replies and defenses apart, and lists a defended comment only as a defense", () => {
    const card = build({
      replies: [
        { threadId: "a", defense: false },
        { threadId: "a", defense: false },
        { threadId: "b", defense: true },
      ],
      threads: [thread("a", { body: "finding A" }), thread("b", { body: "daily wording" })],
    });

    expect(card?.replyCount).toBe(2);
    expect(card?.commentGroups?.map((group) => group.commentId)).toEqual(["a"]);
    expect(card?.defenses).toEqual([{ commentId: "b", label: "daily wording" }]);
    expect(card?.summary).toBe("Addressed 2 comments.");
  });

  it("lists every defense the run posted, including two on one comment", () => {
    const card = build({
      replies: [{ threadId: "a", defense: true }, { threadId: "a", defense: true }],
      threads: [thread("a", { body: "daily wording" })],
    });

    expect(card?.defenses).toEqual([
      { commentId: "a", label: "daily wording" },
      { commentId: "a", label: "daily wording" },
    ]);
    expect(card?.summary).toBe("Addressed 1 comment.");
  });

  it("labels a group from the anchored quote when the thread has one", () => {
    const anchor = {
      offset: 6, length: 5, text_snapshot: "brave",
      context_before: "Hello ", context_after: " world", base_revision: "rev-1",
    };
    const card = build({
      deliveries: [delivery("cs-1", ["c1"])],
      threads: [thread("a", { body: "Stronger.", anchor, linked_changes: linked("c1") })],
    });

    expect(card?.commentGroups?.[0].label).toBe("brave");
  });

  // Severity is unvalidated on the wire: only a ratified spelling earns a chip (#537), and an
  // Object.prototype key must not reach the lookup as an inherited builtin.
  it("maps only ratified severity spellings to a chip", () => {
    const severities = ["high", "M", "low", "Critical", null, "cosmetic", "housekeeping", "__proto__"];
    const card = build({
      replies: severities.map((_, index) => ({ threadId: `t${index}`, defense: false })),
      threads: severities.map((severity, index) => thread(`t${index}`, { severity })),
    });

    expect(card?.commentGroups?.map((group) => group.severity)).toEqual([
      "H", "M", "L", "C", undefined, undefined, undefined, undefined,
    ]);
  });
});
