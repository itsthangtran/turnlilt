// The journeys: what a user does, and what must be true afterwards. Each check has a stable ID,
// and the first failed check ends its journey. `t` is the Journey object from verify.mjs.

const SETTINGS = 'Settings…';
const QUIT = 'Quit Turnlilt';
const STOP = 'Stop Meeting';
const HIDE = 'Hide Captions';
const SHOW = 'Show Captions';
const SAMPLE_HEADER = 'Sample Data, Not Recording';
const SAMPLE = 'Sample Data';
const START = 'Start Meeting';
const [SETTINGS_WINDOW, NOTE_WINDOW, LIBRARY_WINDOW] = ['Turnlilt Settings', 'Meeting Note', 'Turnlilt'];
const NOTE = 'Open Note';
const LIBRARY = 'Open Turnlilt';
// The title of the sample meeting.
const MEETING = 'Weekly Sync';
const DELETE = 'Delete Meeting…';
const DISMISS = 'Dismiss';
const SWITCH_NOW = 'Switch Without Asking';
const RECORDING = /^Recording · (?:under 1|\d+) min$/;
const SAVED = /^Saved · (?:under 1|\d+) min$/;
const KEPT_AUDIO = 'Audio of an earlier recording is still on this Mac without its meeting · under 1 MB.';
const HIDDEN_FOR_SHARING = 'Captions are hidden while your screen is shared or recorded.';
const NO_PROJECT = 'No Project';
const LOADING = 'Getting the transcript ready…';
const IDLE_MENU = [START, NO_PROJECT, LIBRARY, SETTINGS, QUIT];
const NO_TRANSCRIPT = 'There is no transcript right now. Recording continues. What is said now won’t be kept, because Keep Audio is off.';
const WORDS_MISSING = /^Saved · (?:under 1|\d+) min\. Some words are missing\. The audio wasn’t kept\.$/;
// What sample_speech.rs says first, and who says it. The second sentence is whole after six seconds.
const TALK = [
  { source: 'system', text: 'Good morning. Shall we start with the budget?' },
  { source: 'mic', text: 'Yes. Nguyễn Thị Phương Thảo sent the numbers yesterday.' },
];
const DEFAULT_MODIFIERS = '⌃⇧⌘  Control-Shift-Command';
const conflict = (letter) => `⌃⇧⌘${letter} is used by macOS or another app. Choose another shortcut in Settings.`;
const LOOKS = [['light', ['-NSRequiresAquaSystemAppearance', 'YES']], ['dark', ['-AppleInterfaceStyle', 'Dark']]];

// What the call says in sample_translation.rs, and its translation. Written out here so that a
// missing or mixed up line is noticed.
const CAPTIONS = [
  [TALK[0].text, 'Chào buổi sáng. Chúng ta bắt đầu với ngân sách nhé?'],
  ['The travel line is still too high so I would like to move part of it into the offsite.',
    'Khoản đi lại vẫn còn quá cao, nên tôi muốn chuyển một phần sang buổi offsite.'],
  ['If orders-v2 stays under 250 ms at p95 until Friday, we can expand to 50% but please do not remove the old version before QA signs off, because the rollback has not been tested yet.',
    'Nếu orders-v2 giữ được dưới 250 ms ở p95 đến thứ Sáu, chúng ta có thể mở rộng lên 50%, nhưng xin đừng gỡ phiên bản cũ trước khi QA duyệt, vì việc rollback vẫn chưa được kiểm thử.'],
];
const NO_VIETNAMESE = 'Vietnamese isn’t available. Captions go on in English.';
// The heights of the panel without a caption, with the first line of the call and with the last two.
const [EMPTY, SHORT, LONG] = [50, 116, 300];
// They show once a sentence was said.
const [EARLIER, LATER, BACK] = ['Earlier Sentences', 'Later Sentences', 'Back to now'];

// Makes a save take over two seconds, and longer on a busy Mac, so that the waiting state shows.
const SLOW_WRITE = `CREATE VIEW verify_slow AS WITH RECURSIVE c(n) AS
    (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 20000000) SELECT count(*) AS n FROM c;
  CREATE TRIGGER verify_write BEFORE UPDATE ON preferences BEGIN SELECT n FROM verify_slow; END;`;

// The store refuses every save of a preference until this time, in seconds since 1970. The panel shows
// only while a meeting records. SQLite then has its journal open, so a read-only folder stops no save.
// A Mac too slow for the time fails the journey, because the save then succeeds.
const REFUSED_SECONDS = 45;
const refuseSaves = (until) => `CREATE TRIGGER verify_refuse BEFORE UPDATE ON preferences
  WHEN strftime('%s', 'now') + 0 < ${until} BEGIN SELECT RAISE(ABORT, 'refused'); END;`;

// A store as version 1 of the app left it after seven changes. Its one setting is gone since.
const V1_STORE = `CREATE TABLE preferences (id INTEGER PRIMARY KEY CHECK (id = 1), removed_setting INTEGER NOT NULL,
    revision INTEGER NOT NULL);
  INSERT INTO preferences VALUES (1, 1, 7); PRAGMA user_version = 1;`;
const V1_BACKUP = 'turnlilt.sqlite3.v1-backup';
const OLD_BACKUP = 'turnlilt.sqlite3.v5-backup';

const menu = (title) => ({ do: 'menu', title });
const button = (title) => ({ do: 'button', title });
const focusButton = (title) => ({ do: 'focusButton', title });
const move = (x, y) => ({ do: 'move', x, y });
const key = (title) => ({ do: 'key', title });
const waitFor = (title) => ({ do: 'waitFor', title });
/** Waits for this height of the panel, or for this text in it. A caption comes by itself. */
const waitForHeight = (y) => ({ do: 'waitForHeight', y });
const waitForText = (title) => ({ do: 'waitForText', title });
const waitForButton = (title) => ({ do: 'waitForButton', title });
/** Scrolls up by so many points with the pointer over the panel. */
const scroll = (y) => ({ do: 'scroll', y });
/** Notices everything that changes for this long. */
const watchFor = (y) => ({ do: 'waitForSeconds', y });
const picture = (title) => ({ do: 'capture', title });
const shortcut = (title) => ({ do: 'shortcut', title });
const switchTo = (title) => ({ do: 'switchTo', title });
/** Whether this window is in front and has the keyboard. Nothing helps it there. */
const inFront = (title) => ({ do: 'inFront', title });
const closeSettings = { do: 'closeSettings' };
const callHasKeyboard = { do: 'keyboard' };

/** These act in an ordinary window. A row of a list is found by the title of its meeting. */
const press = (window, title) => ({ do: 'press', window, title });
const pick = (window, title, ...path) => ({ do: 'pick', window, title, path });
const fromRow = (window, title, ...path) => ({ do: 'pickInRow', window, title, path });
/** Chooses in the menu that a button of the panel opens. */
const pickInPanel = (title, item) => ({ do: 'pickInPanel', title, path: [item] });
/** Whether the menu of a row offers this item. */
const offers = (window, title, item) => ({ do: 'offers', window, title, path: [item] });
/** Writes into a field of the Library. */
const write = (title, words) => ({ do: 'write', window: LIBRARY_WINDOW, title, path: [words] });
const pressReturn = { do: 'return' };
const waitForWords = (window, title) => ({ do: 'waitForWords', window, title });
/** Whether these words are on the screen, and not only further down. */
const inView = (window, title) => ({ do: 'inView', window, title });

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const titles = (items) => items.map((item) => item.title);
const enabled = (items, title) => items.find((item) => item.title === title)?.enabled;
/** The titles without the line that goes away once the engine is loaded. */
const steady = (items) => titles(items).filter((title) => title !== LOADING);
/** Everything an idle menu shows besides its actions. */
const notices = (items) => steady(items).filter((title) => ![...IDLE_MENU, NOTE].includes(title));
const segments = (t, profile) => t.query(profile, 'SELECT source, text FROM segments ORDER BY start_ns, id');
const inside = (outer, box) => box.x >= outer.x && box.y >= outer.y
  && box.x + box.width <= outer.x + outer.width && box.y + box.height <= outer.y + outer.height;
const place = ({ x, y }) => ({ x, y });
/** Without the height, which follows the caption. */
const spot = ({ x, y, width }) => ({ x, y, width });

function checkProblem(t, id, seen, message) {
  t.check(`${id}-shown`, same(notices(seen.menu), [message]), `the menu shows "${message}"`);
  t.check(`${id}-not-an-action`, enabled(seen.menu, message) === false, 'the message is not offered as an action');
  t.check(`${id}-readable`, seen.captured.menu.firstLineContrast >= 7, 'the message, which is the first line, has a contrast of at least 7:1');
  t.check(`${id}-disables-action`, enabled(seen.menu, SETTINGS) === false, 'Settings cannot be used');
}

/** What VoiceOver says for the row of this meeting. */
const rowOf = (page, title) => page?.buttons.find((name) => name.startsWith(`${title},`));
/** What VoiceOver says for the search result with these words. */
const hitOf = (page, words) => page?.buttons.find((name) => name.includes(words));

/** The menu while the sample meeting records. `toggle` is Hide or Show. */
const recordingMenu = (items, toggle) => {
  const [header, recording, ...rest] = titles(items);
  return header === SAMPLE_HEADER && RECORDING.test(recording)
    && same(rest, [NO_PROJECT, STOP, 'Switch to Design Review…', toggle, NOTE, SAMPLE, LIBRARY, SETTINGS, QUIT]);
};
/** Nothing records, and a meeting can start. */
const canStart = (items) => titles(items).includes(START) && !titles(items).some((title) => title === STOP || RECORDING.test(title));

function checkUsable(t, id, { menu: items, settled }) {
  t.check(id, settled && same(steady(items), IDLE_MENU) && enabled(items, SETTINGS), 'Start and Settings are usable, and no problem is shown');
}

/** Only the expected windows exist. Counts them too, so a window without a title is not missed. */
function checkWindows(t, { windows, windowTitles }, expected) {
  t.check('expected-windows', windows.length === expected.length && same(windowTitles.toSorted(), expected.toSorted()),
    expected.length ? `the only windows are: ${expected.join(', ')}` : 'no window is open');
}

/** Turnlilt never became the active app in any state that was seen. */
function checkInactive(t, { before, seen }) {
  t.check('never-active', [before, ...seen].every((state) => !state.active), 'Turnlilt never becomes the active app');
}

const hiddenThroughout = ({ samples }) => samples.every(({ state }) => !state.panel);
/** For Hide itself, whose first samples can still have the panel: once it is gone, it stays away. */
const hiddenOnceGone = ({ samples }) => {
  const gone = samples.findIndex(({ state }) => !state.panel);
  return gone >= 0 && hiddenThroughout({ samples: samples.slice(gone) });
};
const shownThroughout = ({ samples }) => samples.every(({ state }) => state.panel);

/** Lets the app create a store, then plants SQL in it while the app is closed. */
async function plantedStore(t, sql) {
  const profile = t.profile('profile');
  await t.quit(t.launch(profile));
  t.plant(profile, sql);
  return profile;
}

const [FIND, COPY, LOOKS_FOR, SWITCH] = ['Find Answer', 'Copy Answer', 'Stop Looking', 'Answers with Claude Code'];
const ANSWER = 'We try twice more, so three times in total. That’s only for timeouts. Any other error isn’t retried.';
const ANSWER_MEANING = 'Mình thử thêm hai lần, tổng cộng ba lần. Chỉ áp dụng khi bị timeout. Lỗi khác thì không thử lại.';
const says = (state, text) => state?.panel?.texts?.includes(text) === true;
const has = (state, name) => state?.panel?.buttons?.includes(name) === true;
/** No state looks for an answer or has one. */
const asksNothing = ({ samples }) => samples.every(({ state }) => !has(state, LOOKS_FOR) && !has(state, COPY));

const [PARCEL_TRACKER, WEBSITE] = ['1', '2'].map((digit) => digit.repeat(32));

/**
 * A profile with two made-up projects. Answers use the first, which has one of the two files that the
 * sample names. The second has none of them.
 */
async function profileWithProjects(t, { isOn = true } = {}) {
  const [parcelTracker, website] = ['parcel-tracker', 'website'].map((name) => t.profile(name));
  t.makeDir(`${parcelTracker}/src`);
  t.writeFile(`${parcelTracker}/src/notify.ts`, 'made up\n');
  t.makeDir(website);
  const project = (id, name, code) => `INSERT INTO projects (id, space_id, name, code)
    SELECT '${id}', id, '${name}', '${code}' FROM spaces;`;
  return plantedStore(t, `${project(PARCEL_TRACKER, 'Parcel tracker', parcelTracker)} ${project(WEBSITE, 'Website', website)}
    UPDATE preferences SET chosen_project = '${PARCEL_TRACKER}', answers_on = ${Number(isOn)};`);
}

/** A profile with one meeting, whose first sentence has its Vietnamese. */
async function storedMeeting(t) {
  const profile = t.profile('profile');
  const app = t.launch(profile, { sample: true });
  await t.act(app, waitForText(CAPTIONS[0][1]), menu(STOP));
  await t.quit(app);
  return profile;
}

/** Makes that meeting much longer than a window. The last line is the only one with its words. */
const LAST_LINE = 'Buổi đánh giá kế tiếp là thứ Năm.';
const LONG_MEETING = `WITH RECURSIVE c(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 120)
  INSERT INTO segments (session_id, id, source, revision, start_frame, end_frame, start_ns, end_ns, text)
  SELECT session_id, 1000 + n, 'system', 1, 480000000 + n * 480000, 480000000 + n * 480000 + 48000, (10000 + n * 10) * 1000000000,
    (10001 + n * 10) * 1000000000, CASE n WHEN 120 THEN '${LAST_LINE}' ELSE 'This is planted line ' || n || '.' END
  FROM c, (SELECT id AS session_id FROM sessions LIMIT 1);`;

/**
 * One change of the shortcut key from H to J. The store file changes when the save commits, so a
 * J seen before that came too early, however far into the save it appeared.
 */
function checkChange(t, prefix, profile, { samples }) {
  const states = samples.map(({ at, state }) => ({ at, ...state.settings }));
  t.check(`${prefix}change-pending`, states.some((state) => state.enabled === false), 'the setting is disabled while it is being saved');
  const changed = states.find((state) => state.key === 'J');
  t.check(`${prefix}old-until-saved`, !changed || changed.at >= t.savedAt(profile), 'the old key shows until the store has the change');
  const last = states.at(-1);
  t.check(`${prefix}new-after-save`, last.enabled && last.key === 'J' && last.modifiers === DEFAULT_MODIFIERS, 'the new shortcut shows and is usable');
}

/** Whether the actions would open the real microphone. Only the sample meeting has made-up sound. */
export const opensMicrophone = (sample, actions) => !sample && actions.some(({ title }) => title === START);

export const JOURNEYS = {
  launch: {
    summary: 'A new profile opens with an idle menu that can start a meeting: no panel, recording, Stop, window or Dock icon.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile);
      const seen = await t.step(app, 'inspect');
      t.check('status-item', seen.statusTitle === 'Turnlilt', 'the menu bar shows Turnlilt');
      t.check('menu-items', same(steady(seen.menu), IDLE_MENU), 'the menu has Start, its project, Open Turnlilt, Settings and Quit, and nothing else');
      checkUsable(t, 'usable', seen);
      t.check('no-dock-icon', seen.dockIcon === false, 'Turnlilt has no Dock icon');
      checkWindows(t, seen, []);
      await t.quit(app);
      t.checkStore('store-default', profile, { revision: 0 });
    },
  },

  'first-placement': {
    summary: 'The sample panel first appears at the top center and saves nothing.',
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      const seen = await t.act(app, picture('panel'));
      const { display, before: { panel } } = seen;
      t.check('panel-shown', Boolean(panel), 'the panel is on the screen');
      t.check('top-center', panel.box.width === 440 && Math.abs(panel.box.x + 220 - (display.x + display.width / 2)) <= 1
        && panel.box.y === display.y + 8, 'the panel is at the top center of the first display to use');
      t.check('menu-items', recordingMenu(seen.before.menu, HIDE), 'the menu says that this is sample data that records, and offers Stop and Hide');
      t.check('no-false-promise', seen.captured.panel.shareable, 'the panel does not claim to be hidden from screen shares');
      checkInactive(t, seen);
      await t.quit(app);
      t.checkStore('nothing-saved', profile, { revision: 0 });
    },
  },

  'panel-grows': {
    summary: 'The panel has the designed height with and without captions, grows downward and stays on the display, in Light and Dark.',
    async run(t) {
      for (const [look, args] of LOOKS) {
        const app = t.launch(t.profile(look), { sample: true, args });
        // No picture without a caption: the microphone sign alone counts as a blank window.
        const seen = await t.act(app, ...[['short', SHORT], ['long', LONG]]
          .flatMap(([name, height]) => [waitForHeight(height), picture(`${look}-${name}`)]), waitForHeight(EMPTY));
        const boxes = seen.seen.map((state) => state.panel.box);
        t.check(`${look}-background`, Object.values(seen.captured).every(({ dark }) => dark === (look === 'dark')), `the panel is ${look}`);
        t.check(`${look}-heights`, [0, 2, 4].every((index) => seen.actions[index].settled) && boxes.every(({ height }) => height <= LONG),
          'every caption gets the height that it needs, with every row of a finished sentence');
        t.check(`${look}-corner-stays`, boxes.every((box) => same(place(box), place(boxes[0])) && inside(seen.display, box)),
          'the top left corner stays, and all of the panel is on the display');
        await t.quit(app);
      }
    },
  },

  'hide-and-show': {
    summary: 'Hide, Show and Stop in the menu work, and Show brings the same panel back.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      const hiding = await t.act(app, menu(HIDE));
      const [hidden] = hiding.after;
      t.check('hidden', !hidden.panel, 'Hide removes the panel');
      t.check('menu-offers-show', recordingMenu(hidden.menu, SHOW), 'the menu offers Show and still offers Stop');
      const seen = await t.act(app, menu(SHOW), menu(STOP), menu(START), menu(HIDE), menu(STOP), menu(START));
      const [shown, stopped, restarted, , stoppedHidden, last] = seen.after;
      t.check('same-panel-back', Boolean(shown.panel) && same(spot(shown.panel.box), spot(hiding.before.panel.box)), 'Show brings the panel back in the same place');
      t.check('stopped', Boolean(stopped.panel) && canStart(stopped.menu), 'Stop ends the meeting, and the panel stays to say how it ended');
      t.check('new-meeting-shows', Boolean(restarted.panel), 'a separate new meeting starts visible');
      t.check('stopped-while-hidden', hiddenOnceGone(seen.actions[3]) && hiddenThroughout(seen.actions[4])
        && canStart(stoppedHidden.menu) && titles(stoppedHidden.menu).some((title) => SAVED.test(title)),
        'Stop works while the panel is hidden, the panel never shows, and the menu says that the meeting is saved');
      t.check('hide-ends-with-meeting', Boolean(last.panel), 'Hide does not carry over to a separate new meeting');
      checkInactive(t, hiding);
      checkInactive(t, seen);
      await t.quit(app);
      t.checkStore('nothing-saved', profile, { revision: 0 });
    },
  },

  'saved-goes-away': {
    summary: 'After Stop the panel stays for a moment and then leaves by itself, and a hidden panel leaves the result to the menu.',
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      const seen = await t.act(app, waitForHeight(SHORT), menu(STOP), { do: 'waitForNoPanel' });
      const [, stopped, gone] = seen.after;
      t.check('says-how-it-ended', Boolean(stopped.panel) && stopped.panel.box.height === 50, 'the panel says in one line how the meeting ended');
      const [{ startedAt: shownAt }, { samples, settled }] = [seen.actions[1], seen.actions[2]];
      t.check('leaves-by-itself', settled && !gone.panel, 'the panel leaves without a click');
      const seconds = (samples.at(-1).at - shownAt) / 1000;
      t.check('time-to-read', seconds >= 9.5 && seconds < 20, 'it leaves after about ten seconds');
      t.check('nothing-left', same(steady(gone.menu), [START, NO_PROJECT, NOTE, SAMPLE, LIBRARY, SETTINGS, QUIT]), 'the menu only offers the note of the ended meeting');
      checkInactive(t, seen);
      await t.quit(app);
      const saved = t.query(profile, 'SELECT count(*) AS sessions FROM sessions');
      t.check('meeting-stored', saved[0]?.sessions === 1, 'the store holds the meeting');
    },
  },

  'no-surprise-reveal': {
    summary: 'A hidden panel stays hidden through captions, sharing, a meeting switch and opening Settings.',
    core: true,
    async run(t) {
      const app = t.launch(t.profile('profile'), { sample: true });
      // The talk of the call goes on all the time, and starts again with the next meeting.
      const seen = await t.act(app, menu(HIDE), menu('Start Sharing'), menu('End Sharing'), menu(SWITCH_NOW), menu(SETTINGS),
        watchFor(8), menu(SHOW));
      t.check('shown-before', Boolean(seen.before.panel), 'the panel shows before Hide');
      t.check('hidden', !seen.after[0].panel, 'the panel is hidden');
      t.check('stays-hidden', seen.actions.slice(1, -1).every(hiddenThroughout), 'no state until Show has the panel on the screen');
      t.check('show-works', Boolean(seen.now.panel), 'Show brings the panel back');
      await t.quit(app);
    },
  },

  'hidden-while-shared': {
    summary: 'The panel leaves when the screen is recorded, stays away, says why in the menu, and comes back afterwards.',
    unlocked: true,
    async run(t) {
      const app = t.launch(t.profile('profile'), { sample: true });
      const shown = await t.act(app, waitForHeight(SHORT), watchFor(5));
      t.check('shown-before', shown.actions[1].samples.every(({ state }) => state.panel), 'the panel stays while nothing captures the screen');
      await t.whileScreenIsRecorded(async () => {
        const seen = await t.act(app, { do: 'waitForNoPanel' }, watchFor(5));
        t.check('leaves', seen.actions[0].settled && !seen.after[0].panel, 'the panel leaves by itself');
        t.check('stays-away', hiddenOnceGone({ samples: seen.actions.flatMap(({ samples }) => samples) }), 'once gone, no state during the recording has the panel on the screen');
        t.check('says-why', titles(seen.now.menu).includes(HIDDEN_FOR_SHARING), `the menu shows "${HIDDEN_FOR_SHARING}"`);
        t.check('can-be-shown', titles(seen.now.menu).includes(SHOW), 'the menu offers Show Captions');
      });
      const after = await t.act(app, watchFor(5));
      t.check('comes-back', Boolean(after.now.panel) && !titles(after.now.menu).includes(HIDDEN_FOR_SHARING), 'the panel comes back after the recording');
      await t.quit(app);
    },
  },

  'display-gone': {
    summary: 'When the chosen display is not connected, the panel is fully visible on another one and the choice is kept.',
    async run(t) {
      const profile = await plantedStore(t, `INSERT INTO panel_bounds VALUES ('not connected', 0.6, 0.9, 0.2, 0.1);
        UPDATE preferences SET preferred_display = 'not connected';`);
      const app = t.launch(profile, { sample: true });
      const seen = await t.act(app, waitForHeight(LONG));
      t.check('visible-elsewhere', [seen.before, ...seen.seen].every((state) => state.panel && inside(seen.display, state.panel.box)),
        'the whole panel is on the connected display');
      await t.quit(app);
      t.check('choice-kept', same(t.query(profile, 'SELECT preferred_display AS chosen, revision, (SELECT count(*) FROM panel_bounds) AS places FROM preferences'),
        [{ chosen: 'not connected', revision: 0, places: 1 }]), 'the stand-in display is not saved');
    },
  },

  'shortcut-restored': {
    summary: 'Turnlilt holds the default or saved shortcut in the system from the start, or none when it is off.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      for (const [state, sql, held] of [
        ['default', null, [true, false]],
        ['saved', "UPDATE preferences SET hide_shortcut = 'control+shift+command+J'", [false, true]],
        ['off', 'UPDATE preferences SET hide_shortcut = NULL', [false, false]],
      ]) {
        if (sql) t.plant(profile, sql);
        const app = t.launch(profile);
        const seen = await t.act(app, shortcut('H'), shortcut('J'));
        t.check(`${state}-held`, same(seen.actions.map((action) => action.taken), held), 'exactly the expected shortcut is held');
        await t.quit(app);
      }
    },
  },

  'shortcut-conflict': {
    summary: 'A shortcut held by another app is reported, Hide in the menu still works, and the shortcut works once it is free.',
    async run(t) {
      const profile = t.profile('profile');
      let app;
      await t.whileHolding('H', async () => {
        app = t.launch(profile, { sample: true });
        const seen = await t.act(app, menu(HIDE), menu(SHOW), menu(SETTINGS), { do: 'captureSettings', title: 'settings' });
        const [hidden, shown] = seen.after;
        t.check('conflict-shown', titles(seen.before.menu).includes(conflict('H')), `the menu shows "${conflict('H')}"`);
        t.check('menu-still-hides', !hidden.panel && Boolean(shown.panel), 'Hide and Show in the menu still work');
      });
      await t.step(app, 'inspect'); // opening the menu tries again, and an open menu does not change
      const { menu: open } = await t.step(app, 'inspect');
      t.check('conflict-cleared', !titles(open).includes(conflict('H')), 'the message is gone once the shortcut is free');
      t.check('held-later', (await t.act(app, shortcut('H'))).actions[0].taken === true, 'Turnlilt holds the shortcut now');
      await t.quit(app);
    },
  },

  migration: {
    summary: 'A store from version 1 is backed up and updated, and its revision goes on.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      t.makeDir(profile);
      t.plant(profile, V1_STORE);
      const app = t.launch(profile);
      checkUsable(t, 'usable', await t.step(app, 'inspect'));
      await t.quit(app);
      t.checkStore('store-updated', profile, { revision: 7 });
      t.check('backup-kept', same(t.query(profile, 'SELECT removed_setting AS old, revision FROM preferences', V1_BACKUP), [{ old: 1, revision: 7 }]),
        'the backup beside the store holds the old data');
    },
  },

  'migration-failure': {
    summary: 'A store that cannot be backed up is reported and left exactly as it was, and opens once the cause is gone.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      t.makeDir(`${profile}/${V1_BACKUP}.partial/in-the-way`);
      t.plant(profile, V1_STORE);
      const before = t.hash(profile);
      const app = t.launch(profile);
      checkProblem(t, 'error', await t.step(app, 'inspect'), 'Couldn’t update this profile. Your data is unchanged.');
      await t.quit(app);
      t.check('store-untouched', t.hash(profile) === before, 'the store file has not changed by a single byte');
      t.removeDir(`${profile}/${V1_BACKUP}.partial`);
      const again = t.launch(profile);
      checkUsable(t, 'usable-later', await t.step(again, 'inspect'));
      await t.quit(again);
      t.checkStore('store-updated', profile, { revision: 7 });
    },
  },

  'profile-unusable': {
    summary: 'A profile that cannot be opened shows the error and disables Settings.',
    async run(t) {
      const profile = t.profile('not-a-directory');
      t.writeFile(profile, 'not a profile');
      const app = t.launch(profile);
      checkProblem(t, 'error', await t.step(app, 'inspect'), 'Turnlilt couldn’t read this profile.');
      await t.quit(app);
      t.check('file-untouched', t.readFile(profile) === 'not a profile', 'the file in the way is unchanged');
    },
  },

  'profile-unreadable': {
    summary: 'A store that opens but cannot be read shows the error and is left as it was.',
    core: true,
    async run(t) {
      const profile = await plantedStore(t, 'DROP TABLE preferences; DROP TABLE panel_bounds;');
      const app = t.launch(profile);
      checkProblem(t, 'error', await t.step(app, 'inspect'), 'Turnlilt couldn’t read this profile.');
      await t.quit(app);
      t.check('store-untouched', t.query(profile, "SELECT count(*) AS tables FROM sqlite_master WHERE name IN ('preferences', 'panel_bounds')")[0]?.tables === 0,
        'nothing was written over the damaged store');
    },
  },

  'profile-in-use': {
    summary: 'A second copy on the same profile reports it and leaves the first one working.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      const first = t.launch(profile);
      checkUsable(t, 'first-opens', await t.step(first, 'inspect'));
      const second = t.launch(profile);
      checkProblem(t, 'in-use', await t.step(second, 'inspect'), 'Another copy of Turnlilt is using this profile.');
      await t.quit(second);
      checkUsable(t, 'first-still-usable', await t.step(first, 'inspect'));
      await t.quit(first);
      t.checkStore('store-default', profile, { revision: 0 });
    },
  },

  'cut-off-meeting': {
    summary: 'After a crash while recording, the menu says once how much was saved, and names audio that no meeting shows.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      const crashed = t.launch(profile, { sample: true });
      const seen = await t.act(crashed);
      t.check('records', recordingMenu(seen.before.menu, HIDE), 'the meeting records');
      await t.wait(4); // The core saves every second.
      await t.kill(crashed);
      const audio = `${profile}/media/${'0'.repeat(32)}-mic.caf`;
      t.makeDir(`${profile}/media`);
      t.writeFile(audio, 'audio'.repeat(100)); // More than the header of a file, or it holds no audio.
      const again = t.launch(profile);
      const { menu: items } = await t.step(again, 'inspect');
      const told = notices(items);
      t.check('cut-off-told', /^An earlier meeting stopped at \d:\d\d\. Everything before that is saved\.$/.test(told[0]), 'the menu says when the meeting was cut off');
      t.check('note-offered', enabled(items, NOTE) === true, 'the menu offers the note of that meeting');
      t.check('audio-told', same(told.slice(1), [KEPT_AUDIO]), `the menu says "${KEPT_AUDIO}"`);
      t.check('not-actions', told.every((title) => enabled(items, title) === false) && enabled(items, SETTINGS), 'neither is offered as an action, and Settings works');
      await t.quit(again);
      const last = t.launch(profile);
      t.check('told-once', same(notices((await t.step(last, 'inspect')).menu), [KEPT_AUDIO]), 'only the audio is named again');
      await t.quit(last);
      t.check('words-kept', segments(t, profile)[0]?.text === TALK[0].text, 'the store holds what was said before the crash');
      t.check('audio-kept', t.exists(audio), 'the audio is still there');
    },
  },

  'speech-ready': {
    summary: 'The engine and the model in the app start before a meeting, and end with the app.',
    async run(t) {
      const app = t.launch(t.profile('profile'));
      await t.step(app, 'inspect'); // opening the menu loads the engine
      let items;
      for (let tries = 0; tries < 20; tries += 1) {
        ({ before: { menu: items } } = await t.act(app));
        if (!titles(items).includes(LOADING)) break;
        await t.wait(2);
      }
      t.check('engine-works', same(titles(items), IDLE_MENU), 'the transcript is ready, and nothing says that it cannot work');
      t.check('own-process', t.engines(app).length === 1, 'the engine runs in one process of its own');
      const engine = t.engines(app);
      await t.quit(app);
      await t.wait(2);
      t.check('engine-ended', !t.anyRuns(engine), 'the engine ends with the app');
    },
  },

  'quit-during-load': {
    summary: 'No helper is left when the app quits or crashes while the speech and the caption model load.',
    async run(t) {
      // Captions load only in a launch that could record. Nothing here starts a meeting, so no input opens.
      const loading = async (name) => {
        const app = t.launch(t.profile(name), { args: ['--real-inputs'] });
        const [helpers] = await Promise.all([t.holdHelpers(app), t.step(app, 'inspect')]); // opening the menu loads the engine
        return { app, helpers };
      };
      const both = 'both helpers have started, so this build has the caption model';
      const quit = await loading('quit');
      try {
        t.check('both-load', quit.helpers.length === 2, both);
        const { menu } = await t.step(quit.app, 'inspect');
        t.check('still-loading', titles(menu).includes(LOADING), 'the menu says that the transcript is not ready yet');
        await t.quit(quit.app);
        await t.wait(1);
        t.check('none-after-quit', !t.anyRuns(quit.helpers), 'no helper runs a second after Quit');
      } finally {
        t.signal(quit.helpers, 'SIGKILL');
      }
      const crash = await loading('crash');
      try {
        t.check('both-load-again', crash.helpers.length === 2, both);
        await t.kill(crash.app);
        t.signal(crash.helpers, 'SIGCONT');
        await t.wait(1);
        t.check('none-after-crash', !t.anyRuns(crash.helpers), 'no helper runs a second after the app was killed');
      } finally {
        t.signal(crash.helpers, 'SIGKILL');
      }
    },
  },

  'transcript-kept': {
    summary: 'The words of a meeting are saved, and its note opens during the meeting and after a restart.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      await t.act(app, menu(HIDE), menu(NOTE));
      const during = await t.step(app, 'inspect');
      t.check('opens-during', during.windows.length === 1 && during.windows[0].layer === 0, 'the note is the only window, and an ordinary one');
      await t.wait(7);
      const seen = await t.act(app, menu(STOP));
      t.check('saved', titles(seen.now.menu).some((title) => SAVED.test(title)), 'the menu says that the meeting is saved and names nothing that is missing');
      await t.quit(app);
      t.check('words-stored', same(segments(t, profile).slice(0, 2), TALK), 'the store holds the words of both sides in order');
      const again = t.launch(profile);
      const first = await t.step(again, 'firstMenu');
      t.check('first-menu', same(steady(first.menu), [START, NO_PROJECT, NOTE, LIBRARY, SETTINGS, QUIT]), 'the first menu after a launch has every row once and in its place');
      const later = await t.step(again, 'inspect');
      t.check('offered-later', same(steady(later.menu), [START, NO_PROJECT, NOTE, LIBRARY, SETTINGS, QUIT]), 'after a restart the menu offers the note');
      await t.act(again, menu(NOTE));
      const open = await t.step(again, 'inspect');
      t.check('opens-later', open.windows.length === 1 && open.windows[0].layer === 0, 'the note opens after a restart');
      await t.quit(again);
    },
  },

  'transcript-gap': {
    summary: 'When the engine fails during a meeting, the menu says so until it works again, and the end names the missing words.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      const broken = await t.act(app, menu(HIDE), menu('Break Transcript'), waitFor(NO_TRANSCRIPT));
      const { menu: items } = broken.now;
      t.check('outage-told', titles(items).includes(NO_TRANSCRIPT) && enabled(items, NO_TRANSCRIPT) === false, `the menu says "${NO_TRANSCRIPT}"`);
      t.check('still-records', titles(items).includes(STOP) && titles(items).some((title) => RECORDING.test(title)), 'the meeting goes on');
      await t.wait(3);
      await t.act(app, menu('Repair Transcript'));
      await t.wait(2);
      const repaired = await t.act(app);
      t.check('repair-seen', recordingMenu(repaired.before.menu, SHOW), 'the message is gone once the engine works');
      const ended = await t.act(app, menu(STOP));
      t.check('end-names-loss', titles(ended.now.menu).some((title) => WORDS_MISSING.test(title)), 'the end says that words are missing and that no audio was kept');
      const dismissed = await t.act(app, menu(DISMISS));
      t.check('dismissed', !titles(dismissed.now.menu).some((title) => WORDS_MISSING.test(title)), 'Dismiss removes the message');
      await t.quit(app);
      const gaps = t.query(profile, 'SELECT count(DISTINCT source) AS sources, count(*) AS gaps FROM transcript_gaps');
      t.check('gaps-stored', same(gaps, [{ sources: 2, gaps: 2 }]), 'the note keeps one gap for each side');
    },
  },

  quit: {
    summary: 'Quit in the menu ends the process and releases the profile.',
    core: true,
    async run(t) {
      const profile = t.profile('profile');
      await t.quit(t.launch(profile));
      t.check('no-process-left', t.runningApps().length === 0, 'no process still uses the profile');
      const again = t.launch(profile);
      checkUsable(t, 'profile-released', await t.step(again, 'inspect'));
      await t.quit(again);
    },
  },

  // Everything below needs an unlocked screen: behind the lock macOS hides what is in a window from
  // Turnlilt Verify, and no app can have the keyboard.

  'read-the-note': {
    summary: 'The note shows who said what while it is said, never starts on Stop, and reads the same after a restart.',
    core: true,
    unlocked: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      await t.wait(7);
      const live = await t.act(app, menu(NOTE), inFront(NOTE_WINDOW), { do: 'captureNote', title: 'live' });
      t.check('comes-forward', live.actions[1].reached, 'the note comes to the front and has the keyboard');
      const { note } = live.now;
      const shows = (texts) => TALK.every(({ text }) => texts.includes(text));
      t.check('speakers', ['You', 'Others'].every((name) => note?.texts.includes(name)), 'the note names both sides');
      t.check('words', shows(note.texts), 'the note shows what was said');
      t.check('offers-stop', note.buttons.includes(STOP), 'the note offers Stop');
      t.check('stop-not-focused', note.focused !== STOP, 'no key can stop the meeting before the user moves to Stop');
      await t.act(app, menu(STOP));
      await t.quit(app);
      const again = t.launch(profile);
      const later = await t.act(again, menu(NOTE), { do: 'captureNote', title: 'later' });
      t.check('same-words', shows(later.now.note?.texts ?? []), 'the note shows the same words after a restart');
      t.check('no-stop', !later.now.note.buttons.includes(STOP), 'nothing is left to stop');
      await t.quit(again);
    },
  },

  'library-reopens': {
    summary: 'The Library lists a meeting without a restart, and later opens it with the Vietnamese that was on the screen.',
    unlocked: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      const live = await t.act(app, waitForText(CAPTIONS[0][1]), menu(LIBRARY), inFront(LIBRARY_WINDOW), { do: 'captureLibrary', title: 'live' });
      t.check('comes-forward', live.actions[2].reached, 'the Library comes to the front and has the keyboard');
      t.check('says-it-records', rowOf(live.now.library, MEETING)?.includes('Recording'), 'the list shows the meeting that records');
      const stopped = await t.act(app, menu(STOP));
      const row = rowOf(stopped.now.library, MEETING);
      t.check('listed-after-stop', Boolean(row) && !/Recording|Saving/.test(row) && /\d:\d\d/.test(row), 'the row says when the meeting was, without a restart');
      await t.quit(app);
      const again = t.launch(profile);
      const seen = await t.act(again, menu(LIBRARY), press(LIBRARY_WINDOW, MEETING), waitForWords(NOTE_WINDOW, CAPTIONS[0][0]), { do: 'captureNote', title: 'reopened' });
      const { texts } = seen.now.note;
      t.check('vietnamese-after-restart', texts[texts.indexOf(CAPTIONS[0][0]) + 1] === CAPTIONS[0][1], 'the Vietnamese is under its own sentence after a restart');
      t.check('own-words-stay', texts.includes(TALK[1].text), 'what the user said is there in English');
      await t.quit(again);
    },
  },

  'library-search': {
    summary: 'A search without accents finds a line in Vietnamese and in a long meeting, and opens the note at that line.',
    unlocked: true,
    async run(t) {
      const profile = await storedMeeting(t);
      t.plant(profile, LONG_MEETING);
      const app = t.launch(profile);
      const found = await t.act(app, menu(LIBRARY), write('Search meetings', 'chao buoi SANG'), waitForWords(LIBRARY_WINDOW, CAPTIONS[0][1]));
      t.check('found-without-accents', Boolean(hitOf(found.now.library, CAPTIONS[0][1])), 'words without accents and in other case find the Vietnamese');
      const line = await t.act(app, write('Search meetings', 'danh gia'), waitForWords(LIBRARY_WINDOW, LAST_LINE), { do: 'captureLibrary', title: 'search' });
      t.check('only-what-matches', !hitOf(line.now.library, CAPTIONS[0][1]), 'the results are those of the newest words');
      const hit = hitOf(line.now.library, LAST_LINE);
      t.check('line-can-be-opened', Boolean(hit), 'the line itself is a result');
      const open = await t.act(app, press(LIBRARY_WINDOW, hit), waitForWords(NOTE_WINDOW, LAST_LINE), inView(NOTE_WINDOW, LAST_LINE), { do: 'captureNote', title: 'at-the-line' });
      t.check('opens-at-line', open.actions[2].reached, 'the note opens at the line that was found');
      await t.quit(app);
    },
  },

  'library-projects': {
    summary: 'A new project takes a meeting, keeps it after a restart, and gives it back to No Project when it is deleted.',
    unlocked: true,
    async run(t) {
      const profile = await storedMeeting(t);
      const app = t.launch(profile);
      const name = 'Kế hoạch';
      const made = await t.act(app, menu(LIBRARY), pick(LIBRARY_WINDOW, 'Add Project', 'New Project'), write('Project name', name), pressReturn, waitForWords(LIBRARY_WINDOW, name));
      t.check('project-made', made.now.library.buttons.includes(name), 'the new project is in the sidebar');
      t.check('keyboard-follows', made.now.library.focused === name, 'the new project has the keyboard');
      const moved = await t.act(app, press(LIBRARY_WINDOW, 'Home'), fromRow(LIBRARY_WINDOW, MEETING, 'Move to Project', name), press(LIBRARY_WINDOW, name), { do: 'captureLibrary', title: 'project' });
      t.check('moved', Boolean(rowOf(moved.now.library, MEETING)), 'the project has the meeting');
      const context = await t.act(app, press(LIBRARY_WINDOW, 'Context'), { do: 'captureLibrary', title: 'context' });
      t.check('context', context.now.library.texts.includes('No code folder') && !rowOf(context.now.library, MEETING), 'Context shows that the project has no code, in place of the meetings');
      await t.quit(app);
      const again = t.launch(profile);
      const kept = await t.act(again, menu(LIBRARY), press(LIBRARY_WINDOW, NO_PROJECT));
      t.check('left-the-rest', !rowOf(kept.now.library, MEETING), 'No Project no longer has it after a restart');
      const asked = await t.act(again, fromRow(LIBRARY_WINDOW, name, 'Delete Project…'));
      t.check('says-what-happens', asked.now.library.texts.includes(`Delete “${name}”?`) && asked.now.library.texts.includes('Its meeting stays and moves to No Project. Files on your Mac are not touched.'), 'the question says where the meeting goes');
      const back = await t.act(again, press(LIBRARY_WINDOW, 'Delete'), press(LIBRARY_WINDOW, NO_PROJECT));
      t.check('meeting-stays', Boolean(rowOf(back.now.library, MEETING)) && !back.now.library.buttons.includes(name), 'the project is gone and its meeting is in No Project');
      await t.quit(again);
    },
  },

  'library-delete': {
    summary: 'A meeting is deleted only after a question, never while it records, and nothing of it is left.',
    core: true,
    unlocked: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      const live = await t.act(app, waitForText(CAPTIONS[0][1]), menu(LIBRARY), offers(LIBRARY_WINDOW, MEETING, DELETE));
      t.check('not-while-recording', live.actions[2].taken === false, 'a meeting that records cannot be deleted');
      const asked = await t.act(app, menu(STOP), fromRow(LIBRARY_WINDOW, MEETING, DELETE), { do: 'captureLibrary', title: 'question' });
      t.check('asks-first', asked.now.library?.texts.includes(`Delete “${MEETING}”?`), 'a question comes before anything is deleted');
      t.check('cancel-first', asked.now.library.focused === 'Cancel', 'Return presses Cancel');
      const kept = await t.act(app, press(LIBRARY_WINDOW, 'Cancel'));
      t.check('cancel-keeps', Boolean(rowOf(kept.now.library, MEETING)) && !kept.now.library.buttons.includes('Delete'), 'Cancel keeps the meeting');
      await t.quit(app);
      // An update made this copy while the meeting was there.
      t.copyFile(profile, 'turnlilt.sqlite3', OLD_BACKUP);
      t.plant(profile, 'PRAGMA user_version = 5;', OLD_BACKUP);
      const words = [TALK[0].text, CAPTIONS[0][1]];
      const before = words.map((text) => t.filesWith(profile, text));
      t.check('words-in-files', before.every((files) => files.includes('turnlilt.sqlite3') && files.includes(OLD_BACKUP)), 'the store and the old copy have the words before');
      const again = t.launch(profile);
      const gone = await t.act(again, menu(LIBRARY), fromRow(LIBRARY_WINDOW, MEETING, DELETE), press(LIBRARY_WINDOW, 'Delete'));
      t.check('gone', !rowOf(gone.now.library, MEETING), 'the list no longer has it');
      await t.quit(again);
      const left = t.query(profile, `SELECT (SELECT count(*) FROM notes) AS notes, (SELECT count(*) FROM segments) AS words,
        (SELECT count(*) FROM translations) AS vietnamese`);
      t.check('nothing-left', same(left, [{ notes: 0, words: 0, vietnamese: 0 }]), 'the store has no words and no Vietnamese of it');
      t.check('in-no-file', words.every((text) => !t.filesWith(profile, text).length), 'no file of the profile has its words or its Vietnamese');
    },
  },

  'note-export': {
    summary: 'Export saves the note as text with its times, speakers, English and Vietnamese where the user says.',
    unlocked: true,
    async run(t) {
      const profile = await storedMeeting(t);
      const folder = t.profile('exported');
      t.makeDir(folder);
      const app = t.launch(profile);
      await t.act(app, menu(NOTE), pick(NOTE_WINDOW, 'Export…', 'Plain Text…'), { do: 'save', title: folder });
      const file = `${folder}/${MEETING}.txt`;
      t.check('file-saved', t.exists(file), 'the file is where the dialog said, with the title as its name');
      const text = t.readFile(file);
      t.check('says-when-and-who', text.startsWith(`${MEETING}\n\n`) && /\d{4} · \d+:\d\d/.test(text) && /^\d+:\d\d Others$/m.test(text), 'the file has the title, the time and who spoke');
      t.check('both-languages', text.includes(`${CAPTIONS[0][0]}\n${CAPTIONS[0][1]}\n`), 'each Vietnamese sentence is right under its English');
      await t.quit(app);
    },
  },

  'panel-controls': {
    summary: 'VoiceOver finds Hide and Stop in the panel, focus reveals them, and both work.',
    unlocked: true,
    async run(t) {
      const app = t.launch(t.profile('profile'), { sample: true });
      const { now: caption, captured: { plain } } = await t.act(app, waitForHeight(SHORT), picture('plain'));
      t.check('controls-exposed', same(caption.panel.buttons, [EARLIER, HIDE, STOP]), 'the panel has the button for the history, Hide Captions and Stop Meeting, and no setting');
      const seen = await t.act(app, focusButton(HIDE), picture('focused'), button(HIDE), menu(SHOW), button(STOP));
      t.check('focus-reveals', seen.captured.focused.topLine > plain.topLine + 0.02, 'the buttons show above the caption on focus');
      t.check('hidden', !seen.after[2].panel && titles(seen.after[2].menu).includes(SHOW), 'Hide in the panel removes it');
      t.check('same-panel-back', same(spot(seen.after[3].panel.box), spot(caption.panel.box)), 'Show brings the panel back in the same place');
      const { texts, buttons } = seen.now.panel ?? {};
      t.check('stopped', texts?.length === 1 && SAVED.test(texts[0]) && canStart(seen.now.menu), 'Stop in the panel ends the meeting, and the panel says that it is saved');
      t.check('only-dismiss', same(buttons, [DISMISS]), 'nothing is left to hide or stop, only to dismiss');
      const dismissed = await t.act(app, button(DISMISS));
      t.check('dismissed', !dismissed.now.panel && canStart(dismissed.now.menu), 'Dismiss removes the panel');
      checkInactive(t, seen);
      await t.quit(app);
      for (const [look, args] of LOOKS) {
        const shown = t.launch(t.profile(look), { sample: true, args });
        await t.act(shown, waitForHeight(SHORT), focusButton(HIDE), picture(`${look}-controls`));
        await t.quit(shown);
      }
    },
  },

  'captions-readable': {
    summary: 'Each sentence shows whole in Vietnamese, the one before stays above it, and English shows while it is said.',
    unlocked: true,
    async run(t) {
      const app = t.launch(t.profile('profile'), { sample: true });
      const seen = await t.act(app, ...CAPTIONS.map(([, vietnamese]) => waitForText(vietnamese)));
      const shown = seen.seen.map((state) => state.panel.texts);
      CAPTIONS.forEach(([, vietnamese], index) => {
        t.check(`line-${index + 1}-complete`, seen.after[index].panel?.texts.includes(vietnamese) === true, 'VoiceOver reads the whole translation');
      });
      t.check('line-before-stays', [1, 2].every((index) => {
        const { texts } = seen.after[index].panel;
        const before = texts.indexOf(CAPTIONS[index - 1][1]);
        return before >= 0 && texts[before + 1] === CAPTIONS[index][1];
      }), 'the sentence before moves up and can still be read');
      t.check('partial-first', shown.some((texts) => texts.length > 1 && texts.at(-1) !== CAPTIONS[1][0] && CAPTIONS[1][0].startsWith(texts.at(-1))),
        'English shows while it is being said');
      checkInactive(t, seen);
      await t.quit(app);
    },
  },

  'captions-without-vietnamese': {
    summary: 'When the translator fails, the panel says so, English captions and the recording go on, and Vietnamese returns by itself.',
    unlocked: true,
    async run(t) {
      const app = t.launch(t.profile('profile'), { sample: true });
      const broken = await t.act(app, menu('Break Translation'), waitForText(NO_VIETNAMESE), waitForText(CAPTIONS[2][0]));
      t.check('says-so', broken.actions[1].settled, `the panel says "${NO_VIETNAMESE}"`);
      const { panel, menu: items } = broken.now;
      t.check('english-goes-on', broken.actions[2].settled && !panel.texts.includes(CAPTIONS[2][1]), 'the next line shows in English');
      t.check('still-records', recordingMenu(items, HIDE), 'the meeting goes on');
      const repaired = await t.act(app, menu('Repair Translation'), waitForText(CAPTIONS[0][1]));
      t.check('vietnamese-returns', repaired.actions[1].settled, 'a later line has its translation again');
      const filled = await t.act(app, scroll(5000), watchFor(5));
      const { texts } = filled.now.panel;
      t.check('late-lines-filled', same(texts.slice(0, 2), CAPTIONS[0].toReversed()), 'what was said meanwhile has its translation in the history');
      await t.quit(app);
    },
  },

  'captions-history': {
    summary: 'Scrolling up shows the meeting from its start in both languages, nothing moves while it goes on, and the button goes back.',
    unlocked: true,
    async run(t) {
      const app = t.launch(t.profile('profile'), { sample: true });
      const one = `${BACK} · 1 new sentence`;
      const back = await t.act(app, waitForText(CAPTIONS[2][1]), scroll(5000), waitForButton(one), picture('history'));
      const read = back.after[1].panel;
      const still = back.actions.slice(2, 4).flatMap(({ samples }) => samples).map(({ state }) => state.panel);
      t.check('stays-still', back.actions[2].settled && still.every(({ texts, box }) => same([texts, box], [read.texts, read.box])),
        'the next sentence is only counted, and nothing on the screen changes');
      t.check('own-english', same(read.texts.slice(0, 4), CAPTIONS.slice(0, 2).flatMap(([english, vietnamese]) => [vietnamese, english])),
        'the first sentence is at the top, and each one has its own English under it');
      const seen = await t.act(app, button(one));
      const { texts, buttons } = seen.now.panel;
      t.check('back-to-now', texts.at(-1) !== CAPTIONS[2][0] && texts.includes(CAPTIONS[0][1]) && !buttons.includes(LATER), 'the button shows the live captions again');
      const later = await t.act(app, button(EARLIER), menu(HIDE), menu(SHOW), button(EARLIER), menu(STOP), menu(START));
      const [opened, , shown, again, stopped, restarted] = later.after.map(({ panel }) => panel);
      t.check('without-pointer', [opened, again].every((panel) => panel.buttons.includes(LATER)), 'a button opens the history too');
      t.check('hide-ends-it', !shown.buttons.includes(LATER), 'a panel that comes back shows the live captions');
      t.check('gone-after-stop', stopped.texts.length === 1 && !restarted.buttons.includes(EARLIER), 'nothing of the meeting is left after Stop');
      for (const part of [back, seen, later]) checkInactive(t, part);
      await t.quit(app);
    },
  },

  'captions-look': {
    summary: 'The size and languages that Settings has act on the visible panel, the opacity is stored, and a relaunch keeps them.',
    unlocked: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      const seen = await t.act(app, picture('usual'), menu(SETTINGS), pick(SETTINGS_WINDOW, 'Text size', 'Large'), pick(SETTINGS_WINDOW, 'Panel opacity', '90%'),
        pick(SETTINGS_WINDOW, 'Show Vietnamese', 'Off'), closeSettings, waitForText(CAPTIONS[2][0]), picture('changed'));
      const isEnglish = ({ texts }) => texts.every((text) => CAPTIONS.some(([english]) => english === text));
      t.check('wider', seen.before.panel.box.width === 440 && seen.after[2].panel.box.width === 500, 'larger text makes the panel wider while Settings is open');
      t.check('english-only', isEnglish(seen.now.panel), 'only English shows');
      await t.quit(app);
      t.checkStore('look-saved', profile, { revision: 3 });
      const [look] = t.query(profile, 'SELECT caption_size, caption_opacity, show_vietnamese FROM preferences');
      t.check('look-stored', same(look, { caption_size: 'l', caption_opacity: '90', show_vietnamese: 0 }), 'the store holds the size, the opacity and English only');
      const again = t.launch(profile, { sample: true });
      const { now: { panel } } = await t.act(again, waitForText(CAPTIONS[0][0]), picture('again'));
      t.check('kept', panel.box.width === 500 && isEnglish(panel), 'the panel looks the same after a relaunch');
      await t.quit(again);
    },
  },

  'drag-and-relaunch': {
    summary: 'A moved panel stays there for new captions and after a relaunch, and always ends up fully visible.',
    unlocked: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile, { sample: true });
      const seen = await t.act(app, move(-300, 250), waitForHeight(LONG));
      const start = seen.before.panel.box;
      const target = { x: start.x - 300, y: start.y + 250 };
      t.check('moved', same(place(seen.after[0].panel.box), target), 'the panel is where it was dropped');
      t.check('top-line-stays', seen.after.every((state) => same(place(state.panel.box), target)) && seen.actions[1].settled,
        'the panel grows downward and its top left corner stays');
      checkInactive(t, seen);
      await t.quit(app);
      t.checkStore('position-saved', profile, { moved: true, revision: 1 });
      const again = t.launch(profile, { sample: true });
      const back = await t.act(again, move(5000, 5000), waitForHeight(LONG));
      t.check('position-restored', same(spot(back.before.panel.box), { ...target, width: start.width }), 'the panel returns to the same place');
      t.check('kept-visible', back.after.every((state) => inside(back.display, state.panel.box)), 'a panel dropped off the screen comes back into view');
      await t.quit(again);
      t.checkStore('second-position-saved', profile, { moved: true, revision: 2 });
    },
  },

  'shortcut-change': {
    summary: 'A new shortcut shows only once saved, replaces the old one, fixes a conflict, and can be turned off.',
    unlocked: true,
    async run(t) {
      const profile = await plantedStore(t, SLOW_WRITE);
      const app = t.launch(profile);
      const seen = await t.act(app, menu(SETTINGS), { do: 'captureSettings', title: 'settings' }, key('J'), shortcut('H'), shortcut('J'));
      const { settings } = seen.after[0];
      t.check('settings-shown', settings?.modifiers === DEFAULT_MODIFIERS && settings.key === 'H' && settings.enabled, 'Settings shows the default shortcut');
      checkChange(t, '', profile, seen.actions[2]);
      t.check('new-held', seen.actions[3].taken === false && seen.actions[4].taken === true, 'Turnlilt released the old shortcut and holds the new one');
      await t.quit(app);
      t.checkStore('store-saved', profile, { shortcut: 'control+shift+command+J', revision: 1 });
      await t.whileHolding('J', async () => {
        const again = t.launch(profile, { sample: true });
        const fixed = await t.act(again, menu(HIDE), menu(SETTINGS), key('H'), shortcut('H'), { do: 'modifiers', title: 'Off' }, shortcut('H'));
        t.check('conflict-in-settings', fixed.after[1].settings?.texts.includes(conflict('J')) === true, `Settings shows "${conflict('J')}"`);
        t.check('conflict-fixed', !fixed.after[2].settings.texts.includes(conflict('J')) && fixed.actions[3].taken === true, 'another shortcut fixes it');
        t.check('stays-hidden', fixed.actions.slice(1).every(hiddenThroughout), 'a changed setting never reveals a hidden panel');
        t.check('off-released', fixed.actions[5].taken === false && fixed.now.settings.modifiers === 'Off', 'Off releases the shortcut');
        await t.quit(again);
      });
      t.checkStore('off-saved', profile, { shortcut: null, revision: 3 });
    },
  },

  'write-failure': {
    summary: 'A failed save shows the error and keeps the old value, and trying again works.',
    unlocked: true,
    async run(t) {
      const profile = await plantedStore(t, SLOW_WRITE);
      const app = t.launch(profile); // without a meeting, because SQLite keeps its journal open from the first write on
      const opened = await t.act(app, menu(SETTINGS));
      t.check('store-opened', opened.now.settings?.enabled === true, 'Settings is usable');
      t.setWritable(profile, false); // SQLite cannot create its journal, so the save fails
      const message = 'Couldn’t save the shortcut. Try again.';
      const failed = await t.act(app, key('J'), waitFor(message));
      t.check('error-shown', titles(failed.now.menu).includes(message), 'the menu shows the save error');
      t.check('old-value-kept', failed.seen.every((state) => state.settings.key === 'H'), 'Settings never shows the new key');
      t.checkStoreWhileOpen('failure-not-stored', profile, { revision: 0 });
      t.setWritable(profile, true);
      const retried = await t.act(app, key('J'));
      checkChange(t, 'retry-', profile, retried.actions[0]);
      t.check('error-cleared', !titles(retried.now.menu).includes(message), 'the error is gone');
      await t.quit(app);
      t.checkStore('retry-stored', profile, { shortcut: 'control+shift+command+J', revision: 1 });
    },
  },

  'position-write-failure': {
    summary: 'A position that cannot be saved shows the error, leaves the panel in place, and is saved by the next move.',
    unlocked: true,
    async run(t) {
      const until = Math.ceil(Date.now() / 1000) + REFUSED_SECONDS;
      const profile = await plantedStore(t, refuseSaves(until));
      const app = t.launch(profile, { sample: true });
      const message = 'Couldn’t save the panel position. Move the panel to try again.';
      const failed = await t.act(app, move(-200, 100), waitFor(message));
      t.check('error-shown', titles(failed.now.menu).includes(message), 'the menu shows the save error');
      const target = { x: failed.before.panel.box.x - 200, y: failed.before.panel.box.y + 100 };
      t.check('panel-stays', same(place(failed.now.panel.box), target), 'the panel stays where it was dropped');
      await t.wait(Math.max(0, until + 1 - Date.now() / 1000));
      const retried = await t.act(app, move(-50, 0));
      t.check('error-cleared', !titles(retried.now.menu).includes(message), 'the error is gone after the next move');
      await t.quit(app);
      t.checkStore('retry-stored', profile, { moved: true, revision: 1 });
    },
  },

  'answers-off': {
    summary: 'Nothing can be asked until the user turns answers on in Settings. Then each click asks at once, and nothing else does.',
    unlocked: true,
    async run(t) {
      const profile = await profileWithProjects(t, { isOn: false });
      const app = t.launch(profile, { sample: true });
      const seen = await t.act(app, waitForText(CAPTIONS[1][1]), watchFor(3), menu(SETTINGS), press(SETTINGS_WINDOW, SWITCH),
        { do: 'captureSettings', title: 'on' }, closeSettings, waitForButton(FIND), watchFor(3), button(FIND), waitForButton(COPY), picture('answer'),
        button('Close'), button(FIND), button(LOOKS_FOR), menu(SWITCH_NOW), waitForButton(FIND), watchFor(3));
      const offers = ({ samples }) => samples.some(({ state }) => has(state, FIND));
      const looks = ({ samples }) => samples.some(({ state }) => has(state, LOOKS_FOR));
      t.check('offers-nothing-while-off', !seen.actions.slice(0, 3).some(offers), 'no sentence has Find Answer while answers are off');
      t.check('waits-for-the-click', seen.actions.slice(3, 8).every(asksNothing), 'turning it on asks nothing by itself');
      t.check('asks-at-once', looks(seen.actions[8]), 'one click on Find Answer starts the search');
      t.check('answers', says(seen.after[9], ANSWER), 'the answer comes without another step');
      t.check('stops', looks(seen.actions[12]) && says(seen.after[13], 'Stopped waiting. Your request may have been sent to Claude.'), 'Stop says what is known about the sending');
      t.check('new-meeting-waits', has(seen.now, FIND) && seen.actions.slice(15).every(asksNothing), 'another meeting needs its own click');
      await t.quit(app);
      t.check('stored', same(t.query(profile, 'SELECT answers_on FROM preferences'), [{ answers_on: 1 }]), 'the store holds that answers are on');
    },
  },

  'answer-card': {
    summary: 'An answer names its sources, copies the English only, and closes. Another project on the panel takes the note and the next question.',
    unlocked: true,
    async run(t) {
      const profile = await profileWithProjects(t);
      const app = t.launch(profile, { sample: true });
      // Neither source that is pressed is in the project that is chosen then, so no window of the Finder opens.
      const seen = await t.act(app, waitForButton(FIND), button(FIND), waitForButton(COPY), picture('answer'), { do: 'copies', title: COPY },
        button('config.ts, line 2'), button('Close'), pickInPanel('Project, Parcel tracker', 'Website'), waitForButton('Project, Website'), picture('project'),
        button(FIND), waitForButton(COPY), button('notify.ts, line 5'));
      const [, , answer, , , source, closed] = seen.after;
      t.check('answer', [ANSWER, ANSWER_MEANING, 'Found in the code'].every((text) => says(answer, text)), 'the card has the English, its meaning and what was checked');
      t.check('sources', ['notify.ts, line 5', 'config.ts, line 2'].every((name) => has(answer, name)), 'each source is a button with its file and line');
      t.check('copies-english', seen.actions[4].copied === ANSWER, 'Copy takes the English and nothing else');
      t.check('missing-source', says(source, 'This file isn’t in the project folder anymore.'), 'a source that is gone is told, and nothing opens');
      t.check('closes', Boolean(closed.panel) && !has(closed, COPY), 'Close takes the card away and leaves the captions');
      t.check('changes-project', has(seen.after[8], 'Project, Website') && !has(seen.after[8], COPY), 'the panel names the project that was chosen on it, and asks nothing by itself');
      t.check('asks-the-other', says(seen.now, ANSWER) && says(seen.now, 'This file isn’t in the project folder anymore.'), 'the next answer looks in the other project, which lacks a file that the first one has');
      checkInactive(t, seen);
      await t.quit(app);
      t.check('note-moves', same(t.query(profile, 'SELECT (SELECT project_id FROM notes) AS note, (SELECT chosen_project FROM preferences) AS chosen'),
        [{ note: WEBSITE, chosen: WEBSITE }]), 'the note of the meeting is in the project that was chosen, which the next meeting uses too');
    },
  },

  'answer-hidden-while-sharing': {
    summary: 'The card leaves with the panel while the screen is shared, also when the answer comes then, and shows nowhere else.',
    unlocked: true,
    async run(t) {
      const app = t.launch(await profileWithProjects(t), { sample: true });
      const seen = await t.act(app, waitForButton(FIND), button(FIND), menu('Start Sharing'), watchFor(6), menu('End Sharing'),
        waitForButton(COPY), picture('back'));
      const shared = seen.actions.slice(2, 4);
      const samples = shared.flatMap((action) => action.samples);
      t.check('looked-before', has(seen.after[1], LOOKS_FOR), 'the search runs when the sharing begins');
      t.check('stays-away', hiddenOnceGone({ samples }) && !seen.after[3].panel, 'the panel stays away, also when the answer comes');
      // A sample reads the menu before it looks for the panel, so the first one without a panel can hold the title from before the share.
      const settled = samples.slice(samples.findIndex(({ state }) => !state.panel) + 1);
      const names = (some, texts) => some.some(({ state }) => titles(state.menu).some((title) => texts.some((text) => title.includes(text))));
      t.check('not-in-the-menu', !names(samples, [ANSWER, ANSWER_MEANING]) && !names(settled, ['Parcel tracker']), 'the menu never names the answer, and no title names the project once the panel is gone');
      t.check('comes-back', says(seen.now, ANSWER), 'the answer is there after the sharing');
      await t.quit(app);
    },
  },

  focus: {
    summary: 'A fullscreen call keeps the keyboard while Turnlilt starts and its panel changes, moves, hides, shows and stops.',
    core: true,
    unlocked: true,
    async run(t) {
      const profile = t.profile('profile');
      const seen = await t.actWhileTyping(profile, waitForHeight(SHORT), move(-250, 200), waitForHeight(LONG), scroll(200), button(LATER),
        button(EARLIER), button(BACK), button(HIDE), menu(SHOW), menu(HIDE), menu(SHOW), focusButton(STOP), menu('Start Sharing'), menu('End Sharing'), button(STOP), menu(START));
      const { typing } = seen;
      t.check('typed-throughout', typing.sent > 100 && typing.fullscreen, 'the call was typed in and stayed fullscreen');
      t.check('panel-over-call', typing.panelTicks > 0 && typing.panelInFrontTicks === typing.panelTicks, 'the panel shows in front of the fullscreen call');
      t.check('no-resign-active', typing.resignedActive === 0, 'the call’s app stays active');
      t.check('no-resign-key', typing.resignedKey === 0 && typing.awayTicks === 0, 'the call’s window keeps the keyboard');
      t.check('no-lost-keystrokes', typing.matches && typing.received === typing.sent, 'every letter arrives, in order');
      checkInactive(t, seen);
      await t.quit(seen.app);
    },
  },

  'focus-returns': {
    summary: 'The keyboard goes back to the app the user was in last when Settings closes, and the panel stays.',
    unlocked: true,
    async run(t) {
      await t.whileOtherAppRuns(async () => {
        const seen = await t.actWhileTyping(t.profile('profile'), menu(SETTINGS), inFront(SETTINGS_WINDOW), closeSettings, callHasKeyboard,
          switchTo('other'), menu(SETTINGS), inFront(SETTINGS_WINDOW), switchTo('call'), menu(SETTINGS), inFront(SETTINGS_WINDOW), closeSettings, callHasKeyboard,
          menu(HIDE), menu(SETTINGS), inFront(SETTINGS_WINDOW), closeSettings, callHasKeyboard);
        // The first `keyboard` or `inFront` that is not reached is the last action.
        const reached = (index) => seen.actions[index]?.reached === true;
        t.check('stays-in-call', seen.actions.filter((_, index) => [0, 1, 8, 9].includes(index)).every(({ inCall }) => inCall), 'Settings comes to the call and does not pull the user out of it');
        t.check('comes-forward', reached(1), 'Settings comes to the front and has the keyboard when it opens');
        t.check('back-after-settings', reached(3), 'the call has the keyboard again after Settings');
        t.check('comes-forward-again', reached(6) && reached(9), 'so it does from another app, and when it is already open');
        t.check('back-to-last-app', reached(11), 'the call gets the keyboard, not the app from which Settings was opened');
        t.check('one-settings', Boolean(seen.after[9].settings) && !seen.after[10].settings, 'choosing Settings again uses the window that is open');
        t.check('panel-stays', Boolean(seen.before.panel) && seen.actions.slice(0, 12).every(shownThroughout), 'the panel stays on the screen until Hide');
        t.check('comes-forward-while-hidden', reached(14), 'Settings comes to the front when the panel is hidden');
        t.check('stays-hidden', seen.actions.slice(13).every(hiddenThroughout) && !seen.after[12].panel, 'closing Settings does not bring a hidden panel back');
        t.check('back-while-hidden', reached(16), 'the call has the keyboard again when the panel is hidden');
        await t.quit(seen.app);
      });
    },
  },
};

const idsWhere = (test) => Object.keys(JOURNEYS).filter((id) => test(JOURNEYS[id]));
/** Names for several journeys at once. docs/verification.md says when `core-journeys` must pass. */
export const GROUPS = {
  'core-journeys': idsWhere(({ core }) => core),
  '@any-screen': idsWhere(({ unlocked }) => !unlocked),
  '@unlocked': idsWhere(({ unlocked }) => unlocked),
};

// Each fault is patches/<name>.patch. It must make `journey` fail at exactly `check`.
export const FAULTS = {
  'sample-in-ordinary-launch': { journey: 'launch', check: 'menu-items' },
  'brief-reveal': { journey: 'no-surprise-reveal', check: 'stays-hidden' },
  'brief-reveal-while-shared': { journey: 'hidden-while-shared', check: 'stays-away' },
  'brief-reveal-at-stop': { journey: 'hide-and-show', check: 'stopped-while-hidden' },
  'no-backup': { journey: 'migration', check: 'backup-kept' },
  'damaged-store-replaced': { journey: 'profile-unreadable', check: 'error-shown' },
  'silent-cut-off': { journey: 'cut-off-meeting', check: 'cut-off-told' },
  'deletes-without-asking': { journey: 'library-delete', check: 'asks-first' },
  'backup-keeps-words': { journey: 'library-delete', check: 'in-no-file' },
  'panel-takes-keyboard': { journey: 'focus', check: 'no-resign-key' },
  'helper-outlives-quit': { journey: 'quit-during-load', check: 'none-after-quit' },
  'asks-while-off': { journey: 'answers-off', check: 'offers-nothing-while-off' },
  'copies-the-meaning': { journey: 'answer-card', check: 'copies-english' },
  'change-leaves-the-note': { journey: 'answer-card', check: 'note-moves' },
  'answer-shows-while-shared': { journey: 'answer-hidden-while-sharing', check: 'stays-away' },
};
