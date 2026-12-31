#!/usr/bin/env node
// Repository rules (AGENTS.md). Checks every file listed by `git ls-files`, as it is in the
// working tree. Prints file:line, the rule and the supported alternative for each violation.
//
//   node scripts/check-repository-rules.mjs              check this repository
//   node scripts/check-repository-rules.mjs --self-test  plant every violation and require its detection
//   node scripts/check-repository-rules.mjs --update-comments  drop removed comments from old-comments.json
//
// Swift and Rust comments and strings are checked like code. Skipping them would hide
// NSClassFromString("URLSession"). The only exceptions: the Markdown rule skips code blocks and code
// spans, because GitHub does not render links there, and an https link in a Rust comment that
// rust-comment allows is not a network address.
//
// These are text checks. They do not see a subprocess, a plain file used as a store, a URL or
// team ID that is split up, or a load from a URL built elsewhere. Reviewers still judge those.
//
// CI logs are public. Only say() prints, and describe() formats every violation. Both withhold
// private values, whatever a rule returns.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { rustComments } from './rust-comments.mjs';

const ROOT = path.resolve(import.meta.dirname, '..');

// Copied design files. design-snapshot.mjs --check pins each one by SHA-256 and rejects extra
// files, so images are allowed here. Every other rule still applies to them.
const DESIGN_COPY = /^docs\/design\/(?:canvas|design-system)\//;

// Everything that is built into an app: the Mac app, its capture adapter, and any Swift that a later
// speech engine needs. Turnlilt Verify drives the app from outside and is not part of it.
const inAnApp = (file) => /^apps\/(?!macos\/Verify\/).*\.(?:rs|swift)$/.test(file);
/** Plants in turn in the app, in the capture adapter and in Swift. */
const plantInAnApp = (name) => (id) => [`apps/turnlilt/src/${name}-${id}.rs`, `apps/macos/capture/src/${name}-${id}.rs`,
  `apps/macos/speech/${name}-${id}.swift`][Number(id.match(/\d+$/)) % 3];
const inOurRust = (file) => /^(?:core|apps)\//.test(file) && file.endsWith('.rs');
const inAnyFile = () => true;
const lineAt = (text, index) => text.slice(0, index).split('\n').length;

// For each Rust file, one hash for every comment line that was there before the rule.
const OLD_COMMENTS = 'scripts/old-comments.json';
const UPDATE_COMMENTS = 'node scripts/check-repository-rules.mjs --update-comments';
const commentHash = (text) => createHash('sha256').update(text).digest('hex').slice(0, 12);
const readOldComments = (repo) => JSON.parse(repo.files.get(OLD_COMMENTS)?.text ?? '{}');

/** Splits the refused comments of one Rust file into old ones and new ones, and counts the old ones that are gone. */
function compareComments(file, repo, listed) {
  const left = [...listed];
  const added = [];
  const kept = [];
  for (const comment of rustComments(file, repo).refused) {
    const hash = commentHash(comment.text);
    const at = left.indexOf(hash);
    if (at < 0) added.push(comment);
    else kept.push(...left.splice(at, 1));
  }
  return { added, kept, gone: left.length };
}

/** A pattern for importing any of these Swift modules, with a sample for each module. */
const importOf = (...modules) => [
  new RegExp(`\\bimport\\s+(?:(?:class|struct|enum|protocol|func|var|let|typealias)\\s+)?(?:${modules.join('|')})\\b`, 'g'),
  ...modules.map((m) => `import ${m}`), `@preconcurrency import class ${modules[0]}.Thing`,
];

/**
 * A rule made of [pattern, ...samples] rows. Every sample becomes a planted violation, and the
 * self-test rejects a row without one. `privateValue` names what a privacy rule looks for. Such a
 * rule also checks file paths, and everything it matches is withheld from all output.
 */
function patternRule({ name, instead, applies, plantPath, patterns, clean, privateValue, privatePaths = [], allow = () => false }) {
  const matches = (text) => patterns.some(([re]) => [...text.matchAll(re)].some((m) => !allow(m[0])));
  return {
    name,
    instead,
    privateValue,
    matches,
    unplanted: [
      ...patterns.filter((row) => row.length < 2).map(([re]) => String(re)),
      ...(privateValue && !privatePaths.length ? ['file paths'] : []),
    ],
    plants: [
      ...patterns.flatMap(([re, ...samples], i) =>
        samples.map((sample, j) => ({ path: plantPath(`${i}-${j}`), text: `first line\n${sample}\n`, line: 2, by: String(re) }))),
      ...privatePaths.map((file) => ({ path: file, text: 'x\n', line: 1, by: 'path' })),
    ],
    clean: clean.map((text, i) => ({ path: plantPath(`clean-${i}`), text })),
    *find(file, repo) {
      if (!applies(file.path)) return;
      if (privateValue && matches(`/${file.path}`)) yield { line: 1, by: 'path' };
      for (const [re] of patterns) {
        for (const m of file.text.matchAll(re)) {
          if (allow(m[0], { file, repo, index: m.index })) continue;
          yield { line: lineAt(file.text, m.index), by: String(re), what: `found ${m[0].replace(/\s+/g, ' ')}` };
        }
      }
    },
  };
}

// Samples of private values are assembled here so that this file passes its own check.
const SAMPLE_TEAM = ['ABCDE', '12345'].join('');
const SAMPLE_SHA1 = 'AB12'.repeat(10);
const samplePath = (...parts) => ['', ...parts].join('/');
const sampleEmail = (user, domain) => [user, domain].join('@');
// Every private sample contains one of these, and none may appear in the self-test's output.
const PRIVATE_MARKERS = ['someone', 'Some Person', 'runner2', 'runner-two', 'ABCDEFGHIJ', SAMPLE_TEAM, SAMPLE_SHA1, SAMPLE_SHA1.match(/../g).join(':')];

const ARTIFACT = new RegExp(`\\.(?:${[
  'wav', 'mp3', 'm4a', 'aac', 'flac', 'caf', 'aiff?', 'ogg', 'opus', 'pcm',
  '(?:db3?|sqlite3?)(?:-wal|-shm|-journal)?',
  'png', 'jpe?g', 'heic', 'gif', 'webp', 'tiff?', 'bmp', 'mov', 'mp4', 'm4v', 'webm', 'mkv',
  'log',
].join('|')})$|\\.xcresult/`, 'i');

const SETTINGS_PAGE = 'apps/turnlilt/src/platform/settings_page.rs';
// The self-test plants more files of this name, in folders that no crate builds.
const isSettingsPage = (file) => file.replace(/^apps\/turnlilt\/plant-\d+\//, 'apps/turnlilt/src/') === SETTINGS_PAGE;
const SETTINGS_PAGE_ENTRY = 'pub fn open_settings_page(page: Fix) -> bool {';
const OPENS = /\bopen_url\w*|\bopenURL\w*|\bURLWithString\w*|x-apple\.systempreferences:[^"\s]*/g;
// Each may appear once.
const SETTINGS_PAGE_MAY = [
  'x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone',
  'x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture',
  'x-apple.systempreferences:com.apple.Sound-Settings.extension',
  'x-apple.systempreferences:com.apple.Software-Update-Settings.extension',
  'URLWithString',
  'openURL',
];
const SETTINGS_PAGE_SAMPLE = `${SETTINGS_PAGE_ENTRY}\n${SETTINGS_PAGE_MAY.join('\n')}\n}\n`;

// The panel's test calls AppKit as macOS does.
const MAY_BE_UNSAFE = /^apps\/(?:turnlilt\/(?:src\/platform(?:\.rs$|\/)|tests\/panel\.rs$)|macos\/capture\/)/;

const RULES = [
  patternRule({
    name: 'no-network-api',
    instead: 'M1 sends nothing. Do the work locally, or hand the data to turnlilt-core in process.',
    applies: inAnApp,
    plantPath: plantInAnApp('network'),
    allow: (m, at) => m.toLowerCase() === 'https://' && at?.file.path.endsWith('.rs')
      && rustComments(at.file, at.repo).allowed.some(([from, to]) => from < at.index && at.index < to),
    patterns: [
      importOf('Network', 'CFNetwork', 'NetworkExtension', 'WebKit', 'MultipeerConnectivity', 'CloudKit'),
      [/\bobjc2_(?:network|cf_network|network_extension|web_kit|multipeer_connectivity|cloud_kit)\b/g, 'use objc2_network::*;',
        'objc2_cf_network::x()', 'use objc2_network_extension as n;', 'use objc2_web_kit::A;', 'use objc2_multipeer_connectivity::A;', 'use objc2_cloud_kit::A;'],
      [/\b(?:reqwest|hyper|ureq|curl|isahc|surf|attohttpc|minreq|quinn|tungstenite)::/g, 'reqwest::blocking::get(a)', 'hyper::Request::new(b)',
        'ureq::get(a)', 'curl::easy::Easy::new()', 'isahc::get(a)', 'surf::get(a)', 'attohttpc::get(a)', 'minreq::get(a)', 'quinn::Endpoint::client(a)',
        'tungstenite::connect(a)'],
      [/\b\w*[wW]ithContentsOfURL\w*/g, 'NSData::dataWithContentsOfURL(&url)', 'NSImage::initWithContentsOfURL(a, &url)'],
      [/\b(?:NS)?URL(?:Session|Connection|Request|Download|Protocol)\w*/g, 'URLSession.shared', 'NSURLConnection()',
        'URLRequest(url: url)', 'NSURLDownload()', 'class P: URLProtocol {}', 'NSClassFromString("NSURLSession")', 'class!(NSURLSession)', 'use objc2_foundation::NSURLSession;'],
      [/\b(?:NW[A-Z]|nw_)\w+/g, 'NWConnection(to: endpoint, using: .tcp)', 'nw_connection_create(e, p)'],
      [/\b(?:CF(?:HTTP|Socket|Host|NetService|StreamCreatePairWith)|(?:NS)?NetService)\w*/g, 'CFHTTPMessageCreateRequest()',
        'CFSocketCreate()', 'CFHostCreateWithName()', 'CFNetServiceCreate()', 'CFStreamCreatePairWithSocketToHost()', 'NetServiceBrowser()'],
      [/\b(?:getaddrinfo|[AP]F_INET6?)\b/g, 'getaddrinfo(host, port, nil, &list)', 'socket(AF_INET, SOCK_STREAM, 0)', 'socket(PF_INET6, 1, 0)'],
      [/\b(?:WK[A-Z]\w+|AsyncImage)\b/g, 'WKWebView()', 'AsyncImage(url: url)'],
      [/\bcontentsOf\s*:\s*URL\s*\(\s*string\s*:/g, 'try Data(contentsOf: URL(string: address)!)', 'Data(contentsOf:\n    URL(\n        string: address)!)'],
      [/\b(?:https?|wss?):\/\//gi, 'URL(string: "https://example.com")!.lines', 'AVPlayer(url: URL(string: "http://example.com")!)',
        'let a = "wss://example.com"', 'let a = "ws://example.com"'],
    ],
    clean: ['import AppKit\nimport NetworkFreeModule\nlet url = URL(fileURLWithPath: path)\nlet data = try Data(contentsOf: url)\n',
      'use objc2_app_kit::NSApplication;\nlet network = NSURL::fileURLWithPath(&path);\n'],
  }),
  {
    name: 'core-forbids-unsafe',
    instead: 'Put unsafe_code = "forbid" under [lints.rust] in this manifest. It covers the library, tests, examples and build script.',
    plants: ['', '[lints.rust]\nunsafe_code = "deny"\n', '[lints.rust]\n# unsafe_code = "forbid"\n', '[lints.clippy]\nunsafe_code = "forbid"\n',
      '[lints.rust]\n[dependencies]\nunsafe_code = "forbid"\n', '[lints]\nworkspace = true\n',
    ].map((lints, i) => ({ path: `core/unsafe-${i}/Cargo.toml`, text: `[package]\nname = "turnlilt-core"\n${lints}`, line: 2 })),
    clean: [
      { path: 'core/safe/Cargo.toml', text: '[package]\nname = "turnlilt-core"\n\n[lints.rust]\nunused = "warn"\nunsafe_code = "forbid"\n' },
      { path: 'core/other/Cargo.toml', text: '[package]\nname = "turnlilt-app"\n' },
    ],
    // Finds the manifest by package name, so moving the crate does not switch the rule off.
    *find(file) {
      if (path.posix.basename(file.path) !== 'Cargo.toml') return;
      const name = /^name\s*=\s*"turnlilt-core"/m.exec(file.text);
      if (!name || /^\[lints\.rust\][^\n]*\n(?:(?!\[).*\n)*?unsafe_code\s*=\s*"forbid"/m.test(file.text)) return;
      yield { line: lineAt(file.text, name.index), what: 'the core does not forbid unsafe code in every target' };
    },
  },
  patternRule({
    name: 'app-unsafe-in-platform',
    instead: 'Call AppKit from apps/turnlilt/src/platform and audio from apps/macos/capture. Give the rest of the app a safe function.',
    applies: (file) => /^apps\/.*\.rs$/.test(file) && !MAY_BE_UNSAFE.test(file),
    plantPath: (id) => `apps/turnlilt/src/platform-${id}.rs`,
    patterns: [
      [/\bunsafe(?:_code)?\b/g, 'unsafe { call() }', 'unsafe extern "C" {}', '#[unsafe(no_mangle)]', '#![allow(unsafe_code)]', '#[expect(unsafe_code, reason = "x")]'],
    ],
    clean: ['use crate::platform;\nplatform::take_windows_off();\n'],
  }),
  patternRule({
    name: 'no-server-speech',
    instead: 'Apple may process this audio on a server. Use on-device SpeechAnalyzer or a local model, as chosen in S03.',
    applies: inAnApp,
    plantPath: plantInAnApp('speech'),
    patterns: [
      [/\bSFSpeech\w*/g, 'SFSpeechRecognizer(locale: locale)', 'SFSpeechAudioBufferRecognitionRequest()', 'SFSpeechURLRecognitionRequest(url: url)',
        'SFSpeechRecognizer::initWithLocale(a, &locale)', 'use objc2_speech::SFSpeechRecognizer;'],
    ],
    clean: ['import Speech\nlet a = SpeechAnalyzer(modules: [SpeechTranscriber(locale: l), DictationTranscriber(locale: l)])\n'],
  }),
  patternRule({
    name: 'no-core-network',
    instead: 'M1 sends nothing. Keep the work in process and exchange data with the app through the public API of turnlilt-core.',
    applies: inOurRust,
    plantPath: (id) => `${id.endsWith('-1') ? 'apps/macos' : 'core/crates'}/plant-${id}/build.rs`,
    patterns: [
      [/\b(?:std|tokio)::net\b/g, 'use std::net::TcpStream;', 'let s = ::std::net::UdpSocket::bind(a);', 'use tokio::net::TcpListener;'],
      // Grouped imports, which may span lines.
      [/\b(?:std|tokio)::\{(?:[^;]*?[{,\s])?net\b/g, 'use std::{net::TcpStream, io};', 'use std::{io::{self, Read}, net};', 'use tokio::{\n    io, net::TcpStream,\n};'],
    ],
    clean: ['use std::{io, path::Path};\nlet net = 1;\n'],
  }),
  {
    // Rune's own opener, AppKit's, and any address that another app would open.
    name: 'no-open-url',
    instead: `Turnlilt opens nothing outside itself except four pages of System Settings, in ${SETTINGS_PAGE}.`,
    plants: [
      ...['tx.open_url(link);', 'tx.open_url_then(link, done);', 'workspace.openURL(&url);', 'workspace.openURLs_withApplicationAtURL(a);',
        'NSURL::URLWithString(&text);', 'let page = "x-apple.systempreferences:x";',
      ].map((code, i) => ({ path: `apps/turnlilt/src/plant-${i}.rs`, text: `first line\n${code}\n`, line: 2 })),
      ...['workspace.openURL(&other);', 'let page = "x-apple.systempreferences:other";', 'let page = "https://example.com";',
        'pub fn open_text(page: &str) {}', 'tx.open_url(link);',
      ].map((code, i) => ({ path: `apps/turnlilt/plant-${i}/platform/settings_page.rs`, text: `${SETTINGS_PAGE_SAMPLE}${code}\n`, line: SETTINGS_PAGE_SAMPLE.split('\n').length, also: 'no-network-api' })),
    ],
    clean: [
      { path: SETTINGS_PAGE, text: SETTINGS_PAGE_SAMPLE },
      { path: 'apps/turnlilt/src/clean.rs', text: 'platform::open_settings_page(page);\n' },
    ],
    *find(file) {
      if (!inOurRust(file.path)) return;
      const left = isSettingsPage(file.path) ? [...SETTINGS_PAGE_MAY] : [];
      for (const m of file.text.matchAll(OPENS)) {
        const at = left.indexOf(m[0]);
        if (at < 0) yield { line: lineAt(file.text, m.index), what: m[0] };
        else left.splice(at, 1);
      }
      if (!isSettingsPage(file.path)) return;
      for (const m of file.text.matchAll(/\bpub\b[^\n]*|https?:\/\//g)) {
        if (m[0] !== SETTINGS_PAGE_ENTRY) yield { line: lineAt(file.text, m.index), what: m[0] };
      }
    },
  },
  patternRule({
    name: 'no-second-store',
    instead: 'turnlilt-core owns durable state, including window placement (docs/lld.md). Read and write it through Core.',
    applies: inAnApp,
    plantPath: plantInAnApp('store'),
    patterns: [
      importOf('SQLite3', 'SQLite', 'CSQLite', 'GRDB', 'FMDB', 'CoreData', 'SwiftData', 'RealmSwift'),
      [/\b(?:sqlite3_\w+|libsqlite3_sys)/g, 'sqlite3_open(path, &db)', 'use libsqlite3_sys as ffi;'],
      [/\b(?:rusqlite|sqlx|diesel|sled|redb|heed|rocksdb|objc2_core_data)::/g, 'let c = rusqlite::Connection::open(p);', 'use sqlx::Pool;',
        'use diesel::prelude::*;', 'sled::open(p)', 'redb::Database::create(p)', 'heed::EnvOpenOptions::new()', 'rocksdb::DB::open_default(p)',
        'use objc2_core_data::NSManagedObject;'],
      [/\b(?:(?:NS)?UserDefaults\b|CFPreferences\w+)/g, 'UserDefaults.standard', 'NSUserDefaults()', 'CFPreferencesSetAppValue(k, v, app)',
        'NSUserDefaults::standardUserDefaults()'],
      [/@(?:AppStorage|SceneStorage)\b/g, '@AppStorage("key") var value = false', '@SceneStorage("key") var value = false'],
      [/\bNSUbiquitousKeyValueStore\b/g, 'NSUbiquitousKeyValueStore.default'],
      [/\bNS(?:Persistent(?:Container|Store)|ManagedObject)\w*/g, 'NSPersistentContainer(name: "x")', 'NSPersistentStoreCoordinator()',
        'NSManagedObjectContext()'],
      // AppKit writes these to UserDefaults.
      [/\b(?:set(?:Frame)?AutosaveName|(?:frameA|a)utosaveName)\b/g, 'window.setFrameAutosaveName("panel")', 'window.frameAutosaveName',
        'item.autosaveName = "status"',
        'window.setFrameAutosaveName(&name);', 'item.setAutosaveName(Some(&name));'],
    ],
    clean: ['let saved = core.state().preferences.clone();\n'],
  }),
  {
    name: 'no-tracked-artifact',
    instead: 'Untrack it with git rm --cached, keep it in the ignored .evidence/ directory and record its SHA-256 and sanitized result.',
    plants: [
      '.evidence/run/manifest.json', 'apps/macos/.evidence/notes.txt',
      ...['wav', 'mp3', 'm4a', 'aac', 'flac', 'caf', 'aif', 'aiff', 'ogg', 'opus', 'pcm', 'db', 'db-wal', 'sqlite', 'sqlite3',
        'sqlite-shm', 'sqlite3-journal', 'png', 'jpg', 'JPEG', 'heic', 'gif', 'webp', 'tif', 'tiff', 'bmp', 'mov', 'mp4', 'log',
        'db3', 'm4v', 'webm', 'mkv', 'xcresult/Info.plist',
      ].map((ext) => `artifacts/plant.${ext}`),
      'docs/design/plant.png',
    ].map((file) => ({ path: file, text: 'x\n', line: 1 })),
    clean: [{ path: 'docs/design/design-system/assets/plant.png', text: 'x\n' }, { path: 'artifacts/plant.svg', text: '<svg/>\n' }],
    *find(file) {
      if (file.path.split('/').includes('.evidence')) yield { line: 1, what: 'evidence file is tracked' };
      else if (ARTIFACT.test(file.path) && !DESIGN_COPY.test(file.path)) yield { line: 1, what: 'recording, database, image or log is tracked' };
    },
  },
  patternRule({
    name: 'no-home-path',
    instead: 'Use a path relative to the repository root, $HOME, mktemp or a placeholder such as <home>.',
    privateValue: 'a path from one machine',
    privatePaths: [`samples${samplePath('Users', 'someone', 'notes.txt')}`, `samples/${['', 'Users', 'someone', 'notes'].join('-')}/x.txt`],
    applies: inAnyFile,
    plantPath: (id) => `samples/home-${id}.txt`,
    patterns: [
      // GitHub's hosted runner account identifies nobody.
      [/\/Users\/(?!runner(?![\w.-]))\w/g, samplePath('Users', 'someone', 'notes'), `file://${samplePath('Users', 'someone')}`, samplePath('Users', 'runner-two')],
      [/(?<![\w.])\/home\/(?!runner(?![\w.-]))\w/g, samplePath('home', 'someone', 'notes'), samplePath('home', 'runner2')],
      [/[A-Za-z]:\\{1,2}Users\\{1,2}\w/g, ['C:', 'Users', 'someone'].join('\\'), ['C:', 'Users', 'someone'].join('\\\\')],
      [/\/var\/folders\/\w/g, samplePath('private', 'var', 'folders', 'someone', 'T')],
      [/\/Volumes\/\w/g, samplePath('Volumes', 'someone', 'x')],
      // Tools that name a directory after a path replace its slashes with dashes.
      [/(?<!\w)-Users-(?!runner(?!\w))\w/g, ['', 'Users', 'someone', 'x'].join('-'), `projects/${['', 'Users', 'runner2'].join('-')}`],
    ],
    clean: ['/Users/<name>/x /Volumes/<name>/x All-Users-Guide $HOME/x ~/Library/x https://site.example/home/page /Users/runner/work `/home/runner`\n'],
  }),
  patternRule({
    name: 'no-private-email',
    instead: 'Use a GitHub noreply address, or example.com for sample data.',
    privateValue: 'an email address',
    privatePaths: [`samples/${sampleEmail('someone', 'corp.com')}.md`],
    applies: inAnyFile,
    plantPath: (id) => `samples/email-${id}.txt`,
    patterns: [
      [/[\w.%+-]+@(?:[A-Za-z0-9-]+\.)+[A-Za-z]{2,}/g, sampleEmail('someone', 'mail.com'), sampleEmail('someone', 'example.company.com')],
    ],
    // Reserved example domains, GitHub noreply and SSH addresses, and image scale names such as icon@2x.png.
    allow: (m) => /@(?:[\w-]+\.)*(?:example(?:\.(?:com|net|org))?|test|invalid)$/i.test(m)
      || /@users\.noreply\.github\.com$|^(?:git|noreply)@github\.com$|@\dx\.\w+$/i.test(m),
    clean: ['a@example.com b@acme.example 1+c@users.noreply.github.com noreply@github.com git@github.com:o/r icon@2x.png uses: a/b@v7.0.1\n'],
  }),
  patternRule({
    name: 'no-signing-identity',
    instead: 'Name only the certificate type, such as Apple Development, and pass the identity at run time in TURNLILT_SIGN_IDENTITY. '
      + 'If this is another ten-character code, lengthen it or use lower case.',
    privateValue: 'a certificate name, team ID or certificate hash',
    privatePaths: [`samples/${SAMPLE_TEAM}.txt`],
    applies: inAnyFile,
    plantPath: (id) => `samples/signing-${id}.txt`,
    patterns: [
      [/\b(?:Developer ID (?:Application|Installer)|Apple (?:Development|Distribution)|(?:Mac|iPhone) (?:Developer|Distribution)|3rd Party Mac Developer (?:Application|Installer)): ?[\p{L}\p{N}]/gu,
        ...['Developer ID Application', 'Apple Development', 'Apple Distribution', 'Mac Developer', '3rd Party Mac Developer Installer']
          .map((type) => [type, 'Some Person'].join(': '))],
      // A team ID is ten capitals and digits. One made only of letters needs a label to be recognized.
      [/\b(?!SHA256SUMS\b)(?=[A-Z]*\d)(?=\d*[A-Z])[A-Z0-9]{10}\b/g, SAMPLE_TEAM, `${SAMPLE_TEAM}.com.example.app`],
      [/\b(?:TeamIdentifier|DEVELOPMENT_TEAM|[Tt]eam ?ID|subject\.OU\])["'`\s:=]+[A-Z0-9]{10}\b/g,
        ...['TeamIdentifier=', 'DEVELOPMENT_TEAM = ', 'Team ID: ', 'teamID: "', 'certificate leaf[subject.OU] = '].map((label) => label + 'ABCDEFGHIJ')],
      // `security` prints certificate hashes in capitals. Git prints commits in lower case.
      [/\b(?=\d*[A-F])[0-9A-F]{40}\b/g, SAMPLE_SHA1],
      [/\b(?:[0-9A-Fa-f]{2}:){19}[0-9A-Fa-f]{2}\b/g, SAMPLE_SHA1.match(/../g).join(':')],
      [/(?:SIGN_IDENTITY|--sign)["'\s=:]+[0-9A-Fa-f]{40}\b/g, `TURNLILT_SIGN_IDENTITY=${SAMPLE_SHA1.toLowerCase()}`,
        `codesign --sign "${SAMPLE_SHA1.toLowerCase()}"`],
    ],
    clean: [`Apple Development signing\ngrep "Apple Development: "\nSHA256SUMS\ncommit ${SAMPLE_SHA1.toLowerCase()}\nTeamIdentifier=not set\n`],
  }),
  {
    name: 'workflow-scalar',
    instead: 'Put the command below "run: |", or quote the value. GitHub runs no job of a workflow that does not parse.',
    plants: [
      ['        run: cargo test --lib audio::', 2], ['        run: echo "a: b" now', 2], ['      - run: echo a: b', 2], ['        name: Test: all', 2],
      ['        run: |\n          echo "a: b"\n        shell: a: b', 4],
    ].map(([text, line], i) => ({ path: `.github/workflows/plant-${i}.yml`, text: `steps:\n${text}\n`, line })),
    clean: [{
      path: '.github/workflows/clean.yml',
      text: ['steps:', '  - name: "Test: all"', '    run: |', '      cargo test audio::', '', '      echo a: b', '    env: { A: b }', '    # run: a: b',
        '  - run: cargo test audio::ring', '    uses: a/b@c # v1: note', ''].join('\n'),
    }],
    /** A plain scalar may not hold ": " or end in ":". Text checks find that, but not every YAML error. */
    *find(file) {
      if (!/^\.github\/workflows\/.*\.ya?ml$/.test(file.path)) return;
      let block = null; // The indentation of a key whose block scalar goes on.
      for (const [i, line] of file.text.split('\n').entries()) {
        const indent = line.search(/\S/);
        if (indent < 0 || (block !== null && indent > block)) continue;
        block = null;
        const entry = /^(\s*(?:- )*)[\w-]+:[ \t]+(\S.*)$/.exec(line);
        if (!entry) continue;
        const value = entry[2].replace(/(?:^|\s)#.*$/, '').trimEnd();
        if (/^[|>][-+\d]*$/.test(value)) block = entry[1].length;
        else if (!/^["'[{&*!]/.test(value) && /:(?:\s|$)/.test(value)) yield { line: i + 1, what: 'value with a colon that YAML reads as a key' };
      }
    },
  },
  {
    name: 'rust-comment',
    instead: 'Say it with a type, a name or a test. Allowed: // SAFETY: before unsafe code, # Safety on an unsafe function, '
      + '/// and //! on what is pub, up to three lines that start "// Forced by <system or library>: " or hold an https link, '
      + 'and a license header above all code. None may say TODO, FIXME, XXX or HACK.',
    plants: commentPlants(),
    clean: commentClean(),
    *find(file, repo) {
      if (file.path === OLD_COMMENTS) {
        for (const name of Object.keys(readOldComments(repo))) {
          if (repo.files.has(name)) continue;
          yield { line: lineAt(file.text, file.text.indexOf(JSON.stringify(name))), what: `${name} is not a tracked file any more`, instead: `Run ${UPDATE_COMMENTS}.` };
        }
      }
      if (!file.path.endsWith('.rs')) return;
      const { added, gone } = compareComments(file, repo, readOldComments(repo)[file.path] ?? []);
      for (const comment of added) yield { line: comment.line, what: 'new or changed comment' };
      if (gone) yield { line: 1, what: `${gone} old comment lines of this file are gone, so its count must go down`, instead: `Run ${UPDATE_COMMENTS}.` };
    },
  },
  {
    name: 'markdown-link',
    instead: 'Link a tracked file by its path relative to this document, and copy the #anchor GitHub gives the heading.',
    plants: [
      // Broken links on a line, or in a file, that also holds a private value.
      { path: 'docs/private-0.md', text: `# Heading\n[a](${samplePath('Users', 'someone', 'notes.md')})\n`, line: 2, also: 'no-home-path' },
      { path: 'docs/private-1.md', text: `# Heading\n[a](${sampleEmail('someone', 'corp.com')})\n`, line: 2, also: 'no-private-email' },
      { path: 'docs/private-2.md', text: `# Heading\n[a](clean.md#${SAMPLE_TEAM})\n`, line: 2, also: 'no-signing-identity' },
      { path: `docs/${sampleEmail('someone', 'corp.com')}.md`, text: '# Heading\n[a](missing.md)\n', line: 2, also: 'no-private-email' },
      ...['[a](missing.md)', '[a](missing.md "title")', '[a](<missing file.md>)', '![a](missing.svg)', '[ref]: missing.md', '<a href="missing.md">a</a>',
        '[a](/missing.md)', '[a](../../outside.md)', '[a](Clean.md)', '[a](#missing)', '[a](clean.md#missing)', '[a](clean.md#repeated-2)',
        '[a](clean.md#in-a-fence)', '[a](../plant.txt#L9)', '[a](../plant.txt#heading)', '[a](%zz.md)', '[a]()',
      ].map((link, i) => ({ path: `docs/link-${i}.md`, text: `# Heading\n${link}\n`, line: 2 })),
    ],
    clean: [
      { path: 'plant.txt', text: 'one\ntwo\n' },
      {
        path: 'docs/clean.md',
        text: ['---', '# yaml: comment', '---', '# Repeated', '## Repeated', '## A · `code_x` & **bold** [link](clean.md)', '## `Core<T>` _kept_ snake_case ##',
          '<a id="Custom"></a>', '```md', '# In a fence', '[a](missing.md)', '```', '`[a](missing.md)` and ``[a](` missing.md)``',
          '[a](#repeated) [a](#repeated-1) [a](#a--code_x--bold-link) [a](#coret-kept-snake_case) [a](#Custom)',
          '[a](../plant.txt#L1-L2) [a](../docs/) [a](/plant.txt) [a](https://example.com/x.md#y) [a](mailto:a@example.com)', ''].join('\n'),
      },
    ],
    *find(file, repo) {
      if (!isMarkdown(file.path)) return;
      const text = maskFences(file.text).replace(CODE_SPAN, blank);
      for (const re of LINK_FORMS) {
        for (const m of text.matchAll(re)) {
          const problem = linkProblem(file.path, m[1].replace(/^<(.*)>$/, '$1'), repo);
          if (problem) yield { line: lineAt(text, m.index), what: problem };
        }
      }
    },
  },
];

// --- Rust comments --------------------------------------------------------------------------

function commentPlants() {
  const refused = [
    ['// a plain comment\nfn a() {}', 2],
    ['fn a() {} // trailing', 2],
    ['pub fn a() {} // SAFETY: unsafe trailing', 2],
    ['/* block */\npub fn a() {}', 2],
    ['/** block doc */\npub fn a() {}', 2],
    ['fn a() { /* outer /* nested */ still */ }', 2],
    ['/// private\nfn a() {}', 2],
    ['/// crate only\npub(crate) fn a() {}', 2],
    ['/// parent only\n#[derive(Debug)]\npub(super) struct A;', 2],
    ['pub struct A {\n    /// private field\n    b: u8,\n}', 3],
    ['enum A {\n    /// private variant\n    B,\n}', 3],
    ['pub trait A {\n    fn b() {\n        /// in a body\n        let c = 1;\n    }\n}', 4],
    ['pub struct A;\nimpl A {\n    /// private method\n    fn b(&self) {}\n}', 4],
    ['//! root of a program\nfn main() {}', 2],
    ['mod a {\n    //! private module\n}', 3],
    ['#[doc = "private"]\nfn a() {}', 2],
    ['#[cfg_attr(test, doc = "private")]\nfn a() {}', 2],
    ['// SAFETY: nothing unsafe follows\nlet a = 1;\nunsafe { b() };', 2],
    ['/// # Safety\nfn a() {}', 2],
    ['// SAFETY: only a later function is unsafe.\nfn a() { b() }\nfn c() { unsafe { d() } }', 2],
    ['// SAFETY: only the next statement is unsafe.\nf([0; 4]);\nunsafe { g() };', 2],
    ['// Copyright after code\nfn a() {}', 2],
    ['// SPDX-License-Identifier: MIT', 2],
    ['// TODO: https://example.com/a\nfn a() {}', 2],
    ['// Forced by macOS: FIXME\nfn a() {}', 2],
    ['/// XXX\npub fn a() {}', 2],
    ['// SAFETY: HACK\nunsafe { a() };', 2],
    ['// Forced by : nobody\nfn a() {}', 2],
    ['// forced by habit\nfn a() {}', 2],
    ['// see http://example.com/a\nfn a() {}', 2],
    ["fn a<'b>(c: &'b str) { let d = ['\"', '\\'', b'\"']; } // after quotes", 2],
    ['let a = r#"one " two"#; // after a raw string', 2],
    ['let a = "https://example.com \\" //"; // after a string', 2],
  ];
  const listed = `{\n  "core/comments/swapped.rs": ${JSON.stringify([commentHash('// old')])},\n`
    + `  "core/comments/removed.rs": ${JSON.stringify([commentHash('// old')])},\n`
    + `  "core/comments/kept.rs": ${JSON.stringify([commentHash('// old')])},\n`
    + `  "core/comments/missing.rs": ${JSON.stringify([commentHash('// old')])}\n}\n`;
  return [
    ...refused.map(([text, line], i) => ({ path: `core/comments/plant-${i}.rs`, text: `first();\n${text}\n`, line })),
    // An old comment that changed is a new one and one that is gone.
    { path: 'core/comments/swapped.rs', text: 'first();\n// new\n', line: 2 },
    { path: 'core/comments/swapped.rs', line: 1 },
    { path: 'core/comments/removed.rs', text: 'fn a() {}\n', line: 1 },
    // Four lines are too long for the short forms, so each is refused.
    { path: 'core/comments/long.rs', text: '// Forced by macOS: one\n// two\n// three\n// four\nfn a() {}\n', line: 1 },
    ...[2, 3, 4].map((line) => ({ path: 'core/comments/long.rs', line })),
    // A link in a refused comment is still a network address.
    { path: 'apps/turnlilt/src/comment-link.rs', text: 'fn a() {} // https://example.com/a\n', line: 1, both: 'no-network-api' },
    { path: OLD_COMMENTS, text: listed, line: 5 },
  ];
}

function commentClean() {
  const allowed = [
    '// SAFETY: one.\n// Two.\nlet a =\n    unsafe { b() };',
    '/// SAFETY: one.\nunsafe impl Sync for A {}',
    '/// # Safety\n/// One.\nunsafe fn a() {}',
    '// SAFETY: zero is valid.\nlet a: [u8; 4] = unsafe { std::mem::zeroed() };',
    '// SAFETY: one.\nf([0; 4], unsafe { g() });',
    '// SAFETY: one.\nlet a = if b { [0; 4] } else { unsafe { c() } };',
    '// SPDX-License-Identifier: MIT\n// Copyright 2026 Example\nfn a() {}',
    '// Forced by macOS: a menu keeps its width.\n// Measure it first.\nfn a() {}',
    '// The limit: https://example.com/limit\nfn a() {}',
    '/// Public.\n#[derive(Debug)]\n// Forced by serde: order matters.\npub struct A {\n    /// Field.\n    pub b: u8,\n}',
    'pub enum A {\n    /// Variant.\n    B {\n        /// Its field.\n        c: u8,\n    },\n}',
    'pub trait A {\n    /// Method.\n    fn b(&self);\n}',
    'pub mod a {\n    //! Public module.\n}',
    '/// Exported.\n#[macro_export]\nmacro_rules! a { () => {} }',
    '#[doc(hidden)]\nfn a() {}',
    'const A: [&str; 4] = ["//", "/* \\" //", r"\\", r##"# "# //"##];\nconst B: &[u8] = b"//";\nconst C: &CStr = cr"//";\nfn d<\'e>(f: &\'e str) -> char { \'/\' }',
  ];
  return [
    ...allowed.map((text, i) => ({ path: `core/comments/clean-${i}.rs`, text: `${text}\n` })),
    // Every allowed comment may hold an https link in the app too.
    {
      path: 'apps/turnlilt/src/platform/comment-clean.rs',
      text: '// AppKit sets this order: https://example.com/order\nfn a() {}\n// Forced by macOS: see https://example.com/a\nfn b() {}\n'
        + '// SAFETY: see https://example.com/b\nunsafe { c() };\n/// See https://example.com/c\npub fn d() {}\n',
    },
    { path: 'core/comments/kept.rs', text: 'fn a() {\n        // old\n}\n' },
    { path: 'core/comments/src/lib.rs', text: '//! A library.\npub mod open;\nmod closed;\n' },
    { path: 'core/comments/src/open.rs', text: '//! A public module.\n' },
  ];
}

// --- Markdown -------------------------------------------------------------------------------

const isMarkdown = (file) => /\.(?:md|markdown)$/i.test(file);
const blank = (s) => s.replace(/[^\n]/g, ' ');
// A code span ends at an equally long run of backticks and never crosses a blank line.
const CODE_SPAN = /(?<![\\`])(`+)(?!`)((?:(?!\n[ \t]*\n)[\s\S])*?[^`])\1(?!`)/g;
const DESTINATION = String.raw`(<[^>\n]*>|(?:[^\s()\\]|\\.|\([^\s()]*\))*)`;
const LINK_FORMS = [
  new RegExp(String.raw`\]\(\s*${DESTINATION}(?:\s+(?:"[^"]*"|'[^']*'|\([^)]*\)))?\s*\)`, 'g'), // [text](target "title")
  /^ {0,3}\[(?!\^)[^\]\n]+\]:[ \t]*(<[^>\n]*>|\S+)/gm, // [label]: target
  /<(?:a|img)\b[^>]*?\s(?:href|src)\s*=\s*["']([^"']*)["']/gi,
];

/** Blanks front matter and fenced code, keeping offsets and line numbers. */
function maskFences(text) {
  let fence = null;
  return text
    .replace(/^---\r?\n[\s\S]*?\n---[ \t]*(?=\r?\n|$)/, blank)
    .split('\n')
    .map((line) => {
      if (fence) {
        const close = /^[\s>]*(`{3,}|~{3,})\s*$/.exec(line);
        if (close && close[1][0] === fence[0] && close[1].length >= fence.length) fence = null;
        return blank(line);
      }
      const open = /^(?:\s|>|[-*+]\s|\d+[.)]\s)*(`{3,}(?=[^`]*$)|~{3,})/.exec(line);
      if (!open) return line;
      fence = open[1];
      return blank(line);
    })
    .join('\n');
}

/** GitHub's anchor for a heading: rendered text, lower case, punctuation removed, spaces to hyphens. */
function slug(heading) {
  const code = [];
  return heading
    .replace(CODE_SPAN, (_, ticks, content) => `\uE000${code.push(content) - 1}\uE001`)
    .replace(/!\[[^\]]*\]\([^)]*\)|<[^>]+>|&\w+;/g, '')
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/(?<![\p{L}\p{N}_])_+([^_]+)_+(?![\p{L}\p{N}_])/gu, '$1')
    .replace(/\uE000(\d+)\uE001/g, (_, i) => code[i])
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{Nd}\p{Pc}\- ]/gu, '')
    .replaceAll(' ', '-');
}

/** Anchors of # headings and explicit HTML ids. Underlined headings are not used here, so links to them fail. */
function anchorsOf(text) {
  const visible = maskFences(text);
  const anchors = new Set([...visible.replace(CODE_SPAN, blank).matchAll(/<\w+\b[^>]*?\s(?:id|name)\s*=\s*["']([^"']+)["']/g)].map((m) => m[1]));
  const seen = new Map();
  for (const [, heading] of visible.matchAll(/^ {0,3}(?:> ?)*#{1,6}[ \t]+(.+?)(?:[ \t]+#+)?[ \t\r]*$/gm)) {
    const base = slug(heading);
    const count = seen.get(base) ?? 0;
    seen.set(base, count + 1);
    anchors.add(count ? `${base}-${count}` : base);
  }
  return anchors;
}

/** Says what is wrong with a link, without its target: the line is enough to find it. */
function linkProblem(from, raw, repo) {
  if (raw === '') return 'link has no target';
  if (/^(?:[a-z][a-z\d+.-]*:|\/\/)/i.test(raw)) return null; // another site
  let target, anchor;
  try {
    const [, file, fragment] = /^([^?#]*)(?:\?[^#]*)?(?:#(.*))?$/s.exec(raw.replace(/\\([!-/:-@[-`{-~])/g, '$1'));
    target = decodeURIComponent(file);
    anchor = decodeURIComponent(fragment ?? '');
  } catch {
    return 'link is not a valid URL';
  }
  const base = target.startsWith('/') ? '.' : path.posix.dirname(from);
  const file = target === '' ? from : path.posix.join(base, target).replace(/(?<=.)\/$/, '');
  if (file === '..' || file.startsWith('../')) return 'link leaves the repository';
  if (repo.dirs.has(file)) return anchor ? 'link has an anchor on a directory' : null;
  const linked = repo.files.get(file);
  if (!linked) return 'link does not name a tracked file';
  if (!anchor) return null;
  const lines = /^L(\d+)(?:C\d+)?(?:-L(\d+)(?:C\d+)?)?$/.exec(anchor);
  if (lines && !isMarkdown(file)) {
    const last = Number(lines[2] ?? lines[1]);
    return last >= 1 && last <= linked.text.replace(/\n$/, '').split('\n').length ? null : 'link points past the end of the file';
  }
  linked.anchors ??= isMarkdown(file) ? anchorsOf(linked.text) : new Set();
  return linked.anchors.has(anchor) ? null : 'link anchor matches no heading';
}

// --- Output ---------------------------------------------------------------------------------

/** Whether text holds a private value. */
const isPrivate = (text) => RULES.some((rule) => rule.privateValue && rule.matches(text));

/** The only function that prints. */
function say(line) {
  console.log(isPrivate(line) ? 'A message was withheld because it contains a private value.' : line);
}

/** A tracked path, or its position in `git ls-files` when the path itself is private. */
const shownPath = (file) => (isPrivate(`/${file.path}`) ? `<private path, entry ${file.entry} of git ls-files>` : file.path);

/** Formats a violation. A detail is withheld when it, or the line it is about, holds a private value. */
function describe({ rule, file, line, what, instead = rule.instead }) {
  let detail = what;
  if (rule.privateValue) detail = `found ${rule.privateValue} (not printed)`;
  else if (isPrivate(what) || isPrivate(file.text.split('\n')[line - 1] ?? '')) detail = 'details withheld because this line holds a private value';
  return `${shownPath(file)}:${line}: ${rule.name}: ${detail}. Instead: ${instead}`;
}

// --- Running --------------------------------------------------------------------------------

/** Runs git in `root` only. A hook's GIT_DIR or GIT_INDEX_FILE would otherwise redirect it. */
function git(root, ...args) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));
  return execFileSync('git', args, { cwd: root, env, encoding: 'utf8', maxBuffer: 64 << 20, stdio: ['ignore', 'pipe', 'inherit'] });
}

function readRepository(root) {
  const files = new Map();
  const dirs = new Set(['.']);
  for (const entry of git(root, 'ls-files', '--stage', '-z').split('\0').filter(Boolean)) {
    const [, mode, name] = /^(\d+) \S+ \d\t(.+)$/s.exec(entry);
    const full = path.join(root, name);
    const file = { path: name, entry: files.size + 1, text: '' };
    // A symlink is checked as its target text, which could be a home path.
    try {
      file.text = mode === '120000' ? fs.readlinkSync(full) : fs.readFileSync(full, 'utf8');
    } catch (err) {
      throw new Error(`${shownPath(file)}: cannot read this tracked file (${err.code}). Restore it or commit its removal.`);
    }
    files.set(name, file);
    for (let dir = path.posix.dirname(name); !dirs.has(dir); dir = path.posix.dirname(dir)) dirs.add(dir);
  }
  if (files.size === 0) throw new Error('git ls-files listed nothing');
  return { files, dirs };
}

function check(root) {
  const repo = readRepository(root);
  const violations = [];
  for (const rule of RULES) {
    for (const file of repo.files.values()) {
      for (const found of rule.find(file, repo)) violations.push({ rule, file, ...found });
    }
  }
  return { files: repo.files.size, violations };
}

/**
 * Every sample must be found by its own pattern, on its own line. No clean file may be reported,
 * and no private sample may appear in the output, even from a rule that returns it.
 */
function selfTest() {
  const problems = [];
  for (const rule of RULES) {
    if (!rule.plants?.length) problems.push(`${rule.name} has no planted violation`);
    for (const pattern of rule.unplanted ?? []) problems.push(`${rule.name} has no planted violation for ${pattern}`);
  }
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'turnlilt-rules-'));
  try {
    const written = new Set();
    // A plant without text expects a second line of another plant's file.
    for (const { path: name, text } of RULES.flatMap((rule) => [...(rule.plants ?? []), ...(rule.clean ?? [])])) {
      if (text === undefined) continue;
      if (written.has(name)) problems.push(`two self-test files are named ${name}`);
      written.add(name);
      fs.mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
      fs.writeFileSync(path.join(root, name), text);
    }
    git(root, 'init', '--quiet');
    git(root, '-c', 'core.autocrlf=false', 'add', '--force', '--all');
    const { violations } = check(root);
    const leaks = (v) => PRIVATE_MARKERS.some((marker) => describe(v).toLowerCase().includes(marker.toLowerCase()));
    for (const v of violations) {
      if (leaks(v)) problems.push(`${v.rule.name} printed a private value`);
      if (!v.rule.privateValue || v.by === 'path') continue;
      const line = v.file.text.split('\n')[v.line - 1];
      if (!PRIVATE_MARKERS.some((marker) => line.toLowerCase().includes(marker.toLowerCase()))) problems.push(`${v.rule.name} has a sample without a private marker`);
      const careless = { name: 'careless-rule', instead: 'x' };
      if (leaks({ rule: careless, file: v.file, line: v.line, what: line.replace(/\W+/g, ' ') }) || leaks({ rule: careless, file: v.file, line: 1, what: line })) {
        problems.push(`a rule can print a private value that ${v.rule.name} finds with ${v.by}`);
      }
    }
    for (const rule of RULES) {
      const found = violations.filter((v) => v.rule === rule);
      const plants = rule.plants ?? [];
      for (const p of plants) {
        if (!found.some((v) => v.file.path === p.path && v.line === p.line && v.by === p.by)) {
          problems.push(`${rule.name} missed planted case ${plants.indexOf(p) + 1}: ${p.by ?? p.text?.split('\n')[p.line - 1] ?? p.path}`);
        }
      }
      for (const p of plants.filter((plant) => plant.both)) {
        if (!violations.some((v) => v.rule.name === p.both && v.file.path === p.path && v.line === p.line)) problems.push(`${p.both} missed ${p.path}`);
      }
      for (const v of found) {
        const planted = plants.some((p) => p.path === v.file.path && p.line === v.line)
          || RULES.some((other) => other.plants?.some((p) => p.path === v.file.path && (p.also === rule.name || p.both === rule.name)));
        if (!planted) problems.push(`wrongly reported ${describe(v)}`);
      }
      say(`     ${rule.name}: planted=${plants.length}`);
    }
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
  return problems;
}

/** Drops the old comments that are gone. It never adds one, so a new comment stops it. */
function updateComments(root) {
  const repo = readRepository(root);
  const listed = readOldComments(repo);
  const next = {};
  const problems = [];
  let dropped = Object.entries(listed).reduce((sum, [, hashes]) => sum + hashes.length, 0);
  for (const file of repo.files.values()) {
    if (!file.path.endsWith('.rs')) continue;
    const { added, kept } = compareComments(file, repo, listed[file.path] ?? []);
    problems.push(...added.map((comment) => `${shownPath(file)}:${comment.line}: new or changed comment`));
    if (kept.length) next[file.path] = kept;
    dropped -= kept.length;
  }
  if (problems.length) return { problems };
  fs.writeFileSync(path.join(root, OLD_COMMENTS), `${JSON.stringify(next, null, 1)}\n`);
  return { problems, dropped };
}

function main(args) {
  if (args.length > 1 || (args[0] && !['--self-test', '--update-comments'].includes(args[0]))) {
    console.error('usage: check-repository-rules.mjs [--self-test | --update-comments]');
    process.exit(2);
  }
  try {
    if (args[0] === '--self-test') {
      const problems = selfTest();
      for (const p of problems) say(`FAIL ${p}`);
      if (problems.length) process.exit(1);
      say(`Repository rules self-test passed: ${RULES.length} rules.`);
    } else if (args[0] === '--update-comments') {
      const { problems, dropped } = updateComments(ROOT);
      for (const p of problems) say(p);
      if (problems.length) {
        say(`${OLD_COMMENTS} is unchanged: the count cannot go up and no file can be added. Remove these comments first.`);
        process.exit(1);
      }
      say(`Dropped ${dropped} comment lines from ${OLD_COMMENTS}.`);
    } else {
      const { files, violations } = check(ROOT);
      for (const v of violations) say(describe(v));
      if (violations.length) {
        say(`Repository rules failed: ${violations.length} violations.`);
        process.exit(1);
      }
      say(`Repository rules passed: ${RULES.length} rules, ${files} files.`);
    }
  } catch (err) {
    // An uncaught error would print a stack with machine paths.
    say(`Repository rules stopped: ${err.message}`);
    process.exit(1);
  }
}

main(process.argv.slice(2));
