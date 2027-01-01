// ABOUTME: Pins e2e fixture projects: a canonical root (#54) and bounded, step-naming teardown (#1554),
// ABOUTME: against real sockets, a real directory, and a real concurrent writer — no stubbed filesystem or fetch.
//
// #1383 made teardown await `close_project`, close the page, then retry real directory removal.
// Each of those three awaits was unbounded, so a stall consumed Playwright's whole 30s test bound
// and reported only "Test timeout of 30000ms exceeded" — naming none of the three (#1554). These
// cells drive the real `createFixtureProject(...).cleanup()` composition through the production
// `post()`/`fetch` seam and assert every stall fails inside its own budget carrying the step name.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { pbkdf2 } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import fsPromises from "node:fs/promises";
import { syncBuiltinESMExports } from "node:module";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import test, { after, mock } from "node:test";

/**
 * A real loopback TCP server standing in for the D23 driver's HTTP surface. `answers` decides
 * whether an arriving request gets a real reply or nothing at all — the stall cases need a driver
 * that accepts the connection and never answers it, exactly like the serial command lane behind a
 * blocked predecessor.
 */
async function startDriver() {
  const sockets = new Set();
  const driver = { answers: true };
  const server = createServer((socket) => {
    sockets.add(socket);
    let answered = false;
    socket.on("close", () => sockets.delete(socket));
    socket.on("error", () => {});
    socket.on("data", () => {
      if (answered || !driver.answers) return;
      answered = true;
      socket.end(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n" +
          "Connection: close\r\n\r\n{}",
      );
    });
  });
  await new Promise((resolve) => server.listen({ host: "127.0.0.1", port: 0 }, resolve));
  driver.url = `http://127.0.0.1:${server.address().port}`;
  driver.close = async () => {
    for (const socket of sockets) socket.destroy();
    await new Promise((resolve) => server.close(resolve));
  };
  return driver;
}

// One driver for the whole file: `testDriverClient.mjs` reads its URL once at import, so a second
// server on a second port would be unreachable from the already-loaded client.
const driver = await startDriver();
process.env.EMEND_E2E_TEST_DRIVER_URL = driver.url;
// A `file:` URL, never a resolved filesystem path: on Windows the path form starts `C:\`, which the
// ESM loader parses as the URL scheme `c:` and rejects with ERR_UNSUPPORTED_ESM_URL_SCHEME before a
// single test registers.
const { createFixtureProject } = await import(
  new URL("../e2e/support/fixtureProject.mjs", import.meta.url).href
);
const { tallyRemovals } = await import(new URL("./fixture-removal-tally.mjs", import.meta.url).href);

after(() => driver.close());

// A stalled removal can finish, and report it, after the cell that stalled it has ended. Those
// lines are held back from the run's output and handed to whichever cell asked for that root.
const completionWaiters = new Map();
// The evidence a stalled removal prints (#361), held back the same way for the cells to read.
const evidenceLines = [];
const evidenceSink = { hold: (line) => evidenceLines.push(line) };
const warn = console.warn.bind(console);
mock.method(console, "warn", (line) => {
  if (line.startsWith("fixture cleanup evidence: ")) return evidenceSink.hold(line);
  if (!line.includes("directory removal completed")) return warn(line);
  for (const [root, resolve] of completionWaiters) if (line.includes(root)) resolve(line);
});

/** The completion line the fixture prints for `root`; ask before the removal starts. */
function completionReport(root) {
  return new Promise((resolve) => completionWaiters.set(root, resolve));
}

/** Playwright's `Page` surface the fixture uses — the two methods its own JSDoc type names. */
function fakePage({ close = async () => {} } = {}) {
  let closed = false;
  return {
    isClosed: () => closed,
    close: async () => {
      await close();
      closed = true;
    },
  };
}

/** The rejection `cleanup` produced, or `null` when it resolved. */
function cleanupFailure(project, page, options) {
  return project.cleanup(page, options).then(
    () => null,
    (error) => error,
  );
}

test("a healthy teardown closes the project and page and removes the real directory", async () => {
  const project = createFixtureProject("# fixture\n");
  const page = fakePage();
  assert.deepEqual(readdirSync(project.root), ["notes.md"]);

  // Production budgets, not test-shrunk ones: the healthy path must clear the real defaults.
  await project.cleanup(page);

  assert.equal(page.isClosed(), true);
  assert.equal(existsSync(project.root), false);
});

test("a driver that never answers close_project fails inside its budget naming that step", async () => {
  // The measured stall shape (#1554): the D23 driver serves connections serially, so a connection
  // it accepts but never answers leaves `close_project` waiting with nothing to report.
  const project = createFixtureProject("# fixture\n");
  const page = fakePage();
  driver.answers = false;
  const startedAt = Date.now();
  try {
    const error = await cleanupFailure(project, page, { budgets: { closeProject: 250 } });
    const elapsed = Date.now() - startedAt;

    assert.ok(error, "expected the unanswered close_project to fail rather than hang");
    assert.match(error.message, /close_project/);
    assert.match(error.message, /did not respond within 250ms/);
    assert.ok(elapsed < 15_000, `expected a bounded failure, took ${elapsed}ms`);
    // The page and directory are untouched: the report names the step that actually stalled.
    assert.equal(page.isClosed(), false);
    assert.equal(existsSync(project.root), true);
  } finally {
    driver.answers = true;
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a page close that never settles fails inside its budget naming that step", async () => {
  const project = createFixtureProject("# fixture\n");
  const page = fakePage({ close: () => new Promise(() => {}) });
  try {
    const error = await cleanupFailure(project, page, { budgets: { pageClose: 250 } });

    assert.ok(error, "expected the unsettled page close to fail rather than hang");
    assert.match(error.message, /page\.close/);
    assert.match(error.message, /did not settle within 250ms/);
    // close_project already succeeded, so the report separates it from the step that stalled.
    assert.match(error.message, /completed close_project in \d+ms/);
    assert.equal(existsSync(project.root), true);
  } finally {
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a removal that cannot finish inside its budget names the step, its attempts, and what survived", async () => {
  const project = createFixtureProject("# fixture\n");
  // A real tree far too large to delete in the budget below — deterministic where a raced writer is
  // not, because `rm` cannot return before it has visited every entry.
  for (let index = 0; index < 10_000; index += 1) {
    writeFileSync(path.join(project.root, `entry-${index}.md`), "x");
  }
  try {
    const error = await cleanupFailure(project, fakePage(), { budgets: { removeDirectory: 25 } });

    assert.ok(error, "expected the unfinished removal to fail rather than run unbounded");
    assert.match(error.message, /directory removal/);
    assert.match(error.message, /did not settle within 25ms/);
    assert.match(error.message, /after \d+ attempts?/);
    assert.match(error.message, /remaining entries: .*total|remaining entries: \S/);
    // The two earlier steps are reported as completed, so the report names the one that stalled.
    assert.match(error.message, /completed close_project in \d+ms, page\.close in \d+ms/);
  } finally {
    // The removal this cell interrupted is still running over the same tree, and on Windows a
    // concurrent delete surfaces as EBUSY/EPERM rather than the ENOENT `force` absorbs — so this
    // cleanup retries to tolerate the concurrent deletion.
    rmSync(project.root, { recursive: true, force: true, maxRetries: 20, retryDelay: 50 });
  }
});

test("a directory a live writer keeps refilling still settles inside the removal budget", async (t) => {
  // POSIX-only: the retried race is #1383's `ENOTEMPTY`, what a POSIX kernel returns for an `rmdir`
  // that a concurrent create raced. Windows reports it as `EBUSY`/`EPERM`, which this loop has
  // never retried and this card does not change.
  if (process.platform === "win32") {
    t.skip("ENOTEMPTY is the POSIX spelling of the race this loop retries");
    return;
  }
  const project = createFixtureProject("# fixture\n");
  // A real second process writing into the real fixture directory — the production race #1383
  // found, not a stubbed `rm`. Which side wins a given pass is genuinely racy, so this cell pins
  // the property that is not: teardown settles, one way or the other, inside its own budget. Before
  // #1554 the same writer kept the retry loop spinning with no bound and no report at all.
  const writer = spawn(
    process.execPath,
    [
      "-e",
      "const {writeFileSync}=require('node:fs');const {join}=require('node:path');" +
        "let n=0;for(;;)writeFileSync(join(process.argv[1],`refill-${n++}`),'x');",
      project.root,
    ],
    { stdio: "ignore" },
  );
  try {
    // Condition-based, not a sleep: start removing only once the writer is demonstrably running.
    while (readdirSync(project.root).length < 2_000) await new Promise(setImmediate);
    const startedAt = Date.now();

    // A short evidence limit: the removal goes on retrying through it, and the writer fills the
    // temporary file system for as long as that lasts, to the cost of suites running beside this one.
    const error = await cleanupFailure(project, fakePage(), {
      budgets: { removeDirectory: 500, stallEvidence: 50 },
    });
    const elapsed = Date.now() - startedAt;

    assert.ok(elapsed < 10_000, `expected a bounded teardown, took ${elapsed}ms`);
    if (error) {
      assert.match(error.message, /directory removal/);
      assert.match(error.message, /did not settle within 500ms/);
      assert.match(error.message, /after \d+ attempts?/);
      assert.match(error.message, /remaining entries/);
    } else {
      assert.equal(existsSync(project.root), false);
    }
  } finally {
    writer.kill("SIGKILL");
    await new Promise((resolve) => writer.once("exit", resolve));
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a removal error that is not the retried race surfaces instead of consuming the budget", async (t) => {
  // The discriminating negative: only `ENOTEMPTY` is the raced-writer case worth retrying. Anything
  // else must reach the caller with its own code, not be retried until a budget expires.
  if (process.platform === "win32" || process.getuid?.() === 0) {
    t.skip("directory permissions gate removal this way only for a non-root POSIX user");
    return;
  }
  const project = createFixtureProject("# fixture\n");
  const locked = path.join(project.root, "locked");
  mkdirSync(locked);
  writeFileSync(path.join(locked, "kept.md"), "# kept\n");
  chmodSync(locked, 0o500);
  const startedAt = Date.now();
  try {
    const error = await cleanupFailure(project, fakePage(), {
      budgets: { removeDirectory: 5_000 },
    });

    assert.ok(error, "expected the unretried removal error to surface");
    assert.match(error.message, /directory removal/);
    assert.match(error.message, /EACCES|EPERM/);
    assert.doesNotMatch(error.message, /did not settle within/);
    assert.ok(Date.now() - startedAt < 5_000, "expected the error to surface without retrying");
  } finally {
    chmodSync(locked, 0o700);
    rmSync(project.root, { recursive: true, force: true });
  }
});

/**
 * Fills libuv's threadpool with real key derivations, so a removal started next cannot make its
 * first filesystem call until one of them finishes: far past the budget these cells give it.
 */
function occupyThreadpool() {
  for (let index = 0; index < Number(process.env.UV_THREADPOOL_SIZE ?? 4); index += 1) {
    pbkdf2("password", "salt", 1_000_000, 64, "sha512", () => {});
  }
}

test("a stalled removal names a surviving nested file by its path under the root", async () => {
  const project = createFixtureProject("# fixture\n");
  project.removeFile();
  const nested = path.join(".emend", "review", "pending.json");
  mkdirSync(path.join(project.root, path.dirname(nested)), { recursive: true });
  writeFileSync(path.join(project.root, nested), "{}");
  try {
    const error = await cleanupFailure(project, fakePage({ close: occupyThreadpool }), {
      budgets: { removeDirectory: 25 },
    });

    assert.ok(error, "expected the delayed removal to exceed its budget");
    assert.ok(
      error.message.endsWith(`remaining entries: ${nested}`),
      `expected the nested file to be named, got: ${error.message}`,
    );
  } finally {
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a removal that completes after its budget reports the root and how long it took", { timeout: 60_000 }, async () => {
  const project = createFixtureProject("# fixture\n");
  const lateReport = completionReport(project.root);
  try {
    const error = await cleanupFailure(project, fakePage({ close: occupyThreadpool }), {
      budgets: { removeDirectory: 25 },
    });
    assert.ok(error, "expected the delayed removal to exceed its budget");

    const line = await lateReport;
    const took = /directory removal completed after (\d+)ms/.exec(line);
    assert.ok(took, `expected a completion report, got: ${line}`);
    assert.ok(Number(took[1]) >= 25, `expected at least the budget, got: ${line}`);
    assert.ok(line.includes(`[root ${project.root}]`), `expected the root, got: ${line}`);
    assert.equal(existsSync(project.root), false);
  } finally {
    rmSync(project.root, { recursive: true, force: true });
  }
});

/** What the evidence about `root` says under `name`: the text between the label and the root. */
function evidence(root, name) {
  const prefix = `fixture cleanup evidence: ${name}: `;
  const suffix = ` [root ${root}]`;
  const line = evidenceLines.find((each) => each.startsWith(prefix) && each.endsWith(suffix));
  assert.ok(line, `expected evidence named "${name}", got:\n${evidenceLines.join("\n")}`);
  return line.slice(prefix.length, -suffix.length);
}

const PROBE = "small file write and delete beside the folder";
const AFTERWARDS = "removal afterwards";
const LOOP_DELAY = "longest event-loop delay during the removal";

/** Fails a removal of `project` by holding its first filesystem call past a 25ms budget. */
function stallRemoval(project, { stallEvidence, close = () => {} }) {
  const page = fakePage({
    close: async () => {
      occupyThreadpool();
      close();
    },
  });
  return cleanupFailure(project, page, { budgets: { removeDirectory: 25, stallEvidence } });
}

test("a removal past its limit states the file system, the probe, and when the removal finished", { timeout: 60_000 }, async () => {
  const project = createFixtureProject("# fixture\n");
  try {
    const error = await stallRemoval(project, { stallEvidence: 30_000 });

    assert.ok(error, "a removal that finishes late still fails the teardown");
    assert.match(error.message, /did not settle within 25ms.*remaining entries: notes\.md$/);
    assert.ok(evidence(project.root, "failure").includes("remaining entries: notes.md"));
    assert.match(evidence(project.root, "failure"), /collecting evidence for at most 30000ms$/);
    assert.match(evidence(project.root, PROBE), /^took \d+ms$/);
    const afterwards = /^finished (\d+)ms after it started \(time limit 25ms\)$/.exec(
      evidence(project.root, AFTERWARDS),
    );
    assert.ok(afterwards && Number(afterwards[1]) >= 25, evidence(project.root, AFTERWARDS));
    assert.match(evidence(project.root, LOOP_DELAY), /^\d+ms over \d+ms$/);
    // The probe cleans up after itself.
    assert.equal(existsSync(path.join(path.dirname(project.root), `.emend-stall-probe-${path.basename(project.root)}`)), false);
    assert.equal(existsSync(project.root), false);
  } finally {
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a removal past its limit names the type of the file system holding the folder", async (t) => {
  if (process.platform !== "linux") {
    t.skip("the file system type is read on Linux only");
    return;
  }
  const project = createFixtureProject("# fixture\n");
  // The system's own answer for the same folder, asked while the folder is certainly there.
  const expected = execFileSync("findmnt", ["-n", "-o", "FSTYPE", "-T", project.root], { encoding: "utf8" });
  try {
    await stallRemoval(project, { stallEvidence: 50 });

    assert.equal(evidence(project.root, "file system type"), expected.trim().split("\n").at(-1));
  } finally {
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("evidence that does not arrive within its limit is reported as unfinished", async () => {
  const project = createFixtureProject("# fixture\n");
  try {
    const startedAt = Date.now();
    const error = await stallRemoval(project, { stallEvidence: 50 });
    const elapsed = Date.now() - startedAt;

    assert.match(error.message, /did not settle within 25ms/);
    assert.equal(evidence(project.root, PROBE), "did not finish within 50ms");
    assert.match(evidence(project.root, AFTERWARDS), /^had not finished \d+ms after it started/);
    // The threadpool is held far longer than this, so waiting on either would show here.
    assert.ok(elapsed < 1_000, `expected the collection to stop at its limit, took ${elapsed}ms`);
  } finally {
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a removal past its limit states the longest event-loop delay during it", async () => {
  const project = createFixtureProject("# fixture\n");
  try {
    // Queued from the page close, so it runs once the removal is under way, and holds the loop.
    await stallRemoval(project, {
      stallEvidence: 50,
      close: () => setImmediate(() => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 300)),
    });

    const longest = Number.parseInt(evidence(project.root, LOOP_DELAY), 10);
    assert.ok(longest >= 250, `expected the 300ms hold to show, got ${longest}ms`);
  } finally {
    rmSync(project.root, { recursive: true, force: true });
  }
});

/** Holds the event loop for `ms`, as slow diagnostic output would. */
const holdLoop = (ms) => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

/** The delay and the interval it was measured over, as the evidence about `root` states them. */
function loopDelayEvidence(root) {
  const stated = evidence(root, LOOP_DELAY);
  const [, longest, over] = /^(\d+)ms over (\d+)ms$/.exec(stated);
  return { longest: Number(longest), over: Number(over) };
}

test("a pause after the removal finishes changes neither its duration nor its event-loop delay", { timeout: 60_000 }, async () => {
  const project = createFixtureProject("# fixture\n");
  let completedAfter;
  // The pause starts once the removal has finished and said so, before the evidence about it.
  completionWaiters.set(project.root, (line) => {
    completedAfter = Number(/completed after (\d+)ms/.exec(line)[1]);
    holdLoop(300);
  });
  try {
    await stallRemoval(project, { stallEvidence: 30_000 });

    const duration = Number(/^finished (\d+)ms/.exec(evidence(project.root, AFTERWARDS))[1]);
    const { longest, over } = loopDelayEvidence(project.root);
    assert.ok(duration <= completedAfter, `finished by ${completedAfter}ms, reported ${duration}ms`);
    assert.equal(over, duration);
    assert.ok(longest <= over, `a ${longest}ms delay cannot come from a ${over}ms removal`);
  } finally {
    completionWaiters.delete(project.root);
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a pause after the wait for the removal ends does not count towards its event-loop delay", async () => {
  const project = createFixtureProject("# fixture\n");
  const hold = mock.method(evidenceSink, "hold", (line) => {
    evidenceLines.push(line);
    if (line.includes(`${AFTERWARDS}: had not finished`)) holdLoop(300);
  });
  try {
    await stallRemoval(project, { stallEvidence: 50 });

    const waited = /^had not finished (\d+)ms/.exec(evidence(project.root, AFTERWARDS))[1];
    assert.equal(loopDelayEvidence(project.root).over, Number(waited));
  } finally {
    hold.mock.restore();
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a probe and a removal that both fail leave the removal's own failure message", { timeout: 60_000 }, async (t) => {
  if (process.platform === "win32" || process.getuid?.() === 0) {
    t.skip("directory permissions gate writes this way only for a non-root POSIX user");
    return;
  }
  // A fixture inside a scratch temporary folder, which can then refuse the probe its write.
  const scratch = mkdtempSync(path.join(tmpdir(), "emend-stall-"));
  const tmpBefore = process.env.TMPDIR;
  process.env.TMPDIR = scratch;
  const project = createFixtureProject("# fixture\n");
  if (tmpBefore === undefined) delete process.env.TMPDIR;
  else process.env.TMPDIR = tmpBefore;
  try {
    const error = await stallRemoval(project, {
      stallEvidence: 30_000,
      close: () => chmodSync(scratch, 0o500),
    });

    assert.match(error.message, /did not settle within 25ms.*remaining entries: notes\.md$/);
    assert.match(evidence(project.root, PROBE), /^failed after \d+ms \(EACCES\)$/);
    assert.match(evidence(project.root, AFTERWARDS), /^failed with EACCES \d+ms after it started/);
  } finally {
    chmodSync(scratch, 0o700);
    rmSync(scratch, { recursive: true, force: true });
  }
});

test("a failure while printing evidence does not replace the removal's own failure message", async () => {
  const project = createFixtureProject("# fixture\n");
  const refuse = () => {
    throw new Error("evidence could not be written");
  };
  const hold = mock.method(evidenceSink, "hold", refuse);
  // The removal settles while the evidence is still being collected, and saying so fails too.
  let completionAttempted = false;
  completionWaiters.set(project.root, () => {
    completionAttempted = true;
    refuse();
  });
  const unhandled = [];
  const record = (reason) => unhandled.push(reason.message);
  process.on("unhandledRejection", record);
  try {
    const error = await stallRemoval(project, { stallEvidence: 30_000 });
    // Unhandled rejections are raised between event-loop turns.
    await new Promise(setImmediate);

    assert.ok(hold.mock.callCount() > 0, "expected the evidence to have been attempted");
    assert.ok(completionAttempted, "expected the removal's completion to have been reported");
    assert.deepEqual(unhandled, []);
    assert.match(error.message, /did not settle within 25ms.*remaining entries: notes\.md$/);
  } finally {
    process.off("unhandledRejection", record);
    completionWaiters.delete(project.root);
    hold.mock.restore();
    rmSync(project.root, { recursive: true, force: true });
  }
});

test("a removal that finishes in time prints no stall evidence", async () => {
  const project = createFixtureProject("# fixture\n");

  await project.cleanup(fakePage());

  assert.equal(existsSync(project.root), false);
  assert.deepEqual(evidenceLines.filter((line) => line.includes(project.root)), []);
});

// #443: on ext4 an unlink that drops a file's last reference waits for any writeback of that file
// already under way, which on a busy disk outlasts the removal limit. A handle held across the
// removal moves that wait to the close, which the teardown does not wait for.
test("a removal holds each file open until the tree is gone", async (t) => {
  if (process.platform !== "linux") {
    t.skip("files are held across the removal on Linux only");
    return;
  }
  const project = createFixtureProject("# fixture\n");
  const nested = path.join(".emend", "review", "pending.json");
  mkdirSync(path.join(project.root, path.dirname(nested)), { recursive: true });
  writeFileSync(path.join(project.root, nested), "{}");
  // Real opens and closes, watched: which files were held, and what stood when each was let go.
  const held = [];
  const released = [];
  let allReleased;
  const release = new Promise((resolve) => (allReleased = resolve));
  const open = fsPromises.open;
  const watch = t.mock.method(fsPromises, "open", async (file, ...rest) => {
    const handle = await open(file, ...rest);
    const close = handle.close.bind(handle);
    held.push(path.relative(project.root, file));
    handle.close = async () => {
      const rootStood = existsSync(project.root);
      await close();
      released.push(rootStood);
      if (released.length === 2) allReleased();
    };
    return handle;
  });
  syncBuiltinESMExports();
  try {
    await project.cleanup(fakePage());

    assert.deepEqual(held.sort(), [nested, "notes.md"]);
    await release;
    assert.deepEqual(released, [false, false]);
  } finally {
    watch.mock.restore();
    syncBuiltinESMExports();
    rmSync(project.root, { recursive: true, force: true });
  }
});

// The repro command's last line is what its reader takes as the result (#443): a teardown that
// failed before the removal, or in it but inside the limit, is not a removal past its limit.
test("the removal repro counts only a removal past its limit against that limit", async () => {
  const projects = [1, 2, 3, 4].map(() => createFixtureProject("# fixture\n"));
  const [healthy, unanswered, unclosed, overrun] = projects;
  try {
    driver.answers = false;
    const closeProjectFailure = await cleanupFailure(unanswered, fakePage(), {
      budgets: { closeProject: 250 },
    });
    driver.answers = true;
    const pageCloseFailure = await cleanupFailure(
      unclosed,
      fakePage({ close: () => new Promise(() => {}) }),
      { budgets: { pageClose: 250 } },
    );
    const healthyOutcome = await cleanupFailure(healthy, fakePage());
    const overrunFailure = await stallRemoval(overrun, { stallEvidence: 50 });

    assert.deepEqual(
      tallyRemovals([healthyOutcome, closeProjectFailure, pageCloseFailure, overrunFailure], 25),
      {
        line: "1 of 2 removals failed their 25ms limit; 2 of 4 rounds failed before the removal began",
        failed: true,
      },
    );
    // A teardown that failed earlier still fails the run, though no removal passed its limit.
    assert.deepEqual(tallyRemovals([closeProjectFailure], 25), {
      line: "0 of 0 removals failed their 25ms limit; 1 of 1 rounds failed before the removal began",
      failed: true,
    });
    assert.deepEqual(tallyRemovals([healthyOutcome], 25), {
      line: "0 of 1 removals failed their 25ms limit",
      failed: false,
    });
  } finally {
    driver.answers = true;
    for (const project of projects) rmSync(project.root, { recursive: true, force: true });
  }
});

test("the removal repro reports a removal that failed inside its limit as another error", async (t) => {
  if (process.platform === "win32" || process.getuid?.() === 0) {
    t.skip("directory permissions gate removal this way only for a non-root POSIX user");
    return;
  }
  const project = createFixtureProject("# fixture\n");
  const locked = path.join(project.root, "locked");
  mkdirSync(locked);
  writeFileSync(path.join(locked, "kept.md"), "# kept\n");
  chmodSync(locked, 0o500);
  try {
    const refused = await cleanupFailure(project, fakePage());

    assert.deepEqual(tallyRemovals([refused], 5_000), {
      line: "0 of 1 removals failed their 5000ms limit; 1 removal failed with another error",
      failed: true,
    });
  } finally {
    chmodSync(locked, 0o700);
    rmSync(project.root, { recursive: true, force: true });
  }
});

/** The longest delay a timer takes: one set for this does not come due while a cell runs. */
const LONGEST_TIMER_MS = 2 ** 31 - 1;

// A busy event loop runs the limit's timer late, so a removal past its limit can settle before the
// timer does (#443). That order is set here, not left to how fast this host removes a file: the
// limit's timer is put off for good, the real removal is made, and the clock is taken past the
// limit before `settle` hands the result on.
async function assertLateRemovalFails(t, { settle = () => {}, lastError, afterwards }) {
  const project = createFixtureProject("# fixture\n");
  const setTimer = globalThis.setTimeout;
  const timers = t.mock.method(globalThis, "setTimeout", (callback, ms, ...args) =>
    setTimer(callback, ms === 25 ? LONGEST_TIMER_MS : ms, ...args),
  );
  const rm = fsPromises.rm;
  const watch = t.mock.method(fsPromises, "rm", async (target, options) => {
    await rm(target, options);
    if (target !== project.root) return;
    // By the clock the fixture reads: one wait can end a little short of it.
    const until = Date.now() + 100;
    while (Date.now() < until) holdLoop(until - Date.now());
    settle();
  });
  syncBuiltinESMExports();
  try {
    const error = await cleanupFailure(project, fakePage(), {
      budgets: { removeDirectory: 25, stallEvidence: 30_000 },
    });

    assert.ok(timers.mock.calls.some((call) => call.arguments[1] === 25), "the limit's timer was put off");
    assert.ok(error, "a removal past its 25ms limit fails the teardown");
    assert.match(error.message, /failed at directory removal .*did not settle within 25ms/);
    assert.ok(
      error.message.endsWith(`last error ${lastError}; remaining entries: (none)`),
      error.message,
    );
    assert.ok(evidence(project.root, "failure").includes("did not settle within 25ms"));
    assert.match(evidence(project.root, PROBE), /^took \d+ms$/);
    const took = afterwards.exec(evidence(project.root, AFTERWARDS));
    assert.ok(took && Number(took[1]) >= 100, evidence(project.root, AFTERWARDS));
    assert.match(evidence(project.root, LOOP_DELAY), /^\d+ms over \d+ms$/);
  } finally {
    watch.mock.restore();
    timers.mock.restore();
    syncBuiltinESMExports();
    rmSync(project.root, { recursive: true, force: true });
  }
}

test("a removal that succeeds past its limit before the timer runs still fails with its evidence", (t) =>
  assertLateRemovalFails(t, { lastError: "none", afterwards: /^finished (\d+)ms after it started/ }));

test("a removal that fails past its limit before the timer runs still fails with its evidence", (t) =>
  assertLateRemovalFails(t, {
    settle: () => {
      throw Object.assign(new Error("injected after the removal"), { code: "EIO" });
    },
    lastError: "EIO",
    afterwards: /^failed with EIO (\d+)ms after it started/,
  }));

// The app reports and compares canonical paths. A fixture root left as tmpdir() gave it differs on
// hosted Windows (an 8.3 RUNNER~1 short name) and on macOS (/var -> /private/var), and J7's literal
// command grammar refuses the short name's "~" (#54).
test("a fixture project's root is already its canonical path", () => {
  const project = createFixtureProject("# fixture\n");
  try {
    assert.equal(project.root, realpathSync.native(project.root));
  } finally {
    rmSync(project.root, { recursive: true, force: true });
  }
});
