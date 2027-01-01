// ABOUTME: Builds the J4 batch grouped-by-comment `ChangeSetCard` (FR-CMT-5) from what one
// ABOUTME: `Address all` run delivered: its changes, and the replies and defenses it posted.
import { ratifiedSeverityLetter } from "../comments/severity";
import type { CommentThread } from "../comments/types";
import type { PostedReply } from "./agentActivity";
import {
  createChangeSetCard,
  type BatchDelivery,
  type BatchTarget,
  type ChangeSetCard,
  type ChangeSetCommentGroup,
  type ChangeSetSeverity,
} from "./types";

/**
 * Maps a thread's free-form `severity` string to the chip's ratified four-letter vocabulary.
 * Unlike `comments/severity.ts`'s `severityLetter` (which guesses a first letter for an
 * unrecognized string, correct for a single-thread card that always has *some* severity to show),
 * an unranked value here renders **no chip at all** — matching `ChangeSetCard`'s own "a group with
 * no severity renders its label and count with no chip" contract, which only the four ratified
 * letters may satisfy. `ratifiedSeverityLetter` matches the *input* against the ratified spellings
 * directly rather than round-tripping through `severityLetter`'s guessing fallback, which would
 * otherwise leak any free-form value starting with c/h/m/l ("cosmetic", "housekeeping") through as
 * a guessed match (review finding, #537).
 */
function commentSeverity(severity: string | null): ChangeSetSeverity | undefined {
  return severity === null ? undefined : ratifiedSeverityLetter(severity);
}

/** A short label for a group's `▸` header (ux-design.md's "Eph 4:22 quote" mock) — the anchored
 * passage a reviewer/finding quoted, or the comment's own body for a document-level thread
 * (`anchor: null`, FR-CMT-1) with no passage to quote. */
function commentLabel(thread: CommentThread): string {
  return thread.anchor?.text_snapshot || thread.body;
}

/** The quote alone would not tell two comments on one passage apart. */
function deliveryLabel(thread: CommentThread): string {
  return thread.anchor ? `${thread.anchor.text_snapshot} — ${thread.body}` : thread.body;
}

/** `ids` as targets, each labelled by its last entry in `threads`. */
export function batchTargets(ids: string[], threads: CommentThread[]): BatchTarget[] {
  const byId = new Map(threads.map((thread) => [thread.id, thread]));
  return ids.map((commentId) => {
    const thread = byId.get(commentId);
    return { commentId, label: thread ? deliveryLabel(thread) : "a comment" };
  });
}

/** Which of an interrupted run's targeted comments had something delivered for them. A comment is
 * targeted if the run holds it, linked a change to it, or if it is among the admission's `targets`,
 * which include those admission was interrupted before reaching; one skipped at admission is none of
 * these. `linked` is the run's history, which keeps comments that `threads` no longer shows. */
export function batchDeliveryFor(
  { runId, threads, linked, replies, targets = [] }: {
    runId: string; threads: CommentThread[]; linked: string[]; replies: PostedReply[]; targets?: BatchTarget[];
  },
): BatchDelivery {
  const targeted = new Set([
    ...threads.filter((thread) => thread.targeting_run_ids.includes(runId)).map((thread) => thread.id),
    ...targets.map((target) => target.commentId),
    ...linked,
  ]);
  const saved = new Map(targets.map((target) => [target.commentId, target.label]));
  const delivered = new Set([...linked, ...replies.map((reply) => reply.threadId)]);
  const byId = new Map(threads.map((thread) => [thread.id, thread]));
  const undelivered = [...targeted]
    .filter((id) => !delivered.has(id))
    .map((commentId) => {
      const thread = byId.get(commentId);
      const label = thread && thread.withdrawn_at == null
        ? deliveryLabel(thread) : saved.get(commentId) ?? "a comment";
      return { commentId, label };
    });
  return { delivered: targeted.size - undelivered.length, undelivered };
}

export interface BatchRunDelivery {
  runId: string;
  /** This run's delivery cards, oldest first. */
  deliveries: ChangeSetCard[];
  /** What the run posted, known once it ends. */
  replies: PostedReply[];
  /** The document's threads as last read: the one record of which comment a change answers. */
  threads: CommentThread[];
  /** The latest read failed, so `threads` may lack the links to what was just delivered. */
  linksUnread?: boolean;
}

/**
 * The one revision card of an `[Address all…]` run (FR-CMT-5/D8, ux-design.md J4 Batch), grouped by
 * comment. A change that answers two comments is listed under both and counted once. A comment the
 * agent only defended is listed apart (⚑). Returns `undefined` until the run has delivered
 * something, so no card says comments were addressed before then.
 *
 * With `linksUnread`, the card lists what was delivered without saying which comments it answers.
 */
export function batchChangeSetCardFor(
  { runId, deliveries, replies, threads, linksUnread }: BatchRunDelivery,
  { timestamp }: { timestamp?: string } = {},
): ChangeSetCard | undefined {
  // A run may write several documents. Each change then names its own, and the parse it came from.
  const spansDocuments = new Set(deliveries.map((card) => card.doc)).size > 1;
  const delivered = deliveries.flatMap((card) =>
    spansDocuments ? card.changes.map((change) => ({ ...change, doc: card.doc })) : card.changes);
  if (delivered.length === 0 && replies.length === 0) return undefined;

  // The latest delivery names the parse the live tracked-change field holds now (UXR-Q4).
  const latest = deliveries[deliveries.length - 1];
  const changeSetId = latest?.changeSetId ?? runId;
  const replyCount = replies.filter((reply) => !reply.defense).length;
  const options = {
    id: `batch-address-${runId}`,
    timestamp,
    doc: latest?.doc,
    generation: latest?.generation,
    replyCount,
  };
  const identity = {
    runId,
    changeSetIds: deliveries.map((delivery) => delivery.changeSetId),
    // Oldest first, so each document's latest delivery wins (UXR-Q4).
    ...(spansDocuments
      ? { generations: Object.fromEntries(deliveries.map((card) => [card.doc, card.generation])) }
      : {}),
  };

  if (linksUnread) {
    const defenses = replies.filter((reply) => reply.defense).map(({ threadId }) => {
      const thread = threads.find((candidate) => candidate.id === threadId);
      return { commentId: threadId, label: thread ? commentLabel(thread) : "a comment" };
    });
    const card = createChangeSetCard(changeSetId, "Couldn’t read which comments this run answered.",
      delivered, { ...options, defenses, groupingUnavailable: true });
    return { ...card, ...identity };
  }

  const changes = delivered.map((change) => ({
    ...change,
    commentIds: threads
      .filter((thread) => thread.linked_changes.some((link) => link.change_id === change.id))
      .map((thread) => thread.id),
  }));

  const repliedIds = new Set(replies.filter((reply) => !reply.defense).map((reply) => reply.threadId));
  const changedIds = new Set(changes.flatMap((change) => change.commentIds));
  const commentGroups: ChangeSetCommentGroup[] = threads
    .filter((thread) => changedIds.has(thread.id) || repliedIds.has(thread.id))
    .map((thread) => ({
      commentId: thread.id,
      label: commentLabel(thread),
      severity: commentSeverity(thread.severity),
    }));
  // One entry for each defense posted, so a comment defended twice is listed twice.
  const defenses = threads.flatMap((thread) => replies
    .filter((reply) => reply.defense && reply.threadId === thread.id)
    .map(() => ({ commentId: thread.id, label: commentLabel(thread) })));

  const count = new Set([...commentGroups, ...defenses].map((entry) => entry.commentId)).size;
  const card = createChangeSetCard(
    changeSetId,
    `Addressed ${count} ${count === 1 ? "comment" : "comments"}.`,
    changes,
    { ...options, commentGroups, defenses },
  );
  return { ...card, ...identity };
}
