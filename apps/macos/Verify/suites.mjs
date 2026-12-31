// The commands that `faults` runs for a fault that a test or a check of the build must notice. The
// hosted jobs run every test (.github/workflows/ci.yml), so `run` repeats none.

/** `needs` names the suite whose products it reads. */
export const SUITES = {
  build: { command: ['apps/turnlilt/scripts/build.sh'] },
  app: { command: ['cargo', 'test', '--locked', '--no-fail-fast', '-p', 'turnlilt-app'] },
  speech: { command: ['cargo', 'test', '--locked', '--no-fail-fast', '-p', 'turnlilt-speech'] },
  'app-program': { command: ['node', 'scripts/check-app-dependencies.mjs', '--bundle', 'apps/turnlilt/.build/Turnlilt.app'], needs: 'build' },
};

/** The variables a run keeps from its caller. Any other could change a compiler, a flag or a test. */
const KEPT = ['PATH', 'HOME', 'USER', 'LOGNAME', 'TMPDIR', 'LANG'];
export const cleanEnv = (env) => Object.fromEntries(KEPT.filter((name) => env[name] !== undefined).map((name) => [name, env[name]]));

/** The environment that ci.yml sets for every job. */
export const CI_ENV = { CARGO_TERM_COLOR: 'never', CARGO_INCREMENTAL: '0', RUST_BACKTRACE: '1' };

const fails = (test) => `test ${test} ... FAILED`;

// Each fault is patches/<name>.patch. `suite` must fail and write exactly the line `check`, so that
// another test that fails by chance does not count.
export const SUITE_FAULTS = {
  'real-inputs-by-default': { suite: 'app', check: fails('launch::tests::another_profile_records_only_when_told_to') },
  'words-lost-after-a-cut': { suite: 'speech', check: fails('worker::tests::five_minutes_without_a_pause_are_cut_and_nothing_is_lost_or_doubled') },
  'unstored-long-speech': { suite: 'speech', check: fails('worker::tests::each_part_of_long_speech_is_settled_before_the_next_one_opens') },
  'network-call-in-app': { suite: 'app-program', check: 'FAIL Contents/MacOS/Turnlilt imports _connect' },
};
