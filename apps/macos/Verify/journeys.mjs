// The journeys: what a user does, and what must be true afterwards. Each check has a stable ID,
// and the first failed check ends its journey. `t` is the Journey object from verify.mjs.

const TOGGLE = 'Keep Suggestions Floating';
const QUIT = 'Quit Turnlilt';

// With SLOW_VIEW planted, a write takes over two seconds, and longer on a busy Mac. Any state seen
// sooner than this after the change starts is from before the core confirmed.
const UNCONFIRMED_MS = 500;
const SLOW_VIEW = `CREATE VIEW verify_slow AS WITH RECURSIVE c(n) AS
  (SELECT 1 UNION ALL SELECT n + 1 FROM c WHERE n < 20000000) SELECT count(*) AS n FROM c;`;
const SLOW_WRITE = `${SLOW_VIEW}
  CREATE TRIGGER verify_write BEFORE UPDATE ON preferences BEGIN SELECT n FROM verify_slow; END;`;
const FAILED_WRITE = `${SLOW_VIEW}
  CREATE TRIGGER verify_write BEFORE UPDATE ON preferences
  BEGIN SELECT n FROM verify_slow; SELECT RAISE(ABORT, 'planted'); END;`;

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

/** Lets the app create a store, then plants SQL in it while the app is closed. */
async function plantedStore(t, sql) {
  const profile = t.profile('profile');
  await t.quit(t.launch(profile));
  t.plant(profile, sql);
  return profile;
}

export const JOURNEYS = {
  launch: {
    summary: 'A new profile opens with the preference off.',
    async run(t) {
      const profile = t.profile('profile');
      const app = t.launch(profile);
      const seen = await t.step(app, 'inspect');
      t.check('status-item', seen.statusTitle === 'Turnlilt', 'the menu bar shows Turnlilt');
      t.check('menu-items', seen.menu.map((item) => item.title).join('\n') === `${TOGGLE}\n${QUIT}`,
        'the menu has the preference and Quit, and nothing else');
      checkUsable(t, 'preference-off', seen, false);
      await t.quit(app);
      t.checkStore('store-default', profile, { value: 0, revision: 0 });
    },
  },

  toggle: {
    summary: 'The checkmark waits for the core, is saved, and survives a relaunch.',
    async run(t) {
      const profile = await plantedStore(t, SLOW_WRITE);
      const app = t.launch(profile);
      const { samples, settled } = await t.step(app, 'toggle');
      const started = samples.find((sample) => toggle(sample.items).enabled === false);
      t.check('change-pending', started !== undefined, 'the preference is disabled while it is being saved');
      t.check('unchecked-until-confirmed', samples.filter((sample) => sample.ms < started.ms + UNCONFIRMED_MS)
        .every((sample) => toggle(sample.items).checked === false), 'the checkmark waits for the core');
      checkUsable(t, 'checked-after-confirm', { menu: samples.at(-1).items, settled }, true);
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
    summary: 'A failed save shows the error and keeps the old value.',
    async run(t) {
      const profile = await plantedStore(t, FAILED_WRITE);
      const app = t.launch(profile);
      const { samples } = await t.step(app, 'toggle');
      const seen = await t.step(app, 'inspect');
      t.check('error-shown', shows(seen.menu, 'Couldn’t save this preference. Try again.'), 'the menu shows the save error');
      t.check('old-value-kept', [...samples.map((sample) => sample.items), seen.menu].every((items) => toggle(items).checked === false),
        'the preference never shows as on');
      t.check('retry-possible', toggle(seen.menu).enabled === true, 'the preference can be tried again');
      await t.quit(app);
      t.checkStore('store-unchanged', profile, { value: 0, revision: 0 });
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
      t.check('no-process-left', t.processesUsing(profile).length === 0, 'no process still uses the profile');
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

// Each fault is patches/<name>.patch. It must make `journey` fail at exactly `check`.
export const FAULTS = {
  'optimistic-checkmark': { journey: 'toggle', check: 'unchecked-until-confirmed' },
  'preference-not-saved': { journey: 'toggle', check: 'store-saved' },
  'hidden-write-error': { journey: 'write-failure', check: 'error-shown' },
  'accepts-mismatched-core': { journey: 'component-mismatch', check: 'mismatch-shown' },
};
