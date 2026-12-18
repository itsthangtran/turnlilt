#!/usr/bin/env node
// S00 dependency gate (docs/verification.md). Resolves the turnlilt-core graph, including
// transitive normal and build edges plus the core's own dev edges, for the host and each
// supported target under every feature set. Fails closed: any package outside the reviewed
// list, any forbidden package and any output it cannot parse fails, reporting the path.
//
//   node scripts/check-core-dependencies.mjs
import { execFileSync } from 'node:child_process';

const CORE = 'turnlilt-core';
// The three CI runner targets. `null` is the host default, i.e. no --target.
const TARGETS = [null, 'aarch64-apple-darwin', 'x86_64-unknown-linux-gnu', 'x86_64-pc-windows-msvc'];
const FEATURE_SETS = { default: [], 'no-default-features': ['--no-default-features'], 'all-features': ['--all-features'] };

// Reviewed graph. Adding a name is a review decision: it must not be bindings, a GUI toolkit,
// a native client or a platform implementation (docs/architecture/platform-boundary.md).
const REVIEWED = new Set([
  // rusqlite with bundled SQLite
  'rusqlite', 'bitflags', 'fallible-iterator', 'fallible-streaming-iterator', 'hashlink', 'hashbrown',
  'foldhash', 'smallvec', 'libsqlite3-sys',
  // libsqlite3-sys build script
  'cc', 'find-msvc-tools', 'shlex', 'pkg-config', 'vcpkg',
  // tempfile, dev only, and its OS syscall layers
  'tempfile', 'fastrand', 'getrandom', 'cfg-if', 'libc', 'once_cell', 'rustix', 'errno', 'linux-raw-sys',
  'windows-sys', 'windows-link',
]);

// Rejected even if someone adds them to REVIEWED.
const FORBIDDEN = [
  /^turnlilt-(?!core$)/, // bindings and any other workspace client or adapter
  /^uniffi/, /^cbindgen$/, /^safer-ffi/, /^swift-(rs|bridge)/, /^flutter_rust_bridge/, /^cxx/, /^jni/, /^napi/,
  /^pyo3/, /^wasm-bindgen/, /^objc/, /^block2$/, /^icrate$/, /^cocoa/, /^core-(foundation|graphics|text|audio)/,
  /^coreaudio/, /^cpal$/, /^windows$/, /^winit$/, /^tao$/, /^wry$/, /^tauri/, /^gtk/, /^gdk/, /^glib/, /^egui/,
  /^eframe$/, /^iced/, /^slint/, /^druid$/, /^fltk/, /^qt/, /^xcb/, /^x11/, /^wayland-/, /^sdl2/,
];

const LINE = /^(\d+)(\S+) v\S+(?: \(.*\))?$/;

/** Returns violations for one resolved graph; throws on anything it cannot interpret. */
function check(pkg, target, featureArgs) {
  const args = ['tree', '--locked', '-p', pkg, '-e', 'normal,build,dev', '--prefix', 'depth', '-f', '{p}',
    '--charset', 'ascii', ...featureArgs, ...(target ? ['--target', target] : [])];
  const out = execFileSync('cargo', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
  const lines = out.split(/\r?\n/).filter(Boolean);
  const stack = [];
  const violations = new Map();
  const packages = new Set();
  for (const line of lines) {
    const m = LINE.exec(line);
    if (!m) throw new Error(`unparseable cargo tree line: ${JSON.stringify(line)}`);
    const depth = Number(m[1]);
    const name = m[2];
    if (depth > stack.length || (depth === 0) !== (stack.length === 0)) {
      throw new Error(`unexpected depth ${depth} at ${JSON.stringify(line)}`);
    }
    stack.length = depth;
    stack.push(name);
    if (depth === 0) {
      if (name !== pkg) throw new Error(`root is ${name}, expected ${pkg}`);
      continue;
    }
    packages.add(name);
    const forbidden = FORBIDDEN.some((re) => re.test(name));
    if ((forbidden || !REVIEWED.has(name)) && !violations.has(name)) {
      violations.set(name, `${forbidden ? 'forbidden' : 'unreviewed'} ${name}: ${stack.join(' -> ')}`);
    }
  }
  if (stack.length === 0) throw new Error(`cargo tree printed no graph for ${pkg}`);
  return { packages: packages.size, violations: [...violations.values()] };
}

let failed = false;
for (const target of TARGETS) {
  for (const [features, featureArgs] of Object.entries(FEATURE_SETS)) {
    const label = `target=${target ?? 'host'} features=${features}`;
    try {
      const { packages, violations } = check(CORE, target, featureArgs);
      if (violations.length) {
        failed = true;
        console.log(`FAIL ${label}`);
        for (const v of violations) console.log(`  ${v}`);
      } else {
        console.log(`ok   ${label} packages=${packages}`);
      }
    } catch (err) {
      failed = true;
      console.log(`FAIL ${label}: ${err.message}`);
    }
  }
}

// Negative control: the bindings graph must be rejected, or the gate is not detecting anything.
try {
  const { violations } = check('turnlilt-bindings', null, []);
  if (violations.some((v) => v.startsWith('forbidden uniffi'))) {
    console.log('ok   negative control: turnlilt-bindings graph is rejected');
  } else {
    failed = true;
    console.log('FAIL negative control: turnlilt-bindings graph was not rejected for uniffi');
  }
} catch (err) {
  failed = true;
  console.log(`FAIL negative control: ${err.message}`);
}

if (failed) {
  console.log('Core dependency gate failed.');
  process.exit(1);
}
console.log('Core dependency gate passed.');
