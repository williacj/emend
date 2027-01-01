// ABOUTME: Removes real e2e fixtures while ext4 is still writing one of their files, and reports the
// ABOUTME: removals that fail and the system call a slow one was waiting in (#443). Linux, ext4 TMPDIR.
//
// Usage: npm run repro:fixture-removal -- [folder on ext4, default TMPDIR] [MiB] [rounds] [limit ms]
import { closeSync, mkdirSync, openSync, readdirSync, readFileSync, readSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileSystemType } from "../e2e/support/removalStallEvidence.mjs";
import { tallyRemovals } from "./fixture-removal-tally.mjs";

const [folder = tmpdir(), ...numbers] = process.argv.slice(2);
const [mib = 512, rounds = 20, limitMs = 5_000] = numbers.map(Number);
// The fixture makes its folder under TMPDIR, as it does in the browser suite.
process.env.TMPDIR = path.resolve(folder);
mkdirSync(tmpdir(), { recursive: true });
/** A removal waiting this long is reported with the call it is waiting in. */
const REPORT_AFTER_MS = Math.min(1_000, limitMs / 2);
// x86-64 system call numbers of the calls Node's recursive removal makes with a path.
const REMOVAL_CALLS = { 6: "lstat", 84: "rmdir", 87: "unlink" };

if (process.platform !== "linux" || process.arch !== "x64") {
  throw new Error("this reads x86-64 Linux /proc entries");
}
const type = fileSystemType(tmpdir());
if (type !== "ext4") throw new Error(`TMPDIR must be on ext4, and ${tmpdir()} is on ${type}`);

/** The NUL-terminated string at `address` in this process. */
function stringAt(address) {
  const memory = openSync("/proc/self/mem", "r");
  try {
    const bytes = Buffer.alloc(4096);
    const read = readSync(memory, bytes, 0, bytes.length, Number(address));
    return bytes.subarray(0, read).toString().split("\0")[0];
  } finally {
    closeSync(memory);
  }
}

/** Each thread inside a removal call: its state, the call and path, and where the kernel holds it. */
function removalCalls() {
  return readdirSync("/proc/self/task").flatMap((thread) => {
    try {
      const read = (name) => readFileSync(`/proc/self/task/${thread}/${name}`, "utf8");
      const [number, first] = read("syscall").split(" ");
      const call = REMOVAL_CALLS[number];
      if (!call) return [];
      const state = read("stat").split(") ")[1][0];
      return [`state ${state} in ${call}(${stringAt(first)}), wchan ${read("wchan")}`];
    } catch {
      // The thread left the call between two of these reads.
      return [];
    }
  });
}

// `close_project` goes to the test driver; this stands in for it, since only the removal is measured.
// It closes each connection: a round can block past the keep-alive limit, and `fetch` would then
// reuse a socket the server had dropped.
const driver = createServer((request, response) => {
  response.setHeader("Connection", "close");
  response.end("{}");
});
await new Promise((resolve) => driver.listen(0, "127.0.0.1", resolve));
process.env.EMEND_E2E_TEST_DRIVER_URL = `http://127.0.0.1:${driver.address().port}`;
const { createFixtureProject } = await import("../e2e/support/fixtureProject.mjs");

const content = Buffer.alloc(mib * 1024 * 1024, "x");
const page = { isClosed: () => true, close: async () => {} };
const outcomes = [];
let slowest = 0;
for (let round = 1; round <= rounds; round += 1) {
  const project = createFixtureProject("seed");
  // Rewriting a file from empty makes ext4 start writing it back as it is closed.
  project.overwrite(content);
  const startedAt = Date.now();
  let reported = false;
  const watch = setInterval(() => {
    const waited = Date.now() - startedAt;
    if (reported || waited < REPORT_AFTER_MS) return;
    const calls = removalCalls();
    if (calls.length === 0) return;
    reported = true;
    const left = readdirSync(project.root, { recursive: true }).join(", ") || "(none)";
    console.log(`round ${round}, after ${waited}ms: ${calls.join("; ")}; listing: ${left}`);
  }, 10);
  try {
    await project.cleanup(page, { budgets: { removeDirectory: limitMs } });
    outcomes.push(null);
  } catch (error) {
    outcomes.push(error);
    console.log(`round ${round} failed: ${error.message}`);
  } finally {
    clearInterval(watch);
  }
  const took = Date.now() - startedAt;
  slowest = Math.max(slowest, took);
  console.log(`round ${round}: teardown ${took}ms`);
  rmSync(project.root, { recursive: true, force: true });
}
driver.close();
const { line, failed } = tallyRemovals(outcomes, limitMs);
console.log(`${line}; slowest teardown ${slowest}ms (${mib} MiB file, ${type})`);
process.exitCode = failed ? 1 : 0;
