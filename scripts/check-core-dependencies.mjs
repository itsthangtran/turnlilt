#!/usr/bin/env node
// S00 dependency gate (docs/verification.md). Resolves the turnlilt-core graph, including
// transitive normal and build edges plus the core's own dev edges, for the host and each
// supported target under every feature set. Fails closed: any package outside the reviewed
// list, any forbidden package and any output it cannot parse fails, reporting the path.
// The speech, caption and answer crates and the capture ship with the app, so network crates are rejected there too. The crate
// that starts and ends the helper processes takes nothing but the standard library. The app has its own gate:
// scripts/check-app-dependencies.mjs.
//
//   node scripts/check-core-dependencies.mjs
import { execFileSync } from 'node:child_process';

const CORE = 'turnlilt-core';
const CAPTURE = 'turnlilt-capture-macos';
const HELPER = 'turnlilt-helper';
const SPEECH = 'turnlilt-speech';
const CAPTION = 'turnlilt-caption';
const ANSWER = 'turnlilt-answer';
// The three CI runner targets. `null` is the host default, i.e. no --target.
const TARGETS = [null, 'aarch64-apple-darwin', 'x86_64-unknown-linux-gnu', 'x86_64-pc-windows-msvc'];
const FEATURE_SETS = { default: [], 'no-default-features': ['--no-default-features'], 'all-features': ['--all-features'] };

// Reviewed graph. Adding a name is a review decision: it must not be bindings, a GUI toolkit,
// a native client or a platform implementation (docs/architecture/platform-boundary.md).
const REVIEWED = new Set([
  // rusqlite with bundled SQLite
  'rusqlite', 'bitflags', 'fallible-iterator', 'fallible-streaming-iterator', 'hashlink', 'hashbrown',
  'foldhash', 'smallvec', 'libsqlite3-sys',
  // one form for names of projects that look the same. Tables and small vectors, no I/O
  'unicode-normalization', 'tinyvec',
  // libsqlite3-sys build script
  'cc', 'find-msvc-tools', 'shlex', 'pkg-config', 'vcpkg',
  // tempfile, dev only, and its OS syscall layers
  'tempfile', 'fastrand', 'getrandom', 'cfg-if', 'libc', 'once_cell', 'rustix', 'errno', 'linux-raw-sys',
  'windows-sys', 'windows-link',
]);

// Rejected even if someone adds them to REVIEWED.
const FORBIDDEN = [
  /^turnlilt-(?!core$)/, // any other workspace client or adapter
  /^rune(?:-|$)/,
  /^uniffi/, /^cbindgen$/, /^safer-ffi/, /^swift-(rs|bridge)/, /^flutter_rust_bridge/, /^cxx/, /^jni/, /^napi/,
  /^pyo3/, /^wasm-bindgen/, /^objc/, /^block2$/, /^icrate$/, /^cocoa/, /^core-(foundation|graphics|text|audio)/,
  /^coreaudio/, /^cpal$/, /^windows$/, /^winit$/, /^tao$/, /^wry$/, /^tauri/, /^gtk/, /^gdk/, /^glib/, /^egui/,
  /^eframe$/, /^iced/, /^slint/, /^druid$/, /^fltk/, /^qt/, /^xcb/, /^x11/, /^wayland-/, /^sdl2/,
];

// Network clients, servers, transports and TLS. M1 sends nothing.
const NETWORK = [
  /^reqwest/, /^hyper($|-)/, /^ureq/, /^curl/, /^isahc$/, /^surf$/, /^attohttpc$/, /^minreq$/, /^https?($|-)/, /^httparse$/,
  /^h[23]($|-)/, /^axum/, /^actix/, /^warp$/, /^rocket/, /^tiny_http$/, /^tonic/, /^tower-http$/, /tungstenite$/, /^websocket/,
  /^(tokio-|futures-|hyper-|async-)?(rustls|native-tls|openssl)/, /^boring/, /^s2n-/, /^quinn/, /^quiche$/, /^libp2p/,
  /^mio$/, /^socket2$/, /^hickory-/, /^trust-dns/, /^ssh2$/, /^russh/, /^lettre$/,
];

// Each must be rejected as forbidden by the negative control below.
const NETWORK_SAMPLES = [
  'reqwest', 'hyper', 'hyper-util', 'ureq', 'curl', 'curl-sys', 'http', 'http-body', 'h2', 'h3-quinn', 'axum', 'tonic',
  'tungstenite', 'tokio-tungstenite', 'rustls', 'tokio-rustls', 'hyper-rustls', 'native-tls', 'openssl-sys', 'quinn', 'mio', 'socket2',
];

const INSTEAD = {
  'network-crate': 'M1 sends nothing. Remove the crate, or the feature that pulls it in, and keep the work local.',
  'forbidden-crate': 'Keep bindings, GUI and platform code in the app or its adapters (docs/architecture/platform-boundary.md).',
  'unreviewed-crate': 'Use the standard library or a reviewed crate, or add the name to REVIEWED in scripts/check-core-dependencies.mjs for review.',
  'only-std': 'Keep this crate on the standard library (docs/architecture/platform-boundary.md).',
  'unresolved-graph': 'Make cargo tree --locked succeed for this package, and commit Cargo.lock.',
};
const manifestOf = (pkg) => (pkg === CAPTURE ? 'apps/macos/capture/Cargo.toml' : `core/crates/${pkg}/Cargo.toml`);
const describe = (v) => `${v.manifest}: ${v.rule}: ${v.path}. Instead: ${INSTEAD[v.rule]}`;

const LINE = /^(\d+)(\S+) v\S+(?: \(.*\))?$/;

/** Resolves one graph with cargo and inspects it. */
function check(pkg, target, featureArgs) {
  const args = ['tree', '--locked', '-p', pkg, '-e', 'normal,build,dev', '--prefix', 'depth', '-f', '{p}',
    '--charset', 'ascii', ...featureArgs, ...(target ? ['--target', target] : [])];
  return inspect(pkg, execFileSync('cargo', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] }));
}

/** Returns violations for one `cargo tree` listing; throws on anything it cannot interpret. */
function inspect(pkg, out) {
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
    const matches = (list) => list.some((re) => re.test(name));
    const rule = matches(NETWORK) ? 'network-crate' : matches(FORBIDDEN) ? 'forbidden-crate'
      : pkg === HELPER ? 'only-std' : REVIEWED.has(name) ? null : 'unreviewed-crate';
    if (rule && !violations.has(name)) {
      // The nearest workspace crate above it is the one whose manifest brings it in.
      const owner = stack.slice(0, -1).findLast((parent) => parent.startsWith('turnlilt-'));
      violations.set(name, { rule, name, manifest: manifestOf(owner), path: stack.join(' -> ') });
    }
  }
  if (stack.length === 0) throw new Error(`cargo tree printed no graph for ${pkg}`);
  return { packages: packages.size, violations: [...violations.values()] };
}

let failed = false;
for (const pkg of [CORE, HELPER, SPEECH, CAPTION, ANSWER, CAPTURE]) {
  for (const target of TARGETS) {
    for (const [features, featureArgs] of Object.entries(FEATURE_SETS)) {
      const label = `${pkg} target=${target ?? 'host'} features=${features}`;
      try {
        const { packages, violations } = check(pkg, target, featureArgs);
        const rejected = pkg === CORE || pkg === HELPER ? violations : violations.filter((v) => v.rule === 'network-crate');
        if (rejected.length) {
          failed = true;
          console.log(`FAIL ${label}`);
          for (const v of rejected) console.log(`  ${describe(v)}`);
        } else {
          console.log(`ok   ${label} packages=${packages}`);
        }
      } catch (err) {
        failed = true;
        console.log(`FAIL ${label}\n  ${describe({ manifest: manifestOf(pkg), rule: 'unresolved-graph', path: err.message })}`);
      }
    }
  }
}

// Negative control: the capture adapter calls macOS, so its graph must fail as a core graph would.
try {
  const { violations } = check(CAPTURE, 'aarch64-apple-darwin', []);
  if (violations.some((v) => v.rule === 'forbidden-crate' && v.name.startsWith('objc2'))) {
    console.log(`ok   negative control: the ${CAPTURE} graph is rejected`);
  } else {
    failed = true;
    console.log(`FAIL negative control: the ${CAPTURE} graph was not rejected for objc2`);
  }
} catch (err) {
  failed = true;
  console.log(`FAIL negative control: ${err.message}`);
}

// Negative control: a network crate below a reviewed one must be rejected in every graph, with
// the manifest, the rule and its path.
const missed = NETWORK_SAMPLES.filter((name) => [CORE, SPEECH, CAPTION, ANSWER, CAPTURE].some((pkg) => {
  const { violations } = inspect(pkg, `0${pkg} v0.1.0\n1rusqlite v0.1.0\n2${name} v0.1.0\n`);
  return violations.length !== 1
    || !describe(violations[0]).startsWith(`${manifestOf(pkg)}: network-crate: ${pkg} -> rusqlite -> ${name}. Instead: M1`);
}));
if (missed.length) {
  failed = true;
  console.log(`FAIL negative control: network crates were not rejected: ${missed.join(', ')}`);
} else {
  console.log(`ok   negative control: ${NETWORK_SAMPLES.length} network crates are rejected`);
}

// Negative control: the helper crate must take nothing, not even a crate that the core may use.
const HELPER_SAMPLES = { reqwest: 'network-crate', rune: 'forbidden-crate', objc2: 'forbidden-crate', [CORE]: 'only-std', libc: 'only-std' };
const accepted = Object.entries(HELPER_SAMPLES).filter(([name, rule]) => {
  const { violations } = inspect(HELPER, `0${HELPER} v0.1.0\n1${name} v0.1.0\n`);
  return violations.length !== 1 || !describe(violations[0]).startsWith(`${manifestOf(HELPER)}: ${rule}: ${HELPER} -> ${name}. Instead: `);
});
if (accepted.length) {
  failed = true;
  console.log(`FAIL negative control: ${HELPER} may take ${accepted.map(([name]) => name).join(', ')}`);
} else {
  console.log(`ok   negative control: ${HELPER} takes nothing but the standard library`);
}

if (failed) {
  console.log('Core dependency gate failed.');
  process.exit(1);
}
console.log('Core dependency gate passed.');
