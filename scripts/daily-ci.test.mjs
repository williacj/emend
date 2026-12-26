// ABOUTME: Pins the daily run (test-plan §8b): when and where it runs, its property-test depth,
// ABOUTME: its quarantined e2e step, and that pull request and push runs keep their own depth.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { namedStep, simulateRun } from './workflow-step-assertions.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const read = (path) => readFileSync(join(ROOT, path), 'utf8');
const daily = () => read('.github/workflows/daily.yml');
const step = (name) => {
  const block = namedStep(daily(), name)?.[1];
  assert.ok(block, `expected the ${name} step`);
  return block;
};

test('the daily run starts on a daily schedule and by hand, and on nothing else', () => {
  const on = daily().match(/\non:\n([\s\S]*?)\n(?=\S)/)?.[1];
  assert.ok(on, 'expected the on: block');
  assert.deepEqual(on.match(/^  \S+:/gm), ['  schedule:', '  workflow_dispatch:']);
  // One fixed minute and hour of every day of every month.
  assert.match(on, /^    - cron: "\d{1,2} \d{1,2} \* \* \*"$/m);
  // A scheduled run takes the default branch, `main`; no step may check out another ref.
  assert.doesNotMatch(daily(), /^\s+ref:/m);
});

test('the daily run has a Windows and a macOS leg, named apart from every other check', () => {
  const { checks } = simulateRun(daily(), { eventName: 'schedule' });

  assert.deepEqual([...checks], [['Daily (windows-latest)', 'success'], ['Daily (macos-latest)', 'success']]);
  assert.match(daily(), /fail-fast: false/);
});

test('the daily run runs every workspace property test at 10,000 cases', () => {
  const cargo = step('Cargo test');

  assert.match(cargo, /^          PROPTEST_CASES: "10000"$/m);
  // proptest's global reject cap does not scale with the case count; this keeps its default ratio.
  assert.match(cargo, /^          PROPTEST_MAX_GLOBAL_REJECTS: "40000"$/m);
  assert.match(cargo, /run: cargo test --manifest-path src-tauri\/Cargo\.toml --workspace --no-fail-fast$/m);
});

test('a property failure fails the daily run, and the quarantined e2e cases still run', () => {
  const { checks, ran } = simulateRun(daily(), {
    eventName: 'schedule',
    fails: (_job, _leg, name) => name === 'Cargo test',
  });

  assert.deepEqual([...checks.values()], ['failure', 'failure']);
  assert.equal(ran.filter((entry) => entry.step === 'Quarantined e2e cases').length, 2);
  assert.doesNotMatch(daily(), /continue-on-error/);
});

test('the daily run runs the quarantined e2e cases through the runner that reports none', () => {
  assert.match(step('Quarantined e2e cases'), /run: npm run test:e2e:quarantined$/m);
  assert.equal(
    JSON.parse(read('package.json')).scripts['test:e2e:quarantined'],
    'node scripts/run-quarantined-e2e.mjs',
  );
});

test('pull request and push runs set no proptest depth of their own', () => {
  assert.doesNotMatch(read('.github/workflows/ci.yml'), /PROPTEST_/);
});

function rustSources(directory) {
  return readdirSync(join(ROOT, directory), { withFileTypes: true }).flatMap((entry) => {
    const path = `${directory}/${entry.name}`;
    if (entry.isDirectory()) return entry.name === 'target' ? [] : rustSources(path);
    return entry.name.endsWith('.rs') ? [path] : [];
  });
}

test('no property test fixes its case count where PROPTEST_CASES cannot raise it', () => {
  const helper = 'src-tauri/crates/textops/src/property_cases.rs';
  const offenders = rustSources('src-tauri')
    .filter((path) => path !== helper)
    .filter((path) => /\bwith_cases\b|\bcases:\s*\d/.test(read(path)));

  assert.deepEqual(offenders, [], 'use crate::property_cases::property_config(n)');
});
