// ABOUTME: Collects what the machine was doing when a fixture folder removal passed its time limit:
// ABOUTME: file system type, event-loop delay, a probe file beside the folder, and how the removal ended.
import { readFileSync } from "node:fs";
import { unlink, writeFile } from "node:fs/promises";
import path from "node:path";

const SAMPLE_INTERVAL_MS = 10;

const describeError = (error) => error?.code ?? error?.message ?? String(error);

/**
 * Observes a removal begun at `startedAt`, sampling how late the event loop runs a short timer.
 * The first call of `end()` closes the observation: it fixes how long it ran and the longest delay
 * in it, counting the wait still in progress. Later calls answer the same, so nothing done after
 * the removal, or after the wait for it, can change either figure.
 */
export function observeRemoval(startedAt) {
  let ended;
  let last = performance.now();
  let longest = 0;
  const sample = () => {
    const now = performance.now();
    longest = Math.max(longest, now - last - SAMPLE_INTERVAL_MS);
    last = now;
  };
  const timer = setInterval(sample, SAMPLE_INTERVAL_MS);
  timer.unref();
  return {
    end: () => {
      if (!ended) {
        sample();
        clearInterval(timer);
        ended = { elapsedMs: Date.now() - startedAt, longestDelayMs: Math.round(longest) };
      }
      return ended;
    },
  };
}

/**
 * The type of the file system holding `dir`, from the mount table. The read is synchronous on
 * purpose: `/proc` never waits on a disk, while an asynchronous read would queue behind the very
 * calls that may be stalled.
 */
export function fileSystemType(dir) {
  // mountinfo writes spaces and other separators in a mount point as three-digit octal escapes.
  const unescape = (field) =>
    field.replace(/\\([0-7]{3})/g, (_, octal) => String.fromCharCode(Number.parseInt(octal, 8)));
  let found = { mountPoint: "", type: "unknown (no mount holds it)" };
  for (const line of readFileSync("/proc/self/mountinfo", "utf8").split("\n")) {
    const [mount, fileSystem] = line.split(" - ");
    if (!fileSystem) continue;
    const mountPoint = unescape(mount.split(" ")[4]);
    const holds = dir === mountPoint || dir.startsWith(path.join(mountPoint, path.sep));
    // The longest mount point wins, and of two on the same point the later one covers the earlier.
    if (holds && mountPoint.length >= found.mountPoint.length) {
      found = { mountPoint, type: fileSystem.split(" ")[0] };
    }
  }
  return found.type;
}

/** Writes and deletes a small file next to `root`, and says how long that took. */
async function probeBeside(root) {
  const file = path.join(path.dirname(root), `.emend-stall-probe-${path.basename(root)}`);
  const startedAt = Date.now();
  try {
    await writeFile(file, "probe");
    await unlink(file);
    return `took ${Date.now() - startedAt}ms`;
  } catch (error) {
    return `failed after ${Date.now() - startedAt}ms (${describeError(error)})`;
  }
}

/** Resolves to `work`'s value, or to `fallback()` if it has not settled within `limitMs`. */
async function within(work, limitMs, fallback) {
  let timer;
  try {
    return await Promise.race([
      work,
      new Promise((resolve) => {
        timer = setTimeout(() => resolve(fallback()), limitMs);
      }),
    ]);
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Prints the evidence for a removal of `root` that passed its time limit, each line as soon as it is
 * known, so that a test timeout arriving meanwhile cannot lose what was already found. The probe and
 * the wait for the removal run together, so the whole collection takes at most `limitMs`. It never
 * rejects: the removal's own failure is the one to report.
 *
 * @param {{
 *   root: string,
 *   failure: string,
 *   removal: Promise<unknown>,
 *   budgetMs: number,
 *   limitMs: number,
 *   observation: ReturnType<typeof observeRemoval>,
 * }} stall
 */
export async function reportRemovalStall({
  root,
  failure,
  removal,
  budgetMs,
  limitMs,
  observation,
}) {
  const report = (line) => console.warn(`fixture cleanup evidence: ${line} [root ${root}]`);
  const attempt = async (name, collect) => {
    try {
      report(`${name}: ${await collect()}`);
    } catch (error) {
      try {
        report(`${name}: unavailable (${describeError(error)})`);
      } catch {
        // Nowhere left to say it; the removal's failure still reaches the test.
      }
    }
  };

  await attempt("failure", () => `${failure}; collecting evidence for at most ${limitMs}ms`);
  await attempt("file system type", () =>
    process.platform === "linux" ? fileSystemType(root) : `not read on ${process.platform}`,
  );
  await Promise.all([
    attempt("small file write and delete beside the folder", () =>
      within(probeBeside(root), limitMs, () => `did not finish within ${limitMs}ms`),
    ),
    attempt("removal afterwards", () => {
      const ended = (how) =>
        `${how} ${observation.end().elapsedMs}ms after it started (time limit ${budgetMs}ms)`;
      return within(
        removal.then(
          () => ended("finished"),
          (error) => ended(`failed with ${describeError(error)}`),
        ),
        limitMs,
        () => ended("had not finished"),
      );
    }),
  ]);
  await attempt("longest event-loop delay during the removal", () => {
    const { longestDelayMs, elapsedMs } = observation.end();
    return `${longestDelayMs}ms over ${elapsedMs}ms`;
  });
}
