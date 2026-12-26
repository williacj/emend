// ABOUTME: Runs the e2e cases quarantined out of the per-PR gate, for the daily run (test-plan §8b).
// ABOUTME: With none tagged it succeeds and says so, without starting the servers a run needs.
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const CLI = createRequire(import.meta.url).resolve('@playwright/test/cli');

/** Runs the Playwright CLI. A listing's output is returned to be read; a run's goes to the log. */
export function playwright(args) {
  const listing = args.includes('--list');
  const { status, stdout } = spawnSync(process.execPath, [CLI, ...args], {
    cwd: REPO_ROOT,
    encoding: 'utf8',
    stdio: ['ignore', listing ? 'pipe' : 'inherit', 'inherit'],
  });
  // A null status is a process killed by a signal, which is a failure.
  return { status: status ?? 1, stdout: stdout ?? '' };
}

export function runQuarantinedE2e({ invoke = playwright, log = console.log, tag = '@quarantine' } = {}) {
  const select = ['test', '--grep', tag];
  const listing = invoke([...select, '--list', '--pass-with-no-tests']);
  const total = listing.stdout.match(/^Total: (\d+) tests? in \d+ files?$/m)?.[1];
  if (listing.status !== 0 || total === undefined) {
    log(`Could not list the e2e cases tagged ${tag}:\n${listing.stdout}`);
    return listing.status || 1;
  }
  if (Number(total) === 0) {
    log(`No e2e case is tagged ${tag}; there was none to run.`);
    return 0;
  }
  log(listing.stdout);
  // A first-attempt failure is the news this run exists to report.
  return invoke([...select, '--retries=0']).status;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.exitCode = runQuarantinedE2e();
}
