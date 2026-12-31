// Makes the disposable copy of the source that `faults` patches.
import fs from 'node:fs';
import path from 'node:path';

import { must } from './processes.mjs';

/**
 * Makes `copy` hold exactly these files of `root`. Cargo compares file times, so only a file that differs
 * is written, which gives it a new time: Cargo then rebuilds what it is in, and nothing else.
 */
export function restoreCopy(root, files, copy) {
  fs.mkdirSync(copy, { recursive: true });
  const wanted = new Set(files);
  // Not readdir, which follows the link to the speech model.
  for (const file of must('/usr/bin/find', [copy, '!', '-type', 'd', '-print0']).split('\0').filter(Boolean)) {
    if (!wanted.has(path.relative(copy, file))) fs.rmSync(file);
  }
  for (const file of files) {
    const [from, to] = [path.join(root, file), path.join(copy, file)];
    const good = fs.readFileSync(from);
    if (fs.existsSync(to) && good.equals(fs.readFileSync(to))) continue;
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.writeFileSync(to, good, { mode: fs.statSync(from).mode });
  }
}
