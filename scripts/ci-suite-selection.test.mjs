// ABOUTME: Tests which CI steps and checks a change runs (test-plan §8b): the real selection command
// ABOUTME: on a real merge commit, fed into a model of ci.yml, and the selected suites' results check.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkSuiteResults, jobOutputs, renderRunSummary, selectSuites } from './ci-suite-selection.mjs';
import { simulateRun } from './workflow-step-assertions.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const SCRIPT = join(HERE, 'ci-suite-selection.mjs');
const workflow = readFileSync(join(HERE, '..', '.github', 'workflows', 'ci.yml'), 'utf8');

const SUITE_STEPS = ['tooling self-test', 'vitest', 'Cargo test', 'Playwright acceptance suite'];
const BUILD_STEP = 'Build unsigned app with normal features';
const LINT_STEPS = ['Rust fmt check', 'Rust clippy'];
const BOTH = ['macos-latest', 'windows-latest'];
const REQUIRED_CHECKS = [
  'Lint (macos-latest)', 'Lint (ubuntu-latest)', 'Lint (windows-latest)',
  'Suites (macos-latest)', 'Suites (windows-latest)',
  'Unsigned app build (macos-latest)', 'Unsigned app build (windows-latest)',
  'Test-matrix traceability', 'Test-matrix execution evidence',
];

function temporaryDirectory(t) {
  const dir = mkdtempSync(join(tmpdir(), 'ci-suites-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function git(cwd, ...args) {
  const res = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.invalid',
    '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=', ...args], { cwd, encoding: 'utf8' });
  assert.equal(res.status, 0, res.stderr);
  return res.stdout.trim();
}

// The shape a pull request run checks out: a merge commit of the head into the base.
function pullRequestCheckout(t, paths) {
  const repo = temporaryDirectory(t);
  git(repo, 'init', '-q', '-b', 'main');
  git(repo, 'commit', '-q', '--allow-empty', '-m', 'base');
  git(repo, 'checkout', '-q', '-b', 'topic');
  for (const path of paths) {
    mkdirSync(dirname(join(repo, path)), { recursive: true });
    writeFileSync(join(repo, path), 'changed\n');
  }
  git(repo, 'add', '-A');
  git(repo, 'commit', '-q', '-m', 'change');
  const headSha = git(repo, 'rev-parse', 'HEAD');
  git(repo, 'checkout', '-q', 'main');
  git(repo, 'merge', '-q', '--no-ff', '-m', 'merge', 'topic');
  return { repo, headSha };
}

// Runs the command the `select` job runs, and returns the outputs and summary it wrote.
function select(t, paths, { eventName = 'pull_request', headSha } = {}) {
  const checkout = pullRequestCheckout(t, paths);
  const files = temporaryDirectory(t);
  const env = {
    ...process.env,
    GITHUB_EVENT_NAME: eventName,
    HEAD_SHA: headSha ?? checkout.headSha,
    GITHUB_OUTPUT: join(files, 'output'),
    GITHUB_STEP_SUMMARY: join(files, 'summary'),
  };
  const res = spawnSync(process.execPath, [SCRIPT, 'select'], { cwd: checkout.repo, env, encoding: 'utf8' });
  assert.equal(res.status, 0, res.stderr);
  const outputs = Object.fromEntries(readFileSync(env.GITHUB_OUTPUT, 'utf8').trim().split('\n').map((line) => line.split('=')));
  return { outputs, summary: readFileSync(env.GITHUB_STEP_SUMMARY, 'utf8') };
}

const legsRunning = (run, job, step) => run.ran.filter((entry) => entry.job === job && entry.step === step)
  .map((entry) => entry.leg).sort();
const ranAnywhere = (run, step) => run.ran.some((entry) => entry.step === step);
const docsOnly = (t) => simulateRun(workflow, select(t, ['docs/functional-spec.md']));

test('a pull request changing only docs/functional-spec.md runs no Rust, frontend or e2e suite step', (t) => {
  const run = docsOnly(t);
  for (const step of ['Cargo test', 'vitest', 'Install Playwright Chromium', 'Pre-build the headless test driver', 'Playwright acceptance suite']) {
    assert.ok(!ranAnywhere(run, step), step);
  }
});

test('a pull request changing only docs/functional-spec.md builds no unsigned app', (t) => {
  const run = docsOnly(t);
  const built = run.ran.filter((entry) => /npm run tauri/.test(entry.text));
  assert.deepEqual(built, []);
});

test('a pull request changing only docs/functional-spec.md runs the tooling self-tests and traceability', (t) => {
  const run = docsOnly(t);
  assert.deepEqual(legsRunning(run, 'suites', 'tooling self-test'), BOTH);
  assert.deepEqual(legsRunning(run, 'suites', 'Validate docs/test-matrix.md'), BOTH);
  assert.ok(ranAnywhere(run, 'Enforcement script self-test'));
  assert.ok(run.ran.some((entry) => entry.job === 'test-matrix' && entry.step === 'Validate docs/test-matrix.md'));
});

test('a pull request changing only docs/functional-spec.md runs no Rust lint step', (t) => {
  const run = docsOnly(t);
  for (const step of LINT_STEPS) assert.ok(!ranAnywhere(run, step), step);
});

test('a Rust-only pull request runs the Rust suite on both the Windows and macOS runners', (t) => {
  const run = simulateRun(workflow, select(t, ['src-tauri/src/store/schema.rs', 'src-tauri/src/agent/session.rs']));
  assert.deepEqual(legsRunning(run, 'suites', 'Cargo test'), BOTH);
  for (const step of ['tooling self-test', 'vitest', 'Playwright acceptance suite']) assert.ok(!ranAnywhere(run, step), step);
  assert.deepEqual(legsRunning(run, 'build-app', BUILD_STEP), BOTH);
  assert.ok(ranAnywhere(run, 'Rust clippy'));
});

test('a frontend pull request runs the frontend and e2e suites and builds the app, without Rust lint', (t) => {
  const run = simulateRun(workflow, select(t, ['src/App.tsx']));
  for (const step of ['vitest', 'Playwright acceptance suite']) assert.deepEqual(legsRunning(run, 'suites', step), BOTH);
  assert.ok(!ranAnywhere(run, 'Cargo test'));
  assert.deepEqual(legsRunning(run, 'build-app', BUILD_STEP), BOTH);
  for (const step of LINT_STEPS) assert.ok(!ranAnywhere(run, step), step);
});

function assertEverythingRuns(run) {
  for (const step of SUITE_STEPS) assert.deepEqual(legsRunning(run, 'suites', step), BOTH, step);
  assert.deepEqual(legsRunning(run, 'build-app', BUILD_STEP), BOTH);
  assert.deepEqual(legsRunning(run, 'lint', 'Rust clippy'), ['macos-latest', 'ubuntu-latest', 'windows-latest']);
  assert.ok(ranAnywhere(run, 'Rust fmt check'));
}

test('unreadable changed paths select every suite, the Rust lint and the app builds', async (t) => {
  // A checkout that is not the merge of the named head, then no repository at all.
  const unmerged = select(t, ['docs/functional-spec.md'], { headSha: '0'.repeat(40) });
  assert.match(unmerged.summary, /changed paths cannot be read/);
  assertEverythingRuns(simulateRun(workflow, unmerged));
  const selection = await selectSuites({ eventName: 'pull_request', headSha: '', cwd: temporaryDirectory(t) });
  assert.deepEqual(Object.values(jobOutputs(selection)), Array(6).fill(true));
});

test('a classifier that fails selects every suite', async (t) => {
  const { repo, headSha } = pullRequestCheckout(t, ['docs/functional-spec.md']);
  const selection = await selectSuites({
    eventName: 'pull_request', headSha, cwd: repo,
    loadClassifier: async () => { throw new Error('broken'); },
  });
  assert.match(selection.reason, /classifier failed.*broken/);
  assert.deepEqual(Object.values(jobOutputs(selection)), Array(6).fill(true));
});

test('a failed selection job still runs everything', () => {
  assertEverythingRuns(simulateRun(workflow, { selectFails: true }));
});

test('a push to main selects every suite whatever it changed', (t) => {
  const selection = select(t, ['docs/functional-spec.md'], { eventName: 'push', headSha: '' });
  assert.deepEqual([...new Set(Object.values(selection.outputs))], ['true']);
  assertEverythingRuns(simulateRun(workflow, { ...selection, eventName: 'push' }));
});

test('every required check passes or fails whatever is selected', () => {
  const cases = [{ selectFails: true }];
  for (let bits = 0; bits < 64; bits += 1) {
    cases.push({ outputs: Object.fromEntries(['rust', 'tooling', 'frontend', 'e2e', 'lint', 'build']
      .map((name, index) => [name, String(Boolean(bits & (1 << index)))])) });
  }
  for (const options of cases) {
    const { checks } = simulateRun(workflow, options);
    for (const name of REQUIRED_CHECKS) assert.equal(checks.get(name), 'success', `${name} ${JSON.stringify(options)}`);
  }
});

test('a selected suite that fails on either operating system fails that Suites check', () => {
  for (const step of SUITE_STEPS) {
    for (const os of BOTH) {
      const run = simulateRun(workflow, { fails: (job, leg, name) => job === 'suites' && leg.os === os && name === step });
      for (const leg of BOTH) assert.equal(run.checks.get(`Suites (${leg})`), leg === os ? 'failure' : 'success', `${step} ${os}`);
      // The evidence job's guard, which exits 1, runs.
      assert.ok(ranAnywhere(run, 'Require both Suites legs to pass'));
    }
  }
});

test('the run summary lists each suite as selected or not selected, with the reason', (t) => {
  const { summary } = select(t, ['docs/functional-spec.md']);
  assert.match(summary, /^\| Tooling \+ matrix \| selected \| rule 6: docs\/functional-spec\.md \|$/m);
  for (const name of ['Rust', 'Frontend', 'E2E acceptance']) {
    assert.ok(summary.includes(`| ${name} | not selected | no changed path selects it |`), name);
  }
  const all = renderRunSummary({ suites: { R: true, T: true, F: true, E: true }, reason: 'a push', matches: [] });
  assert.equal(all.match(/\| selected \| a push \|/g).length, 4);
});

const RESULT_FILES = ['rust', 'node-scripts', 'vitest', 'e2e'].flatMap((kind) => ['windows', 'macos']
  .map((leg) => `${kind}-${leg}.${{ rust: 'txt', 'node-scripts': 'jsonl' }[kind] ?? 'json'}`));

function resultsDirectory(t, files) {
  const dir = temporaryDirectory(t);
  for (const file of files) writeFileSync(join(dir, file), 'x\n');
  return dir;
}

function evidence(t, files, outputs) {
  const lines = [];
  const calls = [];
  const dir = resultsDirectory(t, files);
  const status = checkSuiteResults({
    dir, outputs, log: (line) => lines.push(line), checkMatrix: (args) => { calls.push(args); return 0; },
  });
  return { status, lines, calls, dir };
}

test('the execution evidence check fails when a selected suite has no results', (t) => {
  for (const missing of RESULT_FILES) {
    const { status, lines, calls } = evidence(t, RESULT_FILES.filter((file) => file !== missing), {});
    assert.equal(status, 1, missing);
    assert.deepEqual(lines, [`missing or empty: ${missing}`]);
    assert.deepEqual(calls, []);
  }
  // The command the workflow runs exits non-zero too.
  const env = { ...process.env, SELECTED_RUST: 'true', SELECTED_TOOLING: 'false', SELECTED_FRONTEND: 'false', SELECTED_E2E: 'false' };
  const res = spawnSync(process.execPath, [SCRIPT, 'evidence', '--artifacts', resultsDirectory(t, [])], { env, encoding: 'utf8' });
  assert.equal(res.status, 1, res.stderr);
  assert.match(res.stdout, /missing or empty: rust-windows\.txt/);
});

test('the execution evidence check names each suite that did not run and enforces only selected kinds', (t) => {
  const toolingOnly = evidence(t, ['node-scripts-windows.jsonl', 'node-scripts-macos.jsonl'],
    { rust: 'false', tooling: 'true', frontend: 'false', e2e: 'false' });
  assert.equal(toolingOnly.status, 0);
  assert.deepEqual(toolingOnly.lines, ['Rust', 'Frontend', 'E2E acceptance']
    .map((name) => `${name} suite: not run (not selected for this run).`));
  assert.deepEqual(toolingOnly.calls, [['--artifacts', toolingOnly.dir]]);

  const all = evidence(t, RESULT_FILES, {});
  assert.deepEqual(all.calls, [['--artifacts', all.dir, '--require-kinds', 'vitest,e2e']]);
});
