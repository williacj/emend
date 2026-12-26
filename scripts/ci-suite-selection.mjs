// ABOUTME: CI's entry point to the suite classifier (test-plan §8b): `select` picks the suites a run
// ABOUTME: needs, `evidence` checks the results of those suites. Path rules stay in suite-classifier.mjs.
import { spawnSync } from 'node:child_process';
import { appendFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

// One entry per classifier key: the job output CI reads, the name printed, and the results file
// each `Suites` leg writes for it.
const SUITES = [
  { key: 'R', output: 'rust', name: 'Rust', results: (leg) => `rust-${leg}.txt` },
  { key: 'T', output: 'tooling', name: 'Tooling + matrix', results: (leg) => `node-scripts-${leg}.jsonl` },
  { key: 'F', output: 'frontend', name: 'Frontend', results: (leg) => `vitest-${leg}.json`, enforcedKind: 'vitest' },
  { key: 'E', output: 'e2e', name: 'E2E acceptance', results: (leg) => `e2e-${leg}.json`, enforcedKind: 'e2e' },
];
const LEGS = ['windows', 'macos'];

const loadClassifierModule = () => import('./suite-classifier.mjs');

function git(cwd, args) {
  const res = spawnSync('git', args, { cwd, encoding: null, maxBuffer: 16 * 1024 * 1024 });
  if (res.error || res.status !== 0) {
    throw new Error(`git ${args[0]} failed: ${res.error?.message ?? res.stderr.toString('utf8').trim()}`);
  }
  return res.stdout;
}

// A pull request run checks out GitHub's merge commit, whose first parent is the base branch and
// whose second is the pull request's head. Anything else would list only part of the change.
function changedPathsOutput(cwd, headSha) {
  const head = git(cwd, ['rev-parse', '--verify', 'HEAD^2']).toString('utf8').trim();
  if (head !== headSha) throw new Error(`HEAD is not the merge of the pull request's head ${headSha || '(unset)'}`);
  return git(cwd, ['diff', '--no-renames', '--name-only', '-z', 'HEAD^1', 'HEAD', '--']);
}

function everySuite(reason) {
  return { suites: Object.fromEntries(SUITES.map(({ key }) => [key, true])), reason, matches: [] };
}

export async function selectSuites({ eventName, headSha, cwd = process.cwd(), loadClassifier = loadClassifierModule }) {
  if (eventName !== 'pull_request') return everySuite(`a ${eventName} run selects every suite, whatever it changed`);
  let output;
  try {
    output = changedPathsOutput(cwd, headSha);
  } catch (error) {
    return everySuite(`the changed paths cannot be read, so every suite runs: ${error.message}`);
  }
  try {
    const { classifyChangedPaths, parseNameOnlyDiff } = await loadClassifier();
    return classifyChangedPaths(parseNameOnlyDiff(output));
  } catch (error) {
    return everySuite(`the classifier failed, so every suite runs: ${error.message}`);
  }
}

// Which jobs a selection runs (test-plan §8b's table).
export function jobOutputs({ suites }) {
  return {
    ...Object.fromEntries(SUITES.map(({ key, output }) => [output, suites[key]])),
    lint: suites.R,
    build: suites.R || suites.F,
  };
}

export function renderRunSummary({ suites, reason, matches }) {
  const rows = SUITES.map(({ key, name }) => {
    const paths = matches.filter((match) => match.suites.includes(key)).map((match) => `rule ${match.rule}: ${match.path}`);
    const why = paths.join('; ') || (suites[key] ? reason : 'no changed path selects it');
    return `| ${name} | ${suites[key] ? 'selected' : 'not selected'} | ${why.replaceAll('|', '\\|').replace(/[\r\n]+/g, ' ')} |`;
  });
  return ['## Suite selection', '', `Decision: ${reason.replace(/[\r\n]+/g, ' ')}`, '',
    '| Suite | Disposition | Reason |', '| --- | --- | --- |', ...rows, ''].join('\n');
}

function hasContent(path) {
  try {
    return statSync(path).size > 0;
  } catch {
    return false;
  }
}

function runMatrixCheck(args) {
  const script = fileURLToPath(new URL('./check-test-matrix.mjs', import.meta.url));
  return spawnSync(process.execPath, [script, ...args], { stdio: 'inherit' }).status ?? 1;
}

/** `outputs` holds the `select` job's outputs; any value but 'false' means the suite was selected. */
export function checkSuiteResults({ dir, outputs, log = console.log, checkMatrix = runMatrixCheck }) {
  const selected = SUITES.filter(({ output }) => outputs[output] !== 'false');
  for (const suite of SUITES) {
    if (!selected.includes(suite)) log(`${suite.name} suite: not run (not selected for this run).`);
  }
  // Reading both legs together credits a test that ran on either OS, so it cannot see a suite stop
  // producing results on one of them. Require each selected suite's results from each leg.
  const missing = selected.flatMap(({ results }) => LEGS.map(results)).filter((file) => !hasContent(join(dir, file)));
  for (const file of missing) log(`missing or empty: ${file}`);
  if (missing.length) return 1;
  const kinds = selected.map((suite) => suite.enforcedKind).filter(Boolean);
  return checkMatrix(['--artifacts', dir, ...(kinds.length ? ['--require-kinds', kinds.join(',')] : [])]);
}

async function main([command, ...args], env = process.env) {
  if (command === 'select') {
    const selection = await selectSuites({ eventName: env.GITHUB_EVENT_NAME, headSha: env.HEAD_SHA });
    const outputs = Object.entries(jobOutputs(selection)).map(([name, value]) => `${name}=${value}\n`).join('');
    const summary = renderRunSummary(selection);
    process.stdout.write(`${summary}\n${outputs}`);
    appendFileSync(env.GITHUB_STEP_SUMMARY, summary);
    appendFileSync(env.GITHUB_OUTPUT, outputs);
    return 0;
  }
  if (command === 'evidence' && args[0] === '--artifacts' && args[1]) {
    const outputs = Object.fromEntries(SUITES.map(({ output }) => [output, env[`SELECTED_${output.toUpperCase()}`]]));
    return checkSuiteResults({ dir: args[1], outputs });
  }
  throw new Error('usage: ci-suite-selection.mjs select | evidence --artifacts <dir>');
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  process.exitCode = await main(process.argv.slice(2));
}
