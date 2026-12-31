// The planted faults. Each is patches/<name>.patch, or `patch`. It must make its `suite` or `journey`
// fail at exactly `check`. Every suite and journey needs at least one.
//
// The tests that the faults of a suite add are new files, so that a change to the real ones does not break
// the patch. With `stale`, the suite first passes without the patch. The patched file then returns with
// its old time, as after restoring a backup, so Cargo would reuse the products of the good source.
//
// The list is JSON, because scripts/needed-faults.mjs reads it and must not run the code of a pull request.
import fs from 'node:fs';
import path from 'node:path';

export const FAULTS = JSON.parse(fs.readFileSync(path.join(import.meta.dirname, 'faults.json'), 'utf8'));
