// The build and tests that the two hosted macOS jobs run. A complete `verify.sh run` repeats them, so
// that its manifest can stand in for a job that got no runner (scripts/merge-gate.mjs). Nothing here
// starts a process. verify.mjs does, and passes the output to these functions.

/** What a suite's log is called, the exact command from ci.yml, and how to count its tests. */
export const SUITES = {
  build: { log: 'build.log', command: ['apps/macos/scripts/build.sh'] },
  core: { log: 'core-tests.log', command: ['cargo', 'test', '--locked', '--no-fail-fast', '-p', 'turnlilt-core'], count: countCargo },
  capture: { log: 'capture-tests.log', command: ['cargo', 'test', '--locked', '--no-fail-fast', '-p', 'turnlilt-capture-macos'], count: countCargo },
  'capture-lint': { log: 'capture-lint.log', command: ['cargo', 'clippy', '--locked', '-p', 'turnlilt-capture-macos', '--all-targets', '--all-features', '--', '-D', 'warnings'] },
  swift: { log: 'swift-tests.log', command: ['swift', 'test', '--package-path', 'apps/macos'], count: countSwift, needs: 'build' },
};

/** The variables a run keeps from its caller. Any other could change a compiler, a flag or a test. */
const KEPT = ['PATH', 'HOME', 'USER', 'LOGNAME', 'TMPDIR', 'LANG'];
export const cleanEnv = (env) => Object.fromEntries(KEPT.filter((name) => env[name] !== undefined).map((name) => [name, env[name]]));

/** The environment that ci.yml sets for every job. */
export const CI_ENV = { CARGO_TERM_COLOR: 'never', CARGO_INCREMENTAL: '0', RUST_BACKTRACE: '1' };

const sum = (numbers) => numbers.reduce((total, number) => total + Number(number), 0);

/** Null when the output has a summary that cannot be read, or lacks one for tests that started. */
function countCargo(output) {
  const started = [...output.matchAll(/^running (\d+) tests?$/gm)];
  const summaries = output.match(/^test result:.*$/gm) ?? [];
  const read = summaries.map((line) =>
    /^test result: \S+ (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;/.exec(line));
  if (read.includes(null) || read.length !== started.length) return null;
  const [passed, failed, ignored, measured, filtered] = [1, 2, 3, 4, 5].map((field) => sum(read.map((match) => match[field])));
  if (passed + failed + ignored + measured !== sum(started.map((match) => match[1]))) return null;
  return { passed, failed, skipped: ignored + filtered };
}

/** Adds up XCTest and Swift Testing. Both report on every run, also when they have no tests. */
function countSwift(output) {
  const count = (pattern) => (output.match(pattern) ?? []).length;
  const totals = [...output.matchAll(/^Test Suite '(?:All|Selected) tests' (?:passed|failed) at .*\n(.*)$/gm)];
  const runs = [...output.matchAll(/^\P{L}*Test run with (\d+) tests?\b.* (?:passed|failed) after /gmu)];
  if (totals.length > 1 || runs.length > 1) return null;
  if (count(/^Test Suite '(?:All|Selected) tests' started/gm) !== totals.length || count(/^\P{L}*Test run started\./gmu) !== runs.length) return null;

  const total = totals.length ? /^\s*Executed (\d+) tests?, with (?:(\d+) tests? skipped and )?(\d+) failures? /.exec(totals[0][1]) : [0, 0, 0, 0];
  if (!total) return null;
  // One test can have several failures, so its own line counts it. Without one, any failure counts.
  const failures = Number(total[3]);
  const failed = failures && Math.max(1, count(/^Test Case '.*' failed \(/gm));
  const testingFailed = count(/^\P{L}*Test (?!run |case |Suite |Case ).* failed after /gmu) || Number(/ failed after $/.test(runs[0]?.[0] ?? ''));
  const testingSkipped = count(/^\P{L}*(?:Test|Suite) (?!Case |Suite |run ).* skipped(?:[.:]|$)/gmu);

  const skipped = Number(total[2] ?? 0) + testingSkipped;
  // Like ci.yml: any other word about skipping counts, so a new format is not read as none.
  const unread = skipped === 0 && output.split('\n').some((line) => /skipped/i.test(line) && !/\b0 tests? skipped/.test(line));
  const tests = Number(total[1]) + Number(runs[0]?.[1] ?? 0);
  return { passed: Math.max(0, tests - failed - testingFailed - skipped), failed: failed + testingFailed, skipped: skipped + Number(unread) };
}

/** The entry for `results` in the manifest. A failed one names the check, as a journey does. */
export function judge(id, code, output) {
  const { log, count } = SUITES[id];
  const counts = count ? count(output) : {};
  const checks = [
    ...(count ? [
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
  'ignored-core-test': { suite: 'core', check: 'none-skipped' },
  'no-core-tests': { suite: 'core', check: 'tests-ran' },
  'failing-capture-test': { suite: 'capture', check: 'none-failed' },
  'ignored-capture-test': { suite: 'capture', check: 'none-skipped' },
  'no-capture-tests': { suite: 'capture', check: 'tests-ran' },
  'undocumented-unsafe': { suite: 'capture-lint', check: 'command-succeeded' },
  'failing-swift-test': { suite: 'swift', check: 'none-failed' },
  'skipped-swift-test': { suite: 'swift', check: 'none-skipped' },
  'no-swift-tests': { suite: 'swift', check: 'tests-ran' },
};
