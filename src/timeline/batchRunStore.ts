// ABOUTME: Remembers which runs are `Address all` runs, and what each has delivered, across a webview
// ABOUTME: reload or panel remount, so a run's later deliveries join the same J4 Batch card.
import type { ChangeSetCard } from "./types";

/** `sessionStorage` lasts as long as the window, which no run outlives. */
const STORAGE_KEY = "emend.addressRuns.v1";

export interface SavedBatchRun {
  root: string;
  /** The document the run addresses. */
  path: string;
  /** The run's delivery cards for that document, in arrival order. */
  deliveries: ChangeSetCard[];
  /** When its revision card was first raised. */
  timestamp?: string;
  /** Targeted comments that admission was interrupted before reaching. */
  untouched?: string[];
}

function readAll(): Record<string, SavedBatchRun> {
  try {
    return JSON.parse(globalThis.sessionStorage.getItem(STORAGE_KEY) ?? "{}");
  } catch {
    return {};
  }
}

/** The runs saved for `root`, by run id. */
export function loadBatchRuns(root: string | undefined): [string, SavedBatchRun][] {
  return Object.entries(readAll()).filter(([, run]) => run.root === root);
}

/** Drops a run that was never admitted. */
export function forgetBatchRun(runId: string): void {
  try {
    const runs = readAll();
    delete runs[runId];
    globalThis.sessionStorage.setItem(STORAGE_KEY, JSON.stringify(runs));
  } catch {
    // As above: nothing was saved to drop.
  }
}

export function saveBatchRun(
  runId: string,
  { root, path, deliveries, timestamp, untouched }: SavedBatchRun,
): void {
  try {
    const runs = { ...readAll(), [runId]: { root, path, deliveries, timestamp, untouched } };
    globalThis.sessionStorage.setItem(STORAGE_KEY, JSON.stringify(runs));
  } catch {
    // Without storage the run is still tracked until the panel remounts.
  }
}
