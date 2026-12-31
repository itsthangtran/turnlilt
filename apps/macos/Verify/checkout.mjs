// Makes the copy of the source that `faults` patches and `try` builds.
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
    let there = fs.lstatSync(to, { throwIfNoEntry: false });
    if (there?.isDirectory()) { // that a file has replaced
      fs.rmSync(to, { recursive: true });
      there = undefined;
    }
    if (!there || !good.equals(fs.readFileSync(to))) {
      fs.mkdirSync(path.dirname(to), { recursive: true });
      fs.writeFileSync(to, good);
    }
    fs.chmodSync(to, fs.statSync(from).mode);
  }
}

/** Links the copy to the models and libraries that Git ignores. A fresh checkout has no folder for them yet. */
export function linkTools(root, copy) {
  const tools = path.join(root, '.tools');
  fs.mkdirSync(tools, { recursive: true });
  fs.symlinkSync(tools, path.join(copy, '.tools'));
}
