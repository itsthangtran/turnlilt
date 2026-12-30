// The build and tests that the two hosted macOS jobs run. A complete `verify.sh run` repeats them, so
// that its manifest can stand in for a job that got no runner (scripts/merge-gate.mjs). Nothing here
// starts a process. verify.mjs does, and passes the output to these functions.
import fs from 'node:fs';
import path from 'node:path';

/**
 * Each suite's log, the exact command from ci.yml, and its kind. A `test` suite must report how many
 * tests ran. A `command` only passes or fails. `needs` names the suite whose products it reads. The
 * merge gate reads the same file.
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
  return { outcome: failed ? 'fail' : 'pass', ...(failed && { failedCheck: failed[0] }), ...counts, log };
}

// Each fault is patches/<name>.patch, or `patch`. It must make `suite` fail at exactly `check`. The
// tests are new files, so that a change to the real ones does not break the patch. With `stale`, the
// suite first passes without the patch. The patched file then returns with its old time, as after
// restoring a backup, so Cargo would reuse the products of the good source.
export const SUITE_FAULTS = {
  'broken-build': { suite: 'build', check: 'command-succeeded' },
  'stale-core-in-app': { suite: 'build', check: 'command-succeeded', patch: 'broken-core', stale: true },
  'stale-core-in-tests': { suite: 'core', check: 'tests-ran', patch: 'broken-core', stale: true },
  'failing-core-test': { suite: 'core', check: 'none-failed' },
  'caption-joins-wrong-neighbor': { suite: 'core', check: 'none-failed' },
  'caption-joins-at-and': { suite: 'core', check: 'none-failed' },
  'caption-joined-twice': { suite: 'core', check: 'none-failed' },
  'caption-joined-words-doubled': { suite: 'core', check: 'none-failed' },
  'caption-joined-words-lost': { suite: 'core', check: 'none-failed' },
  'caption-written-over': { suite: 'core', check: 'none-failed' },
  'caption-early-wrong-words': { suite: 'core', check: 'none-failed' },
  'caption-early-asked-again': { suite: 'core', check: 'none-failed' },
  'caption-early-shows': { suite: 'core', check: 'none-failed' },
  'caption-made-up-word-stays': { suite: 'core', check: 'none-failed' },
  'caption-made-up-word-drops-any': { suite: 'core', check: 'none-failed' },
  'caption-draft-with-other-word': { suite: 'core', check: 'none-failed' },
  'caption-joins-at-comma': { suite: 'core', check: 'none-failed' },
  'caption-draft-changes-twice': { suite: 'core', check: 'none-failed' },
  'caption-draft-vanishes': { suite: 'core', check: 'none-failed' },
  'caption-draft-before-new-lines': { suite: 'core', check: 'none-failed' },
  'ignored-core-test': { suite: 'core', check: 'none-skipped' },
  'no-core-tests': { suite: 'core', check: 'tests-ran' },
  'failing-capture-test': { suite: 'capture', check: 'none-failed' },
  'ignored-capture-test': { suite: 'capture', check: 'none-skipped' },
  'no-capture-tests': { suite: 'capture', check: 'tests-ran' },
  'zeroed-ring': { suite: 'ring-memory', check: 'none-failed' },
  'undocumented-unsafe': { suite: 'capture-lint', check: 'command-succeeded' },
  'failing-speech-test': { suite: 'speech', check: 'none-failed' },
  'ignored-speech-test': { suite: 'speech', check: 'none-skipped' },
  'no-speech-tests': { suite: 'speech', check: 'tests-ran' },
  'cut-anywhere': { suite: 'speech', check: 'none-failed' },
  'words-lost-after-a-cut': { suite: 'speech', check: 'none-failed' },
  'unstored-long-speech': { suite: 'speech', check: 'none-failed' },
  'speech-lint-warning': { suite: 'speech-lint', check: 'command-succeeded' },
  'failing-caption-test': { suite: 'caption', check: 'none-failed' },
  'ignored-caption-test': { suite: 'caption', check: 'none-skipped' },
  'no-caption-tests': { suite: 'caption', check: 'tests-ran' },
  'caption-lint-warning': { suite: 'caption-lint', check: 'command-succeeded' },
  'caption-keeps-older-lines': { suite: 'caption', check: 'none-failed' },
  'caption-after-stop': { suite: 'caption', check: 'none-failed' },
  'caption-model-kept': { suite: 'caption', check: 'none-failed' },
  'caption-line-breaks': { suite: 'caption', check: 'none-failed' },
  'caption-half-words': { suite: 'caption', check: 'none-failed' },
  'caption-words-after-stop': { suite: 'caption', check: 'none-failed' },
  'caption-words-sent-again': { suite: 'caption', check: 'none-failed' },
  'joined-sentence-jumps': { suite: 'app', check: 'none-failed' },
  'failing-app-test': { suite: 'app', check: 'none-failed' },
  'ignored-app-test': { suite: 'app', check: 'none-skipped' },
  'no-app-tests': { suite: 'app', check: 'tests-ran' },
  'lint-in-app': { suite: 'app-lint', check: 'command-succeeded' },
  'real-inputs-by-default': { suite: 'app', check: 'none-failed' },
  'panel-focuses-itself': { suite: 'app', check: 'none-failed' },
  'layout-unheard': { suite: 'app', check: 'none-failed' },
  'line-for-every-loss': { suite: 'app', check: 'none-failed' },
  'open-menu-moves': { suite: 'app', check: 'none-failed' },
  'claims-to-record': { suite: 'app', check: 'none-failed' },
  'network-status-in-app': { suite: 'app-gate', check: 'command-succeeded' },
  'network-call-in-app': { suite: 'app-program', check: 'command-succeeded' },
  'caption-model-copied': { suite: 'app-program', check: 'command-succeeded' },
  'caption-table-read-whole': { suite: 'app-program', check: 'command-succeeded' },
};
