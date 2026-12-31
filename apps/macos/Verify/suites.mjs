// The build and tests that the two hosted macOS jobs run. A complete `verify.sh run` repeats them, so
// that its manifest can stand in for a job that got no runner (scripts/merge-gate.mjs). Nothing here
// starts a process. verify.mjs does, and passes the output to these functions.
import fs from 'node:fs';
import path from 'node:path';

/**
 * Each suite's log, the exact command from ci.yml, and its kind. A `test` suite must report how many
 * tests ran. A `command` only passes or fails. `needs` names the suite whose products it reads. `tests`
 * has the crate of its tests, or the scripts it runs: a change there makes every fault of the suite run
 * before a merge. It is empty when only shared files decide, which make all faults run. The merge gate
 * reads the same file.
 */
export const SUITES = JSON.parse(fs.readFileSync(path.join(import.meta.dirname, 'suites.json'), 'utf8'));

/** The variables a run keeps from its caller. Any other could change a compiler, a flag or a test. */
const KEPT = ['PATH', 'HOME', 'USER', 'LOGNAME', 'TMPDIR', 'LANG'];
export const cleanEnv = (env) => Object.fromEntries(KEPT.filter((name) => env[name] !== undefined).map((name) => [name, env[name]]));

/** The environment that ci.yml sets for every job. */
export const CI_ENV = { CARGO_TERM_COLOR: 'never', CARGO_INCREMENTAL: '0', RUST_BACKTRACE: '1' };

const sum = (numbers) => numbers.reduce((total, number) => total + Number(number), 0);

/** Null when the output has a summary that cannot be read, or lacks one for tests that started. */
function readCargo(output) {
  const started = [...output.matchAll(/^running (\d+) tests?$/gm)];
  const summaries = output.match(/^test result:.*$/gm) ?? [];
  const read = summaries.map((line) =>
    /^test result: \S+ (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;/.exec(line));
  if (read.includes(null) || read.length !== started.length) return null;
  const [passed, failed, ignored, measured, filtered] = [1, 2, 3, 4, 5].map((field) => sum(read.map((match) => match[field])));
  if (passed + failed + ignored + measured !== sum(started.map((match) => match[1]))) return null;
  return { passed, failed, ignored, filtered };
}

function countCargo(output) {
  const read = readCargo(output);
  return read && { passed: read.passed, failed: read.failed, skipped: read.ignored + read.filtered };
}

/** The suites whose command names one test. All others are left out on purpose, and a second one is a mistake. */
const ONE_TEST = ['ring-memory'];

function countOne(output) {
  const read = readCargo(output);
  if (!read || read.passed + read.failed + read.ignored > 1) return null;
  return { passed: read.passed, failed: read.failed, skipped: read.ignored };
}

/** The entry for `results` in the manifest. A failed one names the check, as a journey does. */
export function judge(id, code, output) {
  const { kind, log } = SUITES[id];
  const runsTests = kind !== 'command';
  const count = ONE_TEST.includes(id) ? countOne : countCargo;
  const counts = runsTests ? count(output) : {};
  const checks = [
    ...(runsTests ? [
      ['summary-readable', counts !== null],
      ['none-failed', counts?.failed === 0],
      ['none-skipped', counts?.skipped === 0],
      ['tests-ran', counts?.passed > 0],
    ] : []),
    ['command-succeeded', code === 0],
    ['log-written', output.trim() !== ''],
  ];
  const failed = checks.find(([, ok]) => !ok);
  const failedTests = runsTests ? [...output.matchAll(/^test (\S+)(?: - should panic)? \.\.\. FAILED\r?$/gm)].map(([, name]) => name) : [];
  return { outcome: failed ? 'fail' : 'pass', ...(failed && { failedCheck: failed[0], failedTests }), ...counts, log };
}
