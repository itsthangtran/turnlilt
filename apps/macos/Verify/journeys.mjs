// The journeys: what a user does, and what must be true afterwards. Each check has a stable ID,
// and the first failed check ends its journey. `t` is the Journey object from verify.mjs.

const TOGGLE = 'Keep Suggestions Floating';
const QUIT = 'Quit Turnlilt';

// Makes a save take over two seconds, and longer on a busy Mac, so that the waiting state shows.
const SLOW_WRITE = `CREATE VIEW verify_slow AS WITH RECURSIVE c(n) AS
    (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 20000000) SELECT count(*) AS n FROM c;
  CREATE TRIGGER verify_write BEFORE UPDATE ON preferences BEGIN SELECT n FROM verify_slow; END;`;

const toggle = (items) => items.find((item) => item.title === TOGGLE) ?? {};
/** Everything the menu shows besides its two actions. */
const notices = (items) => items.map((item) => item.title).filter((title) => title !== TOGGLE && title !== QUIT);
const shows = (items, message) => notices(items).join('\n') === message;

function checkProblem(t, id, { menu }, message) {
  t.check(`${id}-shown`, shows(menu, message), `the menu shows "${message}"`);
  t.check(`${id}-disables-action`, toggle(menu).enabled === false && toggle(menu).checked === false,
    'the preference is off and cannot be changed');
}

function checkUsable(t, id, { menu, settled }, checked) {
  t.check(id, settled && notices(menu).length === 0 && toggle(menu).enabled === true && toggle(menu).checked === checked,
    `the preference is ${checked ? 'on' : 'off'} and usable, and no problem is shown`);
}

/** Only the expected windows exist. Counts them too, so a window without a title is not missed. */
function checkWindows(t, { windows, windowTitles }, expected) {
  t.check('expected-windows', windows.length === expected.length && windowTitles.toSorted().join('\n') === expected.toSorted().join('\n'),
    expected.length ? `the only windows are: ${expected.join(', ')}` : 'no window is open');
}

/**
 * One change from off to on. The store file changes when the save commits, so a checkmark seen
 * before that came too early, however far into the save it appeared.
 */
function checkChange(t, prefix, profile, { samples, settled, pressedAt }) {
  const states = samples.map(({ ms, items }) => ({ at: pressedAt + ms, ...toggle(items) }));
  t.check(`${prefix}change-pending`, states.some((state) => state.enabled === false), 'the preference is disabled while it is being saved');
  const checked = states.find((state) => state.checked);
  t.check(`${prefix}unchecked-until-saved`, !checked || checked.at >= t.savedAt(profile), 'the checkmark waits until the store has the change');
  checkUsable(t, `${prefix}checked-after-save`, { menu: samples.at(-1).items, settled }, true);
}

/** Lets the app create a store, then plants SQL in it while the app is closed. */
async function plantedStore(t, sql) {
  const profile = t.profile('profile');
  await t.quit(t.launch(profile));
  t.plant(profile, sql);
  return profile;
}

export const JOURNEYS = {
  launch: {
    summary: 'A new profile opens with the preference off, and only the menu bar item shows.',
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile);
      const seen = await t.step(app, 'inspect');
      t.check('status-item', seen.statusTitle === 'Turnlilt', 'the menu bar shows Turnlilt');
      t.check('menu-items', seen.menu.map((item) => item.title).join('\n') === `${TOGGLE}\n${QUIT}`,
        'the menu has the preference and Quit, and nothing else');
      checkUsable(t, 'preference-off', seen, false);
      t.check('no-dock-icon', seen.dockIcon === false, 'Turnlilt has no Dock icon');
      checkWindows(t, seen, []);
      await t.quit(app);
      t.checkStore('store-default', profile, { value: 0, revision: 0 });
    },
  },

  toggle: {
    summary: 'The checkmark waits for the core, is saved, and survives a relaunch.',
    async run(t) {
      const profile = await plantedStore(t, SLOW_WRITE);
      const app = t.launch(profile);
      checkChange(t, '', profile, await t.step(app, 'toggle'));
      checkUsable(t, 'checked-in-menu', await t.step(app, 'inspect'), true);
      await t.quit(app);
      t.checkStore('store-saved', profile, { value: 1, revision: 1 });
      const again = t.launch(profile);
      checkUsable(t, 'checked-after-relaunch', await t.step(again, 'inspect'), true);
      await t.quit(again);
      t.checkStore('store-kept', profile, { value: 1, revision: 1 });
    },
  },

  'write-failure': {
    summary: 'A failed save shows the error and keeps the old value, and trying again works.',
    async run(t) {
      const profile = await plantedStore(t, SLOW_WRITE);
      const app = t.launch(profile);
      checkUsable(t, 'store-opened', await t.step(app, 'inspect'), false);
      t.setWritable(profile, false); // SQLite cannot create its journal, so the save fails
      const { samples } = await t.step(app, 'toggle');
      const failed = await t.step(app, 'inspect');
      t.check('error-shown', shows(failed.menu, 'Couldn’t save this preference. Try again.'), 'the menu shows the save error');
      t.check('old-value-kept', [...samples.map((sample) => sample.items), failed.menu].every((items) => toggle(items).checked === false),
        'the preference never shows as on');
      t.checkStoreWhileOpen('failure-not-stored', profile, { value: 0, revision: 0 });
      t.setWritable(profile, true);
      checkChange(t, 'retry-', profile, await t.step(app, 'toggle'));
      await t.quit(app);
      t.checkStore('retry-stored', profile, { value: 1, revision: 1 });
    },
  },

  'profile-unusable': {
    summary: 'A profile that cannot be opened shows the error and disables the action.',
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
    async run(t) {
      const profile = await plantedStore(t, 'DROP TABLE preferences;');
      const app = t.launch(profile);
      checkProblem(t, 'error', await t.step(app, 'inspect'), 'Turnlilt couldn’t read this profile.');
      await t.quit(app);
      t.check('store-untouched', t.query(profile, 'SELECT count(*) AS tables FROM sqlite_master')[0]?.tables === 0,
        'nothing was written over the damaged store');
    },
  },

  'profile-in-use': {
    summary: 'A second copy on the same profile reports it and leaves the first one working.',
    async run(t) {
      const profile = t.profile('profile');
      const first = t.launch(profile);
      checkUsable(t, 'first-opens', await t.step(first, 'inspect'), false);
      const second = t.launch(profile);
      checkProblem(t, 'in-use', await t.step(second, 'inspect'), 'Another copy of Turnlilt is using this profile.');
      await t.quit(second);
      checkUsable(t, 'first-still-usable', await t.step(first, 'inspect'), false);
      await t.quit(first);
      t.checkStore('store-default', profile, { value: 0, revision: 0 });
    },
  },

  quit: {
    summary: 'Quit in the menu ends the process and releases the profile.',
    async run(t) {
      const profile = t.profile('profile');
      await t.quit(t.launch(profile));
      t.check('no-process-left', t.runningApps().length === 0, 'no process still uses the profile');
      const again = t.launch(profile);
      checkUsable(t, 'profile-released', await t.step(again, 'inspect'), false);
      await t.quit(again);
    },
  },

  'component-mismatch': {
    summary: 'An app linked to a core with another interface says so and opens nothing.',
    mismatched: true,
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile);
      checkProblem(t, 'mismatch', await t.step(app, 'inspect'), 'Turnlilt components don’t match. Rebuild the app.');
      await t.quit(app);
      t.check('profile-not-created', !t.exists(profile), 'the core was never opened');
    },
  },
};

// Each fault is patches/<name>.patch. It must make `journey` fail at exactly `check`. Every
// journey needs at least one.
export const FAULTS = {
  'on-by-default': { journey: 'launch', check: 'preference-off' },
  'dock-icon': { journey: 'launch', check: 'no-dock-icon' },
  'window-at-launch': { journey: 'launch', check: 'expected-windows' },
  'window-at-menu-level': { journey: 'launch', check: 'expected-windows' },
  'optimistic-checkmark': { journey: 'toggle', check: 'unchecked-until-saved' },
  'early-checkmark': { journey: 'toggle', check: 'unchecked-until-saved' },
  'preference-not-saved': { journey: 'toggle', check: 'store-saved' },
  'hidden-write-error': { journey: 'write-failure', check: 'error-shown' },
  'stored-failure': { journey: 'write-failure', check: 'failure-not-stored' },
  'stuck-retry': { journey: 'write-failure', check: 'retry-change-pending' },
  'usable-after-failed-open': { journey: 'profile-unusable', check: 'error-disables-action' },
  'usable-after-failed-read': { journey: 'profile-unreadable', check: 'error-disables-action' },
  'shared-profile': { journey: 'profile-in-use', check: 'in-use-shown' },
  'ignored-quit': { journey: 'quit', check: '01-process-ended' },
  'accepts-mismatched-core': { journey: 'component-mismatch', check: 'mismatch-shown' },
};
