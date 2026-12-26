// ABOUTME: Tests the daily run's quarantined-case runner: none tagged succeeds and says so,
// ABOUTME: tagged cases run without retries, and a listing that fails or cannot be read fails.
import test from 'node:test';
import assert from 'node:assert/strict';
import { playwright, runQuarantinedE2e } from './run-quarantined-e2e.mjs';

/** Runs the runner over a stand-in Playwright that answers the listing and then the run. */
function run({ listing, runStatus = 0 }) {
  const calls = [];
  const output = [];
  const status = runQuarantinedE2e({
    invoke: (args) => {
      calls.push(args);
      return args.includes('--list') ? listing : { status: runStatus, stdout: '' };
    },
    log: (line) => output.push(line),
  });
  return { status, calls, output: output.join('\n') };
}

const listed = (total) => ({ status: 0, stdout: `Listing tests:\nTotal: ${total} in 1 file\n` });

test('no quarantined e2e case succeeds and says there was none to run', () => {
  const { status, calls, output } = run({ listing: listed('0 tests') });

  assert.equal(status, 0);
  assert.equal(calls.length, 1, 'nothing runs after an empty listing');
  assert.match(output, /No e2e case is tagged @quarantine; there was none to run\./);
});

test('every quarantined e2e case runs without retries, and its failure is the result', () => {
  const { status, calls } = run({ listing: listed('1 test'), runStatus: 1 });

  assert.equal(status, 1);
  assert.deepEqual(calls[1], ['test', '--grep', '@quarantine', '--retries=0']);
});

test('a quarantined listing that fails or cannot be read is not taken as none to run', () => {
  for (const listing of [{ status: 1, stdout: 'Total: 0 tests in 0 files\n' }, { status: 0, stdout: '' }]) {
    const { status, calls, output } = run({ listing });

    assert.notEqual(status, 0);
    assert.equal(calls.length, 1);
    assert.doesNotMatch(output, /none to run/);
  }
});

test('the real Playwright listing is read, both with cases and without', () => {
  const ran = [];
  const listOnly = (args) => {
    if (args.includes('--list')) return playwright(args);
    ran.push(args);
    return { status: 0, stdout: '' };
  };
  const output = [];
  const log = (line) => output.push(line);

  assert.equal(runQuarantinedE2e({ invoke: listOnly, log, tag: '@no-case-carries-this-tag' }), 0);
  assert.equal(ran.length, 0);
  assert.match(output.join('\n'), /there was none to run/);

  // Any title fragment the acceptance spec holds stands in for a tag some case carries.
  assert.equal(runQuarantinedE2e({ invoke: listOnly, log, tag: 'J1' }), 0);
  assert.equal(ran.length, 1);
});
