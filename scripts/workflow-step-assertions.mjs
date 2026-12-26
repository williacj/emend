// ABOUTME: Step-block matching and a run model for this repo's GitHub Actions workflow tests.
// ABOUTME: `namedStep` returns one step's YAML block; `simulateRun` says which steps and checks a run has.

// Escapes a literal string for embedding inside a `new RegExp(...)` pattern. Step names in these
// workflows can carry regex-meaningful characters (e.g. the parenthesized "(test-plan §9b)" suffix on
// "Validate vitest unhandled-errors invariant") that would otherwise silently change what the
// constructed pattern matches rather than fail loudly.
function escapeRegExp(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export function namedStep(yaml, name) {
  return yaml.match(new RegExp(`- name: ${escapeRegExp(name)}\\n([\\s\\S]*?)(?=\\n\\s+- name:|$)`));
}

// `simulateRun` reads only the YAML shapes and `if:` expressions ci.yml uses. An expression it
// cannot evaluate throws, so a new construct fails the tests rather than being guessed.
const STATUS_FUNCTION = /\b(success|failure|cancelled|always)\(\)/;

function holds(condition, context, failed) {
  let expression = (condition ?? 'success()').replace(/^\$\{\{\s*(.*?)\s*\}\}$/, '$1');
  if (!STATUS_FUNCTION.test(expression)) expression = `success() && (${expression})`;
  const scope = { ...context, success: () => !failed, failure: () => failed, cancelled: () => false, always: () => true };
  return new Function(...Object.keys(scope), `return (${expression});`)(...Object.values(scope));
}

function parseStep(step) {
  return {
    name: step.match(/- name: (.*)/)?.[1] ?? step.match(/- uses: (\S+)/)[1],
    id: step.match(/^        id: (\S+)$/m)?.[1],
    condition: step.match(/^        if: (.*)$/m)?.[1],
    tolerated: /^        continue-on-error:/m.test(step),
    text: step,
  };
}

function parseJob(id, text) {
  const list = text.match(/^        os: \[(.*)\]$/m)?.[1];
  const included = [...text.matchAll(/^          - os: (\S+)\n            label: (\S+)$/gm)];
  let legs = [null];
  if (list) legs = list.split(', ').map((os) => ({ os }));
  else if (included.length) legs = included.map(([, os, label]) => ({ os, label }));
  return {
    id,
    legs,
    name: text.match(/^    name: (.*)$/m)[1],
    needs: text.match(/^    needs: \[?([^\]\n]*)\]?$/m)?.[1].split(', ') ?? [],
    condition: text.match(/^    if: (.*)$/m)?.[1],
    steps: text.split(/\n(?=      - (?:name|uses):)/).slice(1).map(parseStep),
  };
}

function parseJobs(workflow) {
  const body = workflow.slice(workflow.indexOf('\njobs:\n') + '\njobs:\n'.length);
  return body.split(/\n(?=  [a-z][a-z-]*:\n)/)
    .map((block) => block.match(/^  ([a-z][a-z-]*):\n([\s\S]*)$/m))
    .filter(Boolean)
    .map(([, id, text]) => parseJob(id, text));
}

/**
 * One run of `workflow`. `outputs` are the `select` job's (absent ones read as ''), `selectFails`
 * fails that job, and `fails(job, leg, step)` fails a step. Returns each check's result by name and
 * the steps that ran. A skipped matrix job keeps its unexpanded name, as GitHub reports it.
 */
export function simulateRun(workflow, { eventName = 'pull_request', outputs = {}, selectFails = false, fails = () => false } = {}) {
  const checks = new Map();
  const ran = [];
  const results = {};
  const github = { event_name: eventName, ref: eventName === 'push' ? 'refs/heads/main' : 'refs/pull/1/merge' };
  const blank = { rust: '', tooling: '', frontend: '', e2e: '', lint: '', build: '' };
  for (const job of parseJobs(workflow)) {
    const needs = Object.fromEntries(job.needs.map((id) => [id, {
      result: results[id],
      outputs: id === 'select' && !selectFails ? { ...blank, ...outputs } : blank,
    }]));
    const upstreamFailed = job.needs.some((id) => results[id] !== 'success');
    if (!holds(job.condition, { needs, github }, upstreamFailed)) {
      results[job.id] = 'skipped';
      checks.set(job.name, 'skipped');
      continue;
    }
    results[job.id] = 'success';
    for (const matrix of job.legs) {
      const steps = {};
      let failed = false;
      for (const step of job.steps) {
        const runs = holds(step.condition, { needs, github, matrix, steps }, failed);
        const broke = runs && ((job.id === 'select' && selectFails) || fails(job.id, matrix, step.name));
        if (step.id) {
          const outcome = broke ? 'failure' : 'success';
          steps[step.id] = { outcome: runs ? outcome : 'skipped' };
        }
        if (runs) ran.push({ job: job.id, leg: matrix?.os, step: step.name, text: step.text });
        if (broke && !step.tolerated) failed = true;
      }
      checks.set(job.name.replace('${{ matrix.os }}', matrix?.os), failed ? 'failure' : 'success');
      if (failed) results[job.id] = 'failure';
    }
  }
  return { checks, ran };
}
