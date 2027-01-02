// The file of `try --actions`: a JSON list that acts on the sample meeting. Each entry is "inspect",
// "quit" or one action of the driver's `act` step, so consecutive actions make one step.

/** The fields that each action needs. Those of the focus step and `save` are not offered. */
const ACTIONS = {
  menu: ['title'], button: ['title'], copies: ['title'], focusButton: ['title'], scroll: ['y'], move: ['x', 'y'],
  pickInPanel: ['title', 'path'], press: ['window', 'title'], pick: ['window', 'title', 'path'], pickInRow: ['window', 'title', 'path'],
  offers: ['window', 'title', 'path'], write: ['window', 'title', 'path'], return: [], closeSettings: [],
  inFront: ['title'], inView: ['window', 'title'], modifiers: ['title'], key: ['title'], shortcut: ['title'],
  waitFor: ['title'], waitForNoPanel: [], waitForHeight: ['y'], waitForText: ['title'], waitForButton: ['title'],
  waitForWords: ['window', 'title'], waitForSeconds: ['y'],
  capture: ['title'], captureSettings: ['title'], captureNote: ['title'], captureLibrary: ['title'],
};

/** The buttons of the note that lead to its save dialog, which can write among the user's own files. */
const FILE_DIALOG = new Set(['Export…', 'Save']);
const PRESSES = new Set(['button', 'copies', 'focusButton', 'press', 'pick', 'pickInRow']);

/** What works on a locked screen, where the driver sees the menu and the size of a window only. */
const ANY_SCREEN = new Set(['menu', 'shortcut', 'waitFor', 'waitForNoPanel', 'waitForHeight', 'waitForSeconds']);

const VALID = `valid entries are "inspect", "quit" and {"do": …} with one of: ${Object.keys(ACTIONS).join(', ')}`;

const isText = (value) => typeof value === 'string' && value !== '';
const FIELDS = {
  title: isText,
  window: isText,
  path: (value) => Array.isArray(value) && value.length > 0 && value.every(isText),
  x: Number.isFinite,
  y: Number.isFinite,
};

function checkAction(action, where) {
  const name = action?.do;
  if (typeof name !== 'string' || !Object.hasOwn(ACTIONS, name)) throw new Error(`${where} is not an entry; ${VALID}`);
  const fields = ACTIONS[name];
  const wrong = [
    ...fields.filter((field) => !FIELDS[field](action[field])),
    ...Object.keys(action).filter((field) => field !== 'do' && !fields.includes(field)),
  ];
  if (wrong.length) {
    throw new Error(`${where}: "${name}" takes ${fields.join(', ') || 'no field'}; wrong or missing: ${wrong.join(', ')}`);
  }
  // It names the picture.
  if (name.startsWith('capture') && !/^[\w-]+$/.test(action.title)) {
    throw new Error(`${where}: the title of "${name}" names a picture, so use letters, digits, - and _ only`);
  }
  if (PRESSES.has(name) && FILE_DIALOG.has(action.title)) {
    throw new Error(`${where}: "${action.title}" leads to a file dialog, which can write among your own files; `
      + 'run the journey note-export to check the export');
  }
  if (name === 'menu' && action.title === 'Quit Turnlilt') throw new Error(`${where}: write "quit" to quit`);
}

/** The steps of the driver that a file asks for. Throws an Error that says what is wrong. */
export function parseActions(text) {
  let entries;
  try {
    entries = JSON.parse(text);
  } catch (error) {
    throw new Error(`the file is not JSON: ${error.message}`);
  }
  if (!Array.isArray(entries) || !entries.length) throw new Error(`the file must hold a list that is not empty; ${VALID}`);
  const steps = [];
  entries.forEach((entry, index) => {
    const where = `entry ${index + 1}`;
    if (steps.at(-1)?.name === 'quit') throw new Error(`${where}: nothing can follow "quit"`);
    if (entry === 'inspect' || entry === 'quit') {
      steps.push({ name: entry });
      return;
    }
    checkAction(entry, where);
    if (steps.at(-1)?.name !== 'act') steps.push({ name: 'act', actions: [] });
    steps.at(-1).actions.push(entry);
  });
  return steps;
}

/** The names of the actions that need an unlocked screen. */
export const needsUnlocked = (steps) =>
  [...new Set(steps.flatMap(({ actions = [] }) => actions.map((action) => action.do)))].filter((name) => !ANY_SCREEN.has(name));
