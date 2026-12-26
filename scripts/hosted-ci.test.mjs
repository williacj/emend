// ABOUTME: Tests the hosted CI gate: shipped-platform Suites legs and their cross-OS execution evidence.
// ABOUTME: Pins per-leg results and artifacts, a check that cannot pass by skipping, and a bounded apt install.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { namedStep, simulateRun } from './workflow-step-assertions.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const WORKFLOW_PATH = join(HERE, '..', '.github', 'workflows', 'ci.yml');

test('hosted Cargo tests run independently on the two shipped platforms only (issue #1028)', () => {
  const workflow = readFileSync(WORKFLOW_PATH, 'utf8');
  const cargoJob = workflow.match(/\n  suites:\n([\s\S]*?)(?=\n  [a-z][a-z-]+:\n|$)/)?.[1];

  assert.ok(cargoJob, 'expected the suites job');
  assert.match(cargoJob, /- name: Cargo test\n/);
  assert.match(cargoJob, /strategy:\s*\n\s+fail-fast:\s*false/);
  const legs = [...cargoJob.matchAll(/^\s+- os: (\S+)$/gm)].map((match) => match[1]).sort();
  assert.deepEqual(legs, ['macos-latest', 'windows-latest']);
  assert.doesNotMatch(cargoJob, /ubuntu-latest/);
});

function job(workflow, name) {
  const block = workflow.match(new RegExp(`\\n  ${name}:\\n([\\s\\S]*?)(?=\\n  [a-z][a-z-]+:\\n|$)`))?.[1];
  assert.ok(block, `expected the ${name} job`);
  return block;
}

test('each hosted Suites leg uploads every suite\'s execution evidence under its own OS label (williacj/emend#8)', () => {
  const suites = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'suites');
  const legs = [...suites.matchAll(/^\s+label: (\S+)$/gm)].map((match) => match[1]).sort();
  assert.deepEqual(legs, ['macos', 'windows']);

  // One artifact per kind, each carrying the leg's label: `matrix-evidence` merges both legs into
  // one directory, where two legs writing one filename would silently keep only one of them.
  assert.match(suites, /tee "\$EMEND_MATRIX_ARTIFACTS\/rust-\$\{\{ matrix\.label \}\}\.txt"/);
  assert.match(suites, /--outputFile\.json="\$EMEND_MATRIX_ARTIFACTS\/vitest-\$\{\{ matrix\.label \}\}\.json"/);
  assert.match(suites, /EMEND_TEST_RESULTS_FILE: \$\{\{ runner\.temp \}\}\/matrix-results\/node-scripts-\$\{\{ matrix\.label \}\}\.jsonl/);
  assert.match(suites, /EMEND_E2E_RESULTS_FILE: \$\{\{ runner\.temp \}\}\/matrix-results\/e2e-\$\{\{ matrix\.label \}\}\.json/);
  const written = [...suites.matchAll(/(?:matrix-results|EMEND_MATRIX_ARTIFACTS)\/([a-z][^"\n]*?\.(?:txt|jsonl|json))/g)]
    .map((match) => match[1]);
  assert.equal(written.length, 4);
  for (const file of written) assert.match(file, /\$\{\{ matrix\.label \}\}\.[a-z]+$/, file);

  const upload = suites.match(/- name: Upload test-matrix results\n([\s\S]*?)(?=\n\s+- name:|$)/)?.[1];
  assert.ok(upload, 'expected the results upload step');
  assert.match(upload, /name: matrix-results-\$\{\{ matrix\.label \}\}/);
  assert.match(upload, /if-no-files-found: error/);
  assert.doesNotMatch(upload, /^\s+if:/m);
});

test('every hosted suite step runs on both legs and after an earlier suite fails (williacj/emend#8)', () => {
  const suites = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'suites');
  // bash runs with `-eo pipefail`, which is what makes `cargo test 2>&1 | tee` fail on a test failure.
  assert.match(suites, /\n    defaults:\n      run:\n        shell: bash\n/);
  // The job-level condition only keeps it running when the selection job fails.
  assert.deepEqual(suites.match(/^    if:.*$/gm), ['    if: ${{ !cancelled() }}']);

  const steps = suites.split(/\n(?=      - (?:name|uses):)/).slice(1);
  const names = steps.map((step) => step.match(/- name: (.*)/)?.[1] ?? step.match(/- uses: (\S+)/)[1]);
  const first = names.indexOf('tooling self-test');
  const last = names.indexOf('Playwright acceptance suite');
  assert.ok(first > 0 && last > first, 'expected the suite steps in order');
  // The gate step is the last setup step, so its success stands for every setup step before it.
  assert.equal(names[first - 1], 'Install dependencies');
  assert.match(steps[first - 1], /\n        id: deps\n/);
  assert.doesNotMatch(steps[first - 1], /^\s+if:/m);
  // Only the suite's own selection may join setup success. Any other condition could skip a suite on
  // one OS, which reading both legs together cannot see.
  for (const step of steps.slice(first, last + 1)) {
    const conditions = step.match(/^\s+if:.*$/gm)?.map((line) => line.trim());
    assert.equal(conditions?.length, 1, step.split('\n')[0]);
    assert.match(conditions[0], /^if: \$\{\{ !cancelled\(\) && steps\.deps\.outcome == 'success' && needs\.select\.outputs\.(rust|tooling|frontend|e2e) != 'false' \}\}$/);
  }
  assert.deepEqual(names.slice(first, last + 1), [
    'tooling self-test',
    'Validate docs/test-matrix.md',
    'Validate vitest unhandled-errors invariant (test-plan §9b)',
    'vitest',
    'Cargo test',
    'Install Playwright Chromium',
    'Pre-build the headless test driver',
    'Playwright acceptance suite',
  ]);
});

test('a required hosted job checks the repo-skill alias on every run (#126)', () => {
  // `Test-matrix traceability` is a check the main ruleset requires. It runs on Ubuntu, where Git
  // checks `.agents/skills` out as the symlink the check expects.
  const block = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'test-matrix');
  assert.match(block, /^    name: Test-matrix traceability$/m);
  assert.match(block, /^    runs-on: ubuntu-latest$/m);

  const step = namedStep(block, 'Validate the repo-skill alias')?.[1];
  assert.ok(step, 'expected the repo-skill alias step');
  assert.match(step, /^        run: npm run check:repo-skills$/m);
  // Neither the job nor the step may be skipped or allowed to fail.
  assert.doesNotMatch(block, /^    if:|continue-on-error/m);
  assert.doesNotMatch(step, /^        if:/m);
});

test('the hosted execution check reads both legs together and fails when a leg did not pass (williacj/emend#8)', () => {
  const evidence = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'matrix-evidence');

  assert.match(evidence, /needs: \[select, suites\]/);
  // A job skipped because a leg failed would read as passing, so this job always runs and fails.
  assert.match(evidence, /\n    if: \$\{\{ !cancelled\(\) \}\}/);
  const guard = evidence.match(/- name: Require both Suites legs to pass\n([\s\S]*?)(?=\n\s+- (?:name|uses):|$)/)?.[1];
  assert.ok(guard, 'expected the leg-result guard');
  assert.match(guard, /if: \$\{\{ needs\.suites\.result != 'success' \}\}/);
  assert.match(guard, /exit 1/);

  assert.match(evidence, /pattern: matrix-results-\*/);
  assert.match(evidence, /merge-multiple: true/);
  // Per-leg presence and the enforced kinds are the script's, tested in ci-suite-selection.test.mjs.
  assert.match(evidence, /run: node scripts\/ci-suite-selection\.mjs evidence --artifacts "\$RUNNER_TEMP\/matrix-results"/);
});

test('hosted Lint pins one Rust toolchain with rustfmt and clippy, then enforces both checks (#817)', () => {
  const workflow = readFileSync(WORKFLOW_PATH, 'utf8');
  const lint = job(workflow, 'lint');
  assert.match(lint, /toolchain: 1\.97\.0\n\s+components: rustfmt, clippy/);
  assert.match(lint, /run: cargo fmt --manifest-path src-tauri\/Cargo\.toml --all -- --check/);
  assert.match(lint, /run: cargo clippy --manifest-path src-tauri\/Cargo\.toml --workspace --all-targets -- -D warnings/);
  assert.doesNotMatch(lint, /continue-on-error/);
  // One toolchain across every hosted Rust job, so lint and the suites judge the same compiler.
  const pins = [...workflow.matchAll(/^\s+toolchain: (\S+)$/gm)].map((match) => match[1]);
  assert.ok(pins.length >= 3, `expected a pin in each Rust job, found ${pins.length}`);
  const channel = readFileSync(join(HERE, '..', 'rust-toolchain.toml'), 'utf8').match(/^channel = "([^"]+)"$/m)?.[1];
  assert.ok(channel, 'expected rust-toolchain.toml to pin a channel');
  assert.deepEqual([...new Set(pins)], [channel]);
});

test('hosted CI validates the FR-traceability matrix and the vitest unhandled-errors invariant (test-plan §9/§9b)', () => {
  const workflow = readFileSync(WORKFLOW_PATH, 'utf8');
  for (const name of ['suites', 'test-matrix']) {
    const block = job(workflow, name);
    assert.match(block, /run: npm run matrix:check\n/, name);
    assert.match(block, /run: npm run check:vitest-unhandled-errors\n/, name);
  }
});

test('the Windows Suites leg runs default-feature workspace tests, CPAL capture and native Whisper included, into its Rust artifact (#2542/#2544)', () => {
  const suites = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'suites');
  // The app's default feature is voice-inference, which enables voice-capture: a plain workspace
  // test compiles and runs both, so the step must not narrow the feature set.
  const manifest = readFileSync(join(HERE, '..', 'src-tauri', 'Cargo.toml'), 'utf8');
  assert.match(manifest, /^default = \["voice-inference"\]$/m);
  assert.match(manifest, /^voice-inference = \["voice-capture", "dep:whisper-rs"\]$/m);

  const cargo = suites.match(/- name: Cargo test\n([\s\S]*?)(?=\n\s+- name:|$)/)?.[1];
  assert.ok(cargo, 'expected the Cargo test step');
  assert.match(cargo, /run: cargo test --manifest-path src-tauri\/Cargo\.toml --workspace 2>&1 \| tee "\$EMEND_MATRIX_ARTIFACTS\/rust-\$\{\{ matrix\.label \}\}\.txt"/);
  assert.doesNotMatch(cargo, /--features|--no-default-features/);

  // Windows provisions verified CMake and libclang before Cargo compiles Whisper.
  const provision = suites.indexOf('- name: Provision Windows Whisper tools');
  assert.ok(provision > 0 && provision < suites.indexOf('- name: Cargo test'));
  assert.match(suites, /if: matrix\.os == 'windows-latest' && \([^\n]*\)\n\s+shell: pwsh\n\s+run: \.\/scripts\/provision-whisper-windows\.ps1/);
});

test('hosted CI checks every pull request and push to main, read-only, with every job bounded (williacj/emend#9)', () => {
  const workflow = readFileSync(WORKFLOW_PATH, 'utf8');
  // No path filter: a filtered trigger could leave a PR with no check at all.
  const on = workflow.match(/\non:\n([\s\S]*?)\n(?=\S)/)?.[1];
  assert.ok(on, 'expected the on: block');
  assert.match(on, /^  pull_request:\n    branches: \[main\]$/m);
  assert.match(on, /^  push:\n    branches: \[main\]$/m);
  assert.doesNotMatch(on, /paths(-ignore)?:/);
  assert.match(workflow, /\npermissions:\n  contents: read\n/);
  assert.doesNotMatch(workflow, /: write/);

  const jobs = [...workflow.matchAll(/\n  ([a-z][a-z-]+):\n/g)].map((match) => match[1])
    .filter((name) => !['push', 'pull_request', 'contents'].includes(name));
  assert.ok(jobs.length >= 6, `expected every job, found ${jobs.join(', ')}`);
  for (const name of jobs) assert.match(job(workflow, name), /\n    timeout-minutes: \d+\n/, name);
});

test('rustfmt keeps its Ubuntu Lint leg, so the format check cannot silently stop running', () => {
  const lint = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'lint');
  assert.match(lint, /os: \[macos-latest, windows-latest, ubuntu-latest\]/);
  const fmt = lint.match(/- name: Rust fmt check\n([\s\S]*?)(?=\n\s+- name:|$)/)?.[1];
  assert.ok(fmt, 'expected the fmt step');
  assert.match(fmt, /if: matrix\.os == 'ubuntu-latest' && needs\.select\.outputs\.lint != 'false'$/m);
});

const APP_UPLOADS = [
  {
    step: 'Upload unsigned Windows installer', os: 'windows-latest', platform: 'windows',
    path: 'src-tauri/target/release/bundle/nsis/*-setup.exe',
  },
  {
    step: 'Upload unsigned macOS app', os: 'macos-latest', platform: 'macos',
    path: '${{ runner.temp }}/Emend.app.tar.gz',
  },
];

test('each app build leg keeps what it built under a name giving unsigned, platform and commit, for 30 days (#284)', () => {
  const build = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'build-app');
  for (const { step: name, platform, path } of APP_UPLOADS) {
    const step = namedStep(build, name)?.[1];
    assert.ok(step, `expected the ${name} step`);
    assert.match(step, /^        uses: actions\/upload-artifact@[0-9a-f]{40} /m);
    const lines = step.split('\n').map((line) => line.trim());
    // `github.sha` is the commit the default checkout builds.
    assert.ok(lines.includes(`name: emend-unsigned-${platform}-\${{ github.sha }}`), name);
    assert.ok(lines.includes(`path: ${path}`), name);
    assert.ok(lines.includes('if-no-files-found: error'), name);
    assert.ok(lines.includes('retention-days: 30'), name);
    assert.doesNotMatch(step, /continue-on-error/);
  }
});

test('the macOS app is packed with tar before upload, which keeps its executable permission (#284)', () => {
  const build = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'build-app');
  // Artifact upload drops POSIX permissions, so the app goes up inside a tarball.
  const pack = namedStep(build, 'Pack unsigned macOS app')?.[1];
  assert.ok(pack, 'expected the packing step');
  assert.match(pack, /run: tar -czf "\$RUNNER_TEMP\/Emend\.app\.tar\.gz" -C src-tauri\/target\/release\/bundle\/macos Emend\.app$/m);
  assert.ok(build.indexOf('- name: Pack unsigned macOS app') < build.indexOf('- name: Upload unsigned macOS app'));
});

test('app artifacts are uploaded by the leg that built them, and only when the app build is selected (#284)', () => {
  const workflow = readFileSync(WORKFLOW_PATH, 'utf8');
  const names = APP_UPLOADS.map(({ step }) => step);
  const uploads = (run) => run.ran.filter((entry) => names.includes(entry.step))
    .map((entry) => `${entry.leg}: ${entry.step}`).sort();
  assert.deepEqual(uploads(simulateRun(workflow, { outputs: { build: 'true' } })),
    APP_UPLOADS.map(({ step, os }) => `${os}: ${step}`).sort());

  const skipped = simulateRun(workflow, { outputs: { build: 'false' } });
  assert.deepEqual(skipped.ran.filter((entry) => entry.job === 'build-app' && /upload-artifact/.test(entry.text)), []);
  for (const { os } of APP_UPLOADS) assert.equal(skipped.checks.get(`Unsigned app build (${os})`), 'success');
});

test('the app build job reads no secret (#284)', () => {
  const build = job(readFileSync(WORKFLOW_PATH, 'utf8'), 'build-app');
  assert.doesNotMatch(build, /secrets\b|github\.token|GITHUB_TOKEN|permissions:/);
});

test('test:scripts uses no shell glob, so node:test discovery works the same through cmd.exe on Windows (#388)', () => {
  const pkg = JSON.parse(readFileSync(join(HERE, '..', 'package.json'), 'utf8'));
  // npm runs scripts through cmd.exe on Windows, which does not expand globs; node:test's own
  // directory discovery is the portable form.
  assert.equal(pkg.scripts['test:scripts'], 'cd scripts && node --test');
  assert.doesNotMatch(pkg.scripts['test:scripts:ci'], /[*?]/);
});

test('hosted Ubuntu lint bounds and retries its apt install so a mirror outage fails fast (#60)', () => {
  const workflow = readFileSync(WORKFLOW_PATH, 'utf8');
  const lint = workflow.slice(workflow.indexOf('\n  lint:\n'), workflow.indexOf('\n  suites:\n'));
  const [step] = namedStep(lint, 'Install Linux deps');
  const stepMinutes = Number(step.match(/^\s*timeout-minutes: (\d+)$/m)?.[1]);
  const jobMinutes = Number(lint.match(/^    timeout-minutes: (\d+)$/m)?.[1]);
  assert.ok(stepMinutes > 0 && stepMinutes < jobMinutes, 'the apt step needs its own timeout, shorter than the job');
  // Each attempt sits in an `if` condition, so a failure retries instead of tripping bash -e.
  assert.match(step, /\bif timeout -k \d+ \d+ sudo apt-get update\b/, 'each apt-get update attempt is bounded');
  assert.match(step, /\btimeout -k \d+ \d+ sudo apt-get install -y\b/, 'each apt-get install attempt is bounded');
  assert.match(step, /\bfor attempt in 1 2 3\b/, 'a transient mirror failure is retried');
  assert.match(step, /\n\s*done\n\s*exit 1\s*$/, 'exhausting every attempt fails the step');
  // Every attempt, its kill grace, and the pauses between attempts fit inside the step's timeout.
  const perAttempt = [...step.matchAll(/\btimeout -k (\d+) (\d+) sudo apt-get/g)]
    .reduce((sum, m) => sum + Number(m[1]) + Number(m[2]), 0);
  const pause = Number(step.match(/\bsleep (\d+)\b/)?.[1] ?? 0);
  assert.ok(3 * perAttempt + 2 * pause < stepMinutes * 60, 'retries must finish before the step timeout');
});
