#!/usr/bin/env node
// The dependency gate of the Mac app (apps/turnlilt). Two checks, both fail closed:
//
//   node scripts/check-app-dependencies.mjs            every crate that is built into the app, with its license
//   node scripts/check-app-dependencies.mjs --bundle A the finished Turnlilt.app: linked frameworks, imported
//                                                      functions and the oldest macOS that its programs accept,
//                                                      that the caption helper does not copy its model into memory,
//                                                      and that both helpers end with the app while they load,
//                                                      and while they compute if their model is in the bundle
//
// The core has its own, stricter gate: scripts/check-core-dependencies.mjs.
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { inspectMemory, memoryClean, memoryPlants, memoryProblems } from './caption-memory.mjs';

process.chdir(path.resolve(import.meta.dirname, '..'));

const APP = 'turnlilt-app';
const RUNE_REV = 'fe9b5cfd5409a32d66958d3ecad4645197ae2c75';
const MIN_MACOS = '26.0';

// Reviewed graph. Adding a name is a review decision: no network client, server, transport or TLS.
const REVIEWED = new Set([
  // the core, SQLite and what builds it
  'turnlilt-core', 'rusqlite', 'bitflags', 'fallible-iterator', 'fallible-streaming-iterator', 'hashlink', 'hashbrown',
  'foldhash', 'smallvec', 'libsqlite3-sys', 'cc', 'find-msvc-tools', 'shlex', 'pkg-config', 'vcpkg',
  'unicode-normalization', 'tinyvec',
  // Rune, all from the one pinned commit
  'rune', 'rune-a11y', 'rune-alloc', 'rune-core', 'rune-deflate', 'rune-devtools', 'rune-edit', 'rune-el', 'rune-font',
  'rune-gpu', 'rune-host', 'rune-image', 'rune-justify', 'rune-layout', 'rune-motion', 'rune-objc', 'rune-paint',
  'rune-present', 'rune-render-core', 'rune-runtime', 'rune-runtime-a11y', 'rune-runtime-paint', 'rune-shape',
  'rune-shell', 'rune-staging', 'rune-svg', 'rune-text', 'rune-text-fonts', 'rune-text-raster', 'rune-text-types',
  'rune-transfer', 'rune-unicode', 'rune-vector', 'rune-window', 'bytemuck', 'libc', 'procwatch', 'raw-window-handle',
  // AppKit, called from src/platform
  'block2', 'objc2', 'objc2-app-kit', 'objc2-core-foundation', 'objc2-core-graphics', 'objc2-encode', 'objc2-foundation',
  'objc2-quartz-core',
  // our own capture crate and the system frameworks that it calls
  'turnlilt-capture-macos', 'mach2', 'objc2-av-foundation', 'objc2-core-audio', 'objc2-core-audio-types',
  // our own crate that starts and ends the helper programs of the next two
  'turnlilt-helper',
  // our own caption crate, which runs llama.cpp in a helper program that CMake builds
  'turnlilt-caption',
  // our own crate that asks the installed Claude Code about a project, and opens no connection itself
  'turnlilt-answer',
  // our own speech crate, and the engine with what builds it. Only the helper program links the engine.
  'turnlilt-speech', 'transcribe-cpp', 'transcribe-cpp-sys', 'transcribe-cpp-types', 'cmake', 'log', 'thiserror',
  'thiserror-impl', 'proc-macro2', 'quote', 'syn', 'unicode-ident', 'serde_json', 'serde_core', 'itoa', 'memchr', 'zmij',
  // the echo canceller of the speech crate, a port of the one in WebRTC without C++, and what builds it
  'sonora-aec3', 'sonora-common-audio', 'sonora-fft', 'sonora-simd', 'derive_more', 'derive_more-impl', 'unicode-xid',
  'rustc_version', 'semver',
]);

const OURS = new Set(['turnlilt-core', 'turnlilt-capture-macos', 'turnlilt-helper', 'turnlilt-speech', 'turnlilt-caption', 'turnlilt-answer']);

const LICENSES = new Set([
  'MIT', 'Zlib', 'MIT OR Apache-2.0', 'MIT/Apache-2.0', 'Zlib OR Apache-2.0 OR MIT', 'MIT OR Apache-2.0 OR Zlib',
  'BSD-2-Clause OR MIT OR Apache-2.0', // mach2
  'MIT AND OFL-1.1', // rune-text-fonts. OFL covers only the fonts of the `embedded-fonts` feature, which is off.
  'MIT AND BSD-3-Clause', // rune-svg
  'BSD-3-Clause', // sonora, its text is in core/crates/turnlilt-speech/licenses
  '(MIT OR Apache-2.0) AND Unicode-3.0', // unicode-ident, used while building, and unicode-normalization in the core
  'Unlicense OR MIT', // memchr, used while building
]);

// Rune features that fetch, serve, play media, embed a browser or listen for commands.
const FORBIDDEN_FEATURES = /^(?:default|devtools|headless|tooling|test-hooks|embedded-fonts|dbus|x11|wayland|net.*|http.*|media.*|web.*|remote.*|update.*|video.*)$/;

const FORBIDDEN_LIBRARIES = /\/(?:Network|CFNetwork|NetworkExtension|WebKit|MultipeerConnectivity|CloudKit)\.framework\//;
const FORBIDDEN_IMPORTS = /^_(?:nw_\w+|getaddrinfo\w*|gethostby\w+|connect|listen|accept|bind|sendto|CFHTTP\w+|CFSocket\w+|CFHost\w+|CFStreamCreatePair\w+|OBJC_CLASS_\$_(?:NS)?(?:URL(?:Session|Connection|Request|Download)\w*|NetService\w*|WK\w+))$/;

// Rune always links a monitor that only reads whether a network path exists, and has no feature to
// leave it out. It opens no connection. It starts only for an app that asks for the status, so the
// app must not ask (NETWORK_STATUS). Any other name from Network.framework fails.
const STATUS_ONLY = new Set(['_nw_path_get_status', '_nw_path_is_constrained', '_nw_path_is_equal', '_nw_path_is_expensive',
  '_nw_path_monitor_cancel', '_nw_path_monitor_create', '_nw_path_monitor_set_queue', '_nw_path_monitor_set_update_handler',
  '_nw_path_monitor_start', '_nw_path_uses_interface_type', '_nw_release', '_nw_retain']);
const NETWORK_FRAMEWORK = '/System/Library/Frameworks/Network.framework/Versions/A/Network';
const NETWORK_STATUS = /\b(?:on_network_change|network_status|NetworkStatus)\b/;

const PACKAGE = /^(\S+) v\S+(?: \(([^)]*)\))?(?: \((?:proc-macro|\*)\))*\|([^|]*)\|([^|]*)$/;

function inspectGraph(out) {
  const problems = [];
  const names = new Set();
  for (const line of out.split(/\r?\n/).filter(Boolean)) {
    const m = PACKAGE.exec(line);
    if (!m) throw new Error(`unparseable cargo tree line: ${JSON.stringify(line)}`);
    const [, name, source = '', license, features] = m;
    if (names.has(name) || name === APP) continue;
    names.add(name);
    if (!REVIEWED.has(name)) problems.push(`${name}: not reviewed. Remove it, or add it to REVIEWED in scripts/check-app-dependencies.mjs for review`);
    if (!OURS.has(name) && !LICENSES.has(license.replace(/ \(\*\)$/, ''))) problems.push(`${name}: license ${license || 'missing'} is not reviewed`);
    if (/^rune(?:-|$)/.test(name)) {
      if (!source.includes(`rev=${RUNE_REV}`)) problems.push(`${name}: not from the pinned commit of Rune`);
      const wrong = features.replace(/ \(\*\)$/, '').split(',').filter((f) => name === 'rune' && FORBIDDEN_FEATURES.test(f));
      if (wrong.length) problems.push(`${name}: feature ${wrong.join(', ')} must stay off in the app`);
    }
  }
  if (!names.has('rune') || !names.has('turnlilt-core')) problems.push('the graph has no Rune or no core, so nothing was checked');
  return { count: names.size, problems };
}

// `needs` proves that the right program was read. Only the app gets Rune's network status.
const SPEECH_HELPER = 'Contents/Helpers/turnlilt-speech-engine';
const CAPTION_HELPER = 'Contents/Helpers/turnlilt-caption-engine';
const PROGRAMS = [
  { file: 'Contents/MacOS/Turnlilt', needs: '/AppKit.framework/', status: true },
  { file: SPEECH_HELPER, needs: '/Metal.framework/', status: false },
  { file: CAPTION_HELPER, needs: '/Metal.framework/', status: false },
];

function inspectBinary({ libraries, imports, loads }, { needs, status } = PROGRAMS[0]) {
  const problems = [];
  const linked = libraries.split('\n').slice(1).map((line) => line.trim().split(' (')[0]).filter(Boolean);
  const used = imports.split('\n').map((line) => line.trim()).filter(Boolean);
  if (!linked.some((path) => path.includes(needs)) || !used.length) problems.push('not the expected program, so nothing was checked');
  for (const path of linked) {
    if (!(status && path === NETWORK_FRAMEWORK) && FORBIDDEN_LIBRARIES.test(path)) problems.push(`links ${path}`);
    if (!/^\/(?:System\/Library|usr\/lib)\//.test(path)) problems.push(`links ${path}, which is not part of macOS`);
  }
  for (const name of used) if (!(status && STATUS_ONLY.has(name)) && FORBIDDEN_IMPORTS.test(name)) problems.push(`imports ${name}`);
  const oldest = /\bminos (\S+)/.exec(loads)?.[1];
  if (oldest !== MIN_MACOS) problems.push(`accepts macOS ${oldest ?? 'unknown'}, expected ${MIN_MACOS}`);
  return { count: linked.length, problems };
}

function inspectSource(files) {
  const problems = files.filter(({ text }) => NETWORK_STATUS.test(text))
    .map(({ path }) => `${path}: asks for the network status, which starts Rune's monitor`);
  if (!files.length) problems.push('no source of the app was found, so nothing was checked');
  return { count: files.length, problems };
}

const ENDS_WITHIN = 2000;
const LOADS_WITHIN = 300_000;
const pause = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

/** Closes the input of a helper, as the end of the app does, and says whether it ends by itself. */
async function endsWithTheApp(helper) {
  const ended = helper.exitCode === null && helper.signalCode === null ? once(helper, 'exit') : [helper.exitCode, helper.signalCode];
  const timer = setTimeout(() => helper.kill('SIGKILL'), ENDS_WITHIN);
  helper.stdin.end();
  const [code, signal] = await ended;
  clearTimeout(timer);
  return signal === null && code === 0;
}

/** The model never comes. A byte that waits in the pipe must not hide its end. */
async function endsWhileLoading(program, model, bytes) {
  const helper = spawn(program, [model], { env: {}, stdio: ['pipe', 'ignore', 'ignore'] });
  helper.stdin.on('error', () => {});
  helper.stdin.write(Buffer.alloc(bytes));
  await pause(200);
  return endsWithTheApp(helper);
}

const number = (n) => { const bytes = Buffer.alloc(4); bytes.writeUInt32LE(n); return bytes; };
/** Half a minute of a tone that swells, for the speech helper to recognize. */
function longAudio() {
  const samples = Float32Array.from({ length: 30 * 16000 }, (_, i) => 0.3 * Math.sin(i / 9) * Math.sin(i / 1500));
  return Buffer.concat([Buffer.from([2]), number(0), number(samples.length), Buffer.from(samples.buffer)]);
}
function longText() {
  const [system, user] = ['Translate into Vietnamese.', 'We can expand to half of the users on Friday, but please keep the old version. '.repeat(8)];
  return Buffer.concat([number(system.length), number(user.length), Buffer.from(system + user)]);
}

/** Counts whole answers after the one that says that the model has loaded. 2 is a part of an answer. */
function answers(output) {
  let count = 0;
  for (let at = 5; at + 5 <= output.length; at += 5 + output.readUInt32LE(at + 1)) if (output[at] !== 2) count += 1;
  return count;
}

const REQUESTS = 4;

/** Loads the real model. With a request, the app ends while the helper computes and others still wait. */
async function endsOnceLoaded(program, model, request) {
  const helper = spawn(program, [model], { env: {}, stdio: ['pipe', 'pipe', 'ignore'] });
  helper.stdin.on('error', () => {});
  let output = Buffer.alloc(0);
  const loaded = new Promise((resolve) => {
    helper.stdout.on('data', (data) => { output = Buffer.concat([output, data]); if (output.length >= 5) resolve(true); });
    helper.once('exit', () => resolve(false));
    setTimeout(resolve, LOADS_WITHIN, false).unref();
  });
  if (!await loaded) { helper.kill('SIGKILL'); return false; }
  if (request) {
    await new Promise((resolve) => { helper.stdin.write(Buffer.concat(Array(REQUESTS).fill(request)), resolve); });
    await pause(100);
    if (answers(output) === REQUESTS) throw new Error(`${program} answered before the app could end, so nothing was checked`);
  }
  const closed = once(helper, 'close');
  const ended = await endsWithTheApp(helper);
  await closed;
  return ended && answers(output) < REQUESTS;
}

async function inspectEnds(bundle) {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'turnlilt-helper-ends-'));
  try {
    const never = path.join(folder, 'voice.gguf');
    run('mkfifo', [never]);
    if (await endsWhileLoading('/bin/sleep', '60', 0)) return ['a program that ignores the end of the app was not noticed'];
    const resources = path.join(bundle, 'Contents/Resources');
    const problems = [];
    for (const [file, noModel, model, needed, request] of [
      [SPEECH_HELPER, folder, path.join(resources, 'speech'), 'speech.gguf', longAudio()],
      [CAPTION_HELPER, never, path.join(resources, 'caption/translate.gguf'), '', longText()],
    ]) {
      const program = path.join(bundle, file);
      const expect = (ended, when) => { if (!ended) problems.push(`${file} does not end with the app ${when}`); };
      expect(await endsWhileLoading(program, noModel, 0), 'while it loads');
      expect(await endsWhileLoading(program, noModel, 1), 'while it loads, once a byte has arrived');
      if (fs.existsSync(path.join(model, needed))) {
        expect(await endsOnceLoaded(program, model), 'once it has loaded');
        expect(await endsOnceLoaded(program, model, request), 'while it computes');
      } else console.log(`note ${file}: its model is not in the bundle, so its end while it computes was not tried`);
    }
    return problems;
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
}

/** Each plant must be reported, or the gate is not detecting anything. */
function selfTest() {
  const rune = `rune v0.0.1 (https://example.invalid/rune?rev=${RUNE_REV}#fe9b5cfd)|MIT|aat`;
  const graph = `${APP} v0.1.0 (/x)||\nturnlilt-core v0.1.0 (/x)||\n${rune}\n`;
  const program = { libraries: 'x:\n /System/Library/Frameworks/AppKit.framework/AppKit (v)\n', imports: '_write\n', loads: `minos ${MIN_MACOS}` };
  const add = (key, text) => ({ ...program, [key]: program[key] + text });
  const helper = { ...program, libraries: 'x:\n /System/Library/Frameworks/Metal.framework/Metal (v)\n' };
  const engine = (change) => inspectBinary({ ...helper, ...change }, PROGRAMS[1]);
  const plants = [
    engine({ libraries: program.libraries }),
    ...['_connect', '_getaddrinfo', '_nw_path_monitor_start'].map((name) => engine({ imports: `_write\n${name}\n` })),
    engine({ libraries: `${helper.libraries} ${NETWORK_FRAMEWORK} (v)\n` }),
    engine({ loads: 'minos 15.0' }),
    ...['reqwest', 'hyper', 'ureq', 'rustls', 'tungstenite', 'quinn'].map((name) => inspectGraph(`${graph}${name} v1.0.0|MIT|\n`)),
    inspectGraph(graph.replace('|MIT|aat', '|MIT|aat,devtools')),
    inspectGraph(graph.replace('|MIT|aat', '|MIT|default')),
    inspectGraph(graph.replace('|MIT|aat', '|GPL-3.0|aat')),
    inspectGraph(graph.replace(RUNE_REV, 'dev')),
    inspectGraph(`${APP} v0.1.0 (/x)||\n`),
    ...['CFNetwork', 'WebKit', 'NetworkExtension'].map((name) => inspectBinary(add('libraries', ` /System/Library/Frameworks/${name}.framework/${name} (v)\n`))),
    inspectBinary(add('libraries', ' /opt/x.dylib (v)\n')),
    ...['_connect', '_getaddrinfo', '_nw_connection_create', '_OBJC_CLASS_$_NSURLSession'].map((name) => inspectBinary(add('imports', `${name}\n`))),
    ...['cx.network_status()', 'app.on_network_change(f)'].map((text) => inspectSource([{ path: 'x.rs', text }])),
    inspectSource([]),
    inspectBinary({ ...program, loads: 'minos 15.0' }),
    ...memoryPlants.map((memory) => ({ problems: memoryProblems(memory) })),
  ];
  const clean = [inspectGraph(graph), engine({}), inspectBinary(program), inspectBinary(add('imports', '_nw_path_monitor_start\n')),
    inspectSource([{ path: 'x.rs', text: 'fn main() {}' }]), { problems: memoryProblems(memoryClean) }];
  const missed = plants.filter((plant) => plant.problems.length === 0).length;
  const wrong = clean.flatMap((result) => result.problems);
  if (missed || wrong.length) throw new Error(`self-test: ${missed} plants missed; clean samples reported: ${wrong.join('; ')}`);
  return plants.length;
}

const run = (command, args) => execFileSync(command, args, { encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'inherit'] });

try {
  console.log(`ok   self-test: ${selfTest()} planted problems are found`);
  const at = process.argv.indexOf('--bundle');
  const bundle = at > 0 ? process.argv[at + 1] : undefined;
  if (process.argv.length > 2 && !bundle) throw new Error('usage: check-app-dependencies.mjs [--bundle <app>]');
  const read = (program) => {
    const file = path.join(bundle, program.file);
    const result = inspectBinary({ libraries: run('otool', ['-L', file]), imports: run('nm', ['-u', file]), loads: run('otool', ['-l', file]) }, program);
    return { count: result.count, problems: result.problems.map((problem) => `${program.file} ${problem}`) };
  };
  // Without Git, because verify.sh also runs this in a plain copy.
  const sources = fs.readdirSync('apps/turnlilt', { recursive: true }).filter((file) => file.endsWith('.rs'))
    .map((file) => ({ path: `apps/turnlilt/${file}`, text: fs.readFileSync(`apps/turnlilt/${file}`, 'utf8') }));
  const results = bundle
    ? PROGRAMS.map(read)
    : [inspectGraph(run('cargo', ['tree', '--locked', '-p', APP, '-e', 'normal,build', '--target', 'aarch64-apple-darwin',
      '--prefix', 'none', '-f', '{p}|{l}|{f}']))];
  const count = results.map((result) => result.count).join(' and ');
  const problems = [...results, inspectSource(sources)].flatMap((result) => result.problems);
  if (bundle) {
    const memory = await inspectMemory(path.join(bundle, CAPTION_HELPER));
    problems.push(...memory.problems.map((problem) => `${CAPTION_HELPER} ${problem}`));
    if (!memory.problems.length) console.log(`ok   caption helper with a made-up model: ${Math.round(memory.footprint / 1e6)} MB of its own, ${Math.round(memory.resident / 1e6)} MB with the mapped file`);
    const ends = await inspectEnds(bundle);
    problems.push(...ends);
    if (!ends.length) console.log('ok   both helpers end with the app');
  }
  for (const problem of problems) console.log(`FAIL ${problem}`);
  if (problems.length) process.exitCode = 1;
  else console.log(`ok   ${bundle ? 'app and helper: linked libraries' : 'graph: crates'} ${count}`);
} catch (error) {
  console.log(`FAIL ${error.message}`);
  process.exitCode = 1;
}
