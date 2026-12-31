// ABOUTME: J7's account of what a stopped or failed run left behind (#333) — the `Completed` line's
// ABOUTME: wording, and which delivery [Review what landed] brings into view.
import { isSupportedDocumentPath } from "../stores/project";
import type { LandedWork } from "./agentActivity";

function counted(count: number, one: string, many = `${one}s`): string[] {
  return count === 0 ? [] : [`${count} ${count === 1 ? one : many}`];
}

function named(verb: string, paths: string[]): string[] {
  return paths.length === 0 ? [] : [`${verb} ${[...new Set(paths)].join(", ")}`];
}

export function completedLine(landed: LandedWork[]): string {
  let changes = 0;
  let comments = 0;
  let replies = 0;
  const created: string[] = [];
  const written: string[] = [];
  for (const item of landed) {
    if (item.kind === "changes") changes += item.count;
    else if (item.kind === "comment") comments += 1;
    else if (item.kind === "reply") replies += 1;
    else if (item.kind === "document") created.push(item.path);
    else written.push(item.path);
  }
  const pieces = [
    ...counted(changes, "change"),
    ...counted(comments, "comment"),
    ...counted(replies, "reply", "replies"),
    ...named("created", created),
    ...named("wrote", written),
  ];
  return `Completed: ${pieces.join(", ")}`;
}

export type ReviewTarget =
  | { kind: "change-set"; changeSetId: string }
  | { kind: "thread"; doc: string; threadId: string }
  | { kind: "document"; path: string };

/** One delivery to show: a change set whose card the Timeline holds, else a comment, else a
 * document. `null` when the run delivered no card and no document Emend can open (FR-ED-9), which
 * is also when [Review what landed] is not offered. */
export function reviewTarget(
  landed: LandedWork[],
  hasChangeSetCard: (changeSetId: string) => boolean,
): ReviewTarget | null {
  for (const item of landed) {
    if (item.kind === "changes" && hasChangeSetCard(item.changeSetId)) {
      return { kind: "change-set", changeSetId: item.changeSetId };
    }
  }
  for (const item of landed) {
    if ((item.kind === "comment" || item.kind === "reply")
      && item.doc !== null && isSupportedDocumentPath(item.doc)) {
      return { kind: "thread", doc: item.doc, threadId: item.threadId };
    }
  }
  const path = landed
    .flatMap((item) =>
      item.kind === "changes" ? [item.doc]
        : item.kind === "document" || item.kind === "file" ? [item.path]
          : [])
    .find(isSupportedDocumentPath);
  return path === undefined ? null : { kind: "document", path };
}
