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
- `hide-and-show` proves Hide, Show and Stop in the menu, and that Hide ends with the meeting.
- `saved-goes-away` proves that the panel says that the meeting was saved for 10 seconds, and then leaves by itself.
- `no-surprise-reveal` proves that a panel the user hid stays off the screen through captions, sharing, a meeting switch and
  opening Settings.
- `sharing-hides` proves that sharing hides the panel without a fade, Show only asks, a warning that no longer applies closes, and the
  panel returns after the last share only if the user did not hide it.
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
- `captions-look` proves that text size, opacity and Show Vietnamese work in the panel and stay after a relaunch.
- `drag-and-relaunch` proves that a moved panel stays, is saved, comes back after a relaunch and never ends up off the
  screen.
- `sharing-warning` proves that Cancel is the default, and Cancel, Show and that Hide outranks a confirmation.
- `leave-meeting` proves that a switch asks first, that Keep Recording is the default and changes nothing, and
  that the other meeting records after the confirmation.
- `second-share` proves that a confirmation ends with its share or meeting.
- `position-write-failure` proves the message for a position that cannot be saved, and that the next move saves it.
- `focus` proves that a fullscreen call stays active and keeps the keyboard while Turnlilt starts and its panel changes,
  moves, hides, shows and stops.
- `focus-returns` proves that the call gets the keyboard back when the warning or Settings closes, also when Settings was
  opened from another app, that the panel stays, and that a panel the user hid stays hidden when Settings closes. Settings that is
  already open comes to the call and does not pull the user out of it.

## How to get to it (user POV)

- Open Turnlilt with `--profile <empty folder> --sample-meeting`.
- Wait. The sample call says three lines and starts again after 44 seconds.
- Use **Start Sharing**, **Break Translation** and the other items under **Sample Data** in the menu.
- Point at the panel to see its buttons. Drag it by its background.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **Panel.** Run `apps/macos/scripts/verify.sh run first-placement panel-grows hide-and-show`.
- **Hiding.** Run `apps/macos/scripts/verify.sh run no-surprise-reveal sharing-hides display-gone`.
- **Unlocked screen.** Run `apps/macos/scripts/verify.sh run @unlocked` and leave the Mac alone until it ends. The `focus`
  journeys fill the screen for a few seconds.
- **Faults.** Run `apps/macos/scripts/verify.sh faults first-placement panel-grows hide-and-show no-surprise-reveal` and
  `apps/macos/scripts/verify.sh faults sharing-hides display-gone saved-goes-away`. A journey name stands for all of its faults.
- **Proof.** No check reads the drawn text, so look at the pictures for cut or overlapping words. `panel-controls` has
  the buttons in Light and Dark. `panel-grows` has pictures of captions in Light and Dark. `sharing-hides` has one of the warning.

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
- Return and Escape in the warning are pressed in an app test only.
- An app test proves that Hide and Stop stay away with **Keyboard navigation** on. A journey cannot turn that on for one app.
- `captions-history`, `captions-without-vietnamese` and `focus` move the pointer over the panel for a moment to scroll there.
- A move is made through the Accessibility API, not with a mouse. A press is not a mouse click.
- Not covered: a real screen share, unplugging a display, a camera display, VoiceOver itself, Full Keyboard Access, and
  Increase Contrast, Reduce Motion and Reduce Transparency switched on in the system.
