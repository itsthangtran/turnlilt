// The planted faults. Each is patches/<name>.patch, or `patch`. It must make its `suite` or `journey`
// fail at exactly `check`. Every suite and journey needs at least one.
//
// In a suite, any failed test ends at the check none-failed. So such a fault names the `test` that shows what
// the patch breaks, and counts as caught only when that one failed. Take the name from the log of a real run.
//
// The tests that the faults of a suite add are new files, so that a change to the real ones does not break
// the patch. With `stale`, the suite first passes without the patch. The patched file then returns with
// its old time, as after restoring a backup, so Cargo would reuse the products of the good source.
//
// The list is JSON, because scripts/needed-faults.mjs reads it and must not run the code of a pull request.
import fs from 'node:fs';
import path from 'node:path';

export const FAULTS = JSON.parse(fs.readFileSync(path.join(import.meta.dirname, 'faults.json'), 'utf8'));

/** What a suite or journey says about its planted fault: whether it is `caught`, and the line that tells it. */
export function judgeFault(id, { suite, journey, check, test }, { failedCheck, failedTests = [] }) {
  const target = suite ?? journey;
  if (failedCheck === check && (!test || failedTests.includes(test))) {
    return { caught: true, line: `ok   ${id} caught: ${target} failed at ${check}${test ? ` in ${test}` : ''}` };
  }
  const instead = failedCheck ? `failed at ${[failedCheck, ...failedTests.length ? ['in', failedTests.join(' ')] : []].join(' ')}` : 'passed';
  return { caught: false, line: `FAIL ${id} missed: ${target} ${instead}, expected a failure at ${check}${test ? ` in ${test}` : ''}` };
}
