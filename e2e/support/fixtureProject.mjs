// ABOUTME: Creates a throwaway project folder with one markdown file for the e2e walking
// ABOUTME: skeleton (test-plan §4) — a real directory on real disk, never a mocked filesystem.
import { mkdtempSync, readdirSync, readFileSync, realpathSync, unlinkSync, writeFileSync } from "node:fs";
import { rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { holdFiles } from "./heldFiles.mjs";
import { observeRemoval, reportRemovalStall } from "./removalStallEvidence.mjs";
import { closeProject } from "./testDriverClient.mjs";

// Playwright bounds most tests at 30 seconds (`playwright.config.mjs`); a few (#1317) carry a
// wider per-test/describe budget for measured, unrelated reasons. Each teardown step here is
// bounded well inside even the tightest 30s case, so a stalled teardown reports *which* await
// stalled instead of spending the whole bound and reporting only "Test timeout of 30000ms
// exceeded" (#1554). The sum leaves the failing test room to report, and no healthy step comes
// close: a whole teardown is milliseconds.
const CLEANUP_BUDGETS_MS = Object.freeze({
  closeProject: 8_000,
  pageClose: 5_000,
  removeDirectory: 5_000,
  // Spent only after a removal has already failed, on finding out why (#361).
  stallEvidence: 5_000,
});
/** A step that completes this slowly is the same evidence one turn before it becomes a failure. */
const SLOW_STEP_MS = 1_000;
/** How many surviving directory entries a stalled removal names before summarizing the rest. */
const REPORTED_ENTRIES = 5;

/**
 * Awaits `work`, rejecting with `describeStall()` if it has not settled within `budgetMs`. The
 * timer never keeps a run alive: it is cleared as soon as either outcome arrives.
 */
async function bounded(work, budgetMs, describeStall) {
  const settled = Promise.resolve(work);
  // A rejection arriving after the budget already lost the race is still handled here, so a stalled
  // step cannot also surface as an unhandled rejection in an unrelated later test.
  settled.catch(() => {});
  let timer;
  try {
    return await Promise.race([
      settled,
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error(describeStall())), budgetMs);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}

/** Every file under `dir`, and every directory holding none, as paths relative to `root`. */
function survivingPaths(root, dir = root) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    const relative = path.relative(root, full);
    if (!entry.isDirectory()) return [relative];
    try {
      const inside = survivingPaths(root, full);
      return inside.length > 0 ? inside : [`${relative}${path.sep}`];
    } catch (error) {
      // Gone since it was listed: the removal still running took it.
      if (error?.code === "ENOENT") return [];
      return [`${relative}${path.sep} (unreadable: ${error?.code ?? error?.message})`];
    }
  });
}

/** The paths still under `root`, naming what a stalled removal was unable to delete. */
function describeEntries(root) {
  try {
    const entries = survivingPaths(root);
    if (entries.length === 0) return "(none)";
    const shown = entries.slice(0, REPORTED_ENTRIES).join(", ");
    return entries.length > REPORTED_ENTRIES ? `${shown} (${entries.length} total)` : shown;
  } catch (error) {
    // A removal can finish before a limit it passed is noticed.
    if (error?.code === "ENOENT") return "(none)";
    return `unreadable (${error?.code ?? error?.message})`;
  }
}

/**
 * Removes the fixture tree, retrying the one race that is expected here and bounded by `budgetMs`.
 *
 * `ENOTEMPTY` means a writer that had already started put an entry back between a removal pass's
 * own readdir and its rmdir (#1383) — retried across event-loop turns so the writer can finish. Any
 * other error is this teardown's own failure and reaches the caller unchanged. Both the retry loop
 * and a single `rm` call that never settles are bounded, so neither can spin unobserved (#1554).
 *
 * Past `budgetMs` the removal has failed. It is left running for up to `evidenceMs` more while the
 * evidence of the stall is collected (#361), and fails whatever it then does.
 */
async function removeDirectory(root, budgetMs, evidenceMs) {
  const startedAt = Date.now();
  const giveUpAt = startedAt + budgetMs + evidenceMs;
  let attempts = 0;
  let lastCode = "none";
  let failure;
  const stalled = () =>
    `directory removal did not settle within ${budgetMs}ms after ${attempts} ` +
    `attempt${attempts === 1 ? "" : "s"}; ` +
    `last error ${lastCode}; remaining entries: ${describeEntries(root)}`;
  const observation = observeRemoval(startedAt);
  const attempted = async () => {
    for (;;) {
      attempts += 1;
      try {
        // `rm` retries this race internally too, so a pass can spin inside one call and never come
        // back to this loop's own deadline check.
        await rm(root, { recursive: true, force: true });
        return;
      } catch (error) {
        if (error?.code !== "ENOTEMPTY") throw error;
        lastCode = error.code;
        if (Date.now() >= giveUpAt) throw error;
        await new Promise((resolve) => setImmediate(resolve));
      }
    }
  };
  // Inside the budget, so a stall in opening the files fails and is reported like any other.
  const retried = async () => {
    const release = await holdFiles(root);
    try {
      await attempted();
    } finally {
      release();
    }
  };

  // Closed as the removal settles, ahead of anything waiting on it.
  const removal = retried().finally(observation.end);
  // Asked of the clock once the removal has settled: a busy event loop runs the limit's timer late,
  // and the removal can then settle past the limit before the timer does (#443).
  const settledLate = () => observation.end().elapsedMs > budgetMs;
  // A removal the budget gave up on keeps running. If it goes on to finish, say how long it took,
  // however late: that tells a slow removal from one that never ends.
  removal
    .then(() => {
      if (failure === undefined && !settledLate()) return;
      console.warn(
        `fixture cleanup: directory removal completed after ${Date.now() - startedAt}ms, ` +
          `past its ${budgetMs}ms budget [root ${root}]`,
      );
    })
    // A late failure is not a completion, and it is handled below. A line that cannot be printed has
    // nowhere else to go; neither may replace the removal's own failure.
    .catch(() => {});

  let thrown;
  try {
    await bounded(removal, budgetMs, () => {
      // Taken at the limit, so it names what was left then rather than after the evidence.
      failure = stalled();
      return failure;
    });
  } catch (error) {
    thrown = error;
  }
  if (failure === undefined && settledLate()) {
    lastCode = thrown?.code ?? lastCode;
    failure = stalled();
    thrown = new Error(failure, { cause: thrown });
  }
  if (failure !== undefined) {
    await reportRemovalStall({
      root,
      failure,
      removal,
      budgetMs,
      limitMs: evidenceMs,
      observation,
    });
  }
  if (thrown) throw thrown;
}

/** Closes the page unless it is already closed, bounded so an unresponsive browser is reported. */
async function closePage(page, budgetMs) {
  if (page.isClosed()) return;
  await bounded(page.close(), budgetMs, () => `page.close did not settle within ${budgetMs}ms`);
}

/**
 * Runs one teardown step, recording what it cost. A failure names the step, its elapsed time, the
 * fixture root, and every step that had already completed — the evidence that says which of the
 * three awaits stalled (#1554).
 */
async function cleanupStep(completed, root, name, run) {
  const startedAt = Date.now();
  try {
    await run();
  } catch (error) {
    const context = completed.length === 0 ? "" : `; completed ${completed.join(", ")}`;
    throw new Error(
      `fixture cleanup failed at ${name} after ${Date.now() - startedAt}ms ` +
        `[root ${root}${context}]: ${error.message}`,
      { cause: error },
    );
  }
  const elapsed = Date.now() - startedAt;
  completed.push(`${name} in ${elapsed}ms`);
  if (elapsed >= SLOW_STEP_MS) {
    console.warn(`fixture cleanup: ${name} took ${elapsed}ms [root ${root}]`);
  }
}

/**
 * @param {string | NodeJS.ArrayBufferView} initialContent
 * @returns {{
 *   root: string,
 *   path: string,
 *   readSaved: (relPath?: string) => string,
 *   addFile: (relPath: string, content: string | NodeJS.ArrayBufferView) => string,
 *   removeFile: (relPath?: string) => void,
 *   overwrite: (content: string, relPath?: string) => void,
 *   cleanup: (
 *     page: { close: () => Promise<void>, isClosed: () => boolean },
 *     options?: { budgets?: Partial<typeof CLEANUP_BUDGETS_MS> },
 *   ) => Promise<void>,
 * }}
 */
export function createFixtureProject(initialContent) {
  // The canonical long path: hosted Windows runners give tmpdir() as an 8.3 short name
  // (RUNNER~1), which the app canonicalizes away and J7's literal command grammar refuses (#54).
  const root = realpathSync.native(mkdtempSync(path.join(tmpdir(), "emend-e2e-")));
  const relPath = "notes.md";
  writeFileSync(path.join(root, relPath), initialContent);

  return {
    root,
    path: relPath,
    readSaved: (target = relPath) => readFileSync(path.join(root, target), "utf8"),
    // Adds a second (third, ...) file to the same project — P2a-6's multi-tab/session-restore
    // journeys need more than one document open at once.
    addFile: (target, content) => {
      writeFileSync(path.join(root, target), content);
      return target;
    },
    // Removes a fixture file after the project-files snapshot has observed it, so J2 can exercise
    // the real activation-raced-with-disappearance edge through D23 rather than mocking IPC.
    removeFile: (target = relPath) => unlinkSync(path.join(root, target)),
    // Overwrites an existing file's content directly on disk (default: the seeded doc) — a real
    // filesystem mutation standing in for "the user kept typing since the agent last read this"
    // (TD-7's own rust unit-test precedent, a mid-test `fs::write`), not a mock: nothing about the
    // app's own read/write path is touched, only the state it reads next.
    overwrite: (content, target = relPath) => writeFileSync(path.join(root, target), content),
    // Closes the backend project while the page is still live, then the page so no new frontend
    // write can start, then removes the tree — each step bounded and named, so a teardown that
    // stalls says which await stalled instead of exhausting Playwright's test timeout (#1554).
    cleanup: async (page, { budgets } = {}) => {
      const limits = { ...CLEANUP_BUDGETS_MS, ...budgets };
      const completed = [];
      const steps = [
        ["close_project", () => closeProject({ timeoutMs: limits.closeProject })],
        ["page.close", () => closePage(page, limits.pageClose)],
        ["directory removal", () => removeDirectory(root, limits.removeDirectory, limits.stallEvidence)],
      ];
      for (const [name, run] of steps) await cleanupStep(completed, root, name, run);
    },
  };
}
