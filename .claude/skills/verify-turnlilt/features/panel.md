# Captions panel

One floating panel shows what the call says above every app, without taking the keyboard: English while it is said, and
each finished sentence in Vietnamese. Scrolling up shows the whole meeting in both languages. An ordinary launch has no panel until a meeting starts. The argument
`--sample-meeting` with a separate `--profile` records a meeting with made-up sound and words through the real core, and
adds made-up translations and sharing signals. The menu says so.

## Sub-features

Any screen:

- `first-placement` proves the place at the top center, that nothing is saved without a move, and that the panel does not
  claim to be hidden from screen shares.
- `panel-grows` proves the designed height without a caption, with a short one and with two long ones, that the top
  left corner stays and that the panel is light and dark when it should be.
- `hide-and-show` proves Hide, Show and Stop in the menu, that a hidden panel stays off the screen when the meeting stops,
  and that Hide ends with the meeting.
- `saved-goes-away` proves that the panel says that the meeting was saved for 10 seconds, and then leaves by itself.
- `no-surprise-reveal` proves that a panel the user hid stays off the screen through captions, sharing, a meeting switch and
  opening Settings.
- `display-gone` proves that a panel whose display is not connected shows in full on another one, and that the choice stays.

Unlocked screen:

- `panel-controls` proves the names of the buttons for VoiceOver, that focus reveals them, and that Hide and Stop work in
  the panel.
- `captions-readable` proves that each translation shows whole, that the sentence before stays above it, and that
  English shows while it is said. The last two lines come without a pause, so it also proves that a caption does not
  wait for one.
- `captions-history` proves that scrolling up shows the meeting from its start with the right English under each
  sentence, that nothing moves while the call goes on, that the button counts and goes back, and that Hide and Stop end it.
- `captions-without-vietnamese` proves that the panel says when translation fails, that English and the recording go on,
  and that Vietnamese returns, also for what was said meanwhile.
- `captions-look` proves that text size and Show Vietnamese in Settings act on the visible panel, that the opacity is stored, and that all stay after a relaunch. A test of the panel holds that the opacity shows at once.
- `drag-and-relaunch` proves that a moved panel stays, is saved, comes back after a relaunch and never ends up off the
  screen.
- `position-write-failure` proves the message for a position that cannot be saved, and that the next move saves it.
- `answers-off` proves that no sentence has Find Answer while answers are off, that the switch in Settings asks nothing by
  itself, that one click then starts the search and the answer comes without another step, that Stop says what is known
  about the sending, and that another meeting needs its own click.
- `answer-card` proves that an answer shows its English, its meaning, what was checked and its sources, that a source that is gone is
  told, that Copy takes the English only, and that Close leaves the captions. It then chooses another project on the panel, and proves that
  the next answer looks in that one and that the note of the meeting moves to it.
- `answer-hidden-while-sharing` proves that the card leaves with the panel while the screen is shared, also when the answer comes
  then, that the menu never names the answer, that the title of its project item says only “Project” once the panel is gone, and
  that the answer is there afterwards. The list that this item opens still names the projects, and no journey reads it.
- `focus` proves that a fullscreen call stays active and keeps the keyboard while Turnlilt starts and its panel changes,
  moves, hides, shows and stops.
- `focus-returns` proves that the call gets the keyboard back when Settings closes, also when Settings was
  opened from another app, that the panel stays, and that a panel the user hid stays hidden when Settings closes. Settings that is
  already open comes to the call and does not pull the user out of it.

## How to get to it (user POV)

- Open Turnlilt with `--profile <empty folder> --sample-meeting`.
- Wait. The sample call says three lines and starts again after 44 seconds.
- Add a project from a code folder in the Library and turn on **Answers with Claude Code** in **Settings…**, then point at a sentence and click **Find Answer**. The answers are made up, and nothing is
  read or sent. Each question of a meeting shows another state: found, not certain, not found, signed out, and a slow one.
- Use **Start Sharing**, **Break Translation** and the other items under **Sample Data** in the menu.
- Point at the panel to see its buttons. Drag it by its background.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **Panel.** Run `apps/macos/scripts/verify.sh run first-placement panel-grows hide-and-show`.
- **Hiding.** Run `apps/macos/scripts/verify.sh run no-surprise-reveal hidden-while-shared display-gone`.
- **Answers.** Run `apps/macos/scripts/verify.sh run answers-off answer-card answer-hidden-while-sharing` with the screen unlocked.
- **Unlocked screen.** Run `apps/macos/scripts/verify.sh run @unlocked` and leave the Mac alone until it ends. The `focus`
  journeys fill the screen for a few seconds.
- **Proof.** No check reads the drawn text, so look at the pictures for cut or overlapping words. `panel-controls` has
  the buttons in Light and Dark. `panel-grows` has pictures of captions in Light and Dark.

## Gotchas

- Captions change by themselves. The harness ignores their text and height when it decides that the app is settled, so
  wait for a caption with `waitForText` or `waitForHeight`.
- While the panel shows a message, it does not offer the buttons for its look.
- VoiceOver announces messages, never captions. Only app tests cover that.
- Behind the lock no app can become active, so `never-active` proves something only on an unlocked screen.
- Move the pointer away from the top center of the screen before an unlocked run. Over the panel it would show the
  buttons, so the run exits 2 instead of starting.
- macOS can refuse when the harness switches between its own apps. That exits 2 and says nothing about Turnlilt.
- The harness never brings a window of Turnlilt to the front. `focus-returns` and `read-the-note` fail when Settings or the
  note does not get there by itself.
- `focus` and `focus-returns` keep the menu bar visible above the fullscreen call, for the test call's process only, because
  macOS lists no menu item while the bar is hidden. Usually it is hidden, and that case is a device check.
- `focus` sends letters to whichever window of the call has the keyboard. They are not real key presses, which need a
  permission that Turnlilt Verify does not have.
- Only the sample meeting can switch to another one. No journey covers the question before the captions show during a share, and
  the one before leaving a meeting. App tests do.
- An app test proves that Hide and Stop stay away with **Keyboard navigation** on. A journey cannot turn that on for one app.
- `captions-history`, `captions-without-vietnamese` and `focus` move the pointer over the panel for a moment to scroll there.
- A move is made through the Accessibility API, not with a mouse. A press is not a mouse click.
- Not covered: a real screen share, unplugging a display, a camera display, VoiceOver itself, Full Keyboard Access, and
  Increase Contrast, Reduce Motion and Reduce Transparency switched on in the system.
