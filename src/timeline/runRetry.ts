// ABOUTME: J7's [Retry from here] rules: which interrupted runs still have something to send, and
// ABOUTME: which comments a retry may target. Pure, so the card and the press apply one answer.
import { isHeldByLiveRun, type CommentThread } from "../comments/types";
import type { AgentWorkingCard, BatchDelivery, RunOrigin } from "./types";

/** The reply a comment run's retry posts (J7): it names the agent even where the first post named a
 * skill. */
export const AGENT_MENTION = "@agent";

/** Open, and held by no live or queued run: what a retry may start a run on. */
export function isRetryTarget(
  thread: CommentThread | undefined,
  liveRunIds: readonly string[],
  terminalRunIds: readonly string[],
): thread is CommentThread {
  return thread !== undefined && thread.withdrawn_at == null && !thread.resolved
    && !isHeldByLiveRun(thread, liveRunIds, terminalRunIds);
}

/** The comments an `Address all` run delivered nothing for that its retry may target. */
export function batchRetryTargets(
  delivery: BatchDelivery,
  threads: readonly CommentThread[],
  liveRunIds: readonly string[],
  terminalRunIds: readonly string[],
): string[] {
  return delivery.undelivered
    .map(({ commentId }) => threads.find((thread) => thread.id === commentId))
    .filter((thread): thread is CommentThread => isRetryTarget(thread, liveRunIds, terminalRunIds))
    .map((thread) => thread.id);
}

/** What a failed run's retry starts from. */
export type RetryPlan =
  | RunOrigin
  | { kind: "batch"; path: string; delivery: BatchDelivery };

/** `undefined` for a run that did not fail, has used its retry, or never recorded what started it. */
export function retryPlan(card: AgentWorkingCard): RetryPlan | undefined {
  if (card.phase.phase !== "failed" || card.retried) return undefined;
  if (card.batchRun) {
    return card.batchDelivery && { kind: "batch", path: card.batchRun.path, delivery: card.batchDelivery };
  }
  return card.origin;
}
