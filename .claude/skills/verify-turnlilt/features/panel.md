# Suggestions panel

One floating panel shows the current reply above every app, without taking the keyboard. An ordinary launch has no panel,
because an ordinary launch cannot record yet. The argument `--sample-meeting` with a separate `--profile` records a meeting
with made-up sound through the real core, and shows made-up replies and sharing signals. The menu says so.

## Sub-features

Any screen:

- `first-placement` proves the place at the top center, that nothing is saved without a move, and that the panel does not
  claim to be hidden from screen shares.
- `panel-grows` proves the designed height for replies of one and three sentences, that the top left corner stays and that
  the panel is light and dark when it should be.
- `hide-and-show` proves Hide, Show and Stop in the menu, and that Hide ends with the meeting.
- `saved-goes-away` proves that the panel says that the meeting was saved for 10 seconds, and then leaves by itself.
- `no-surprise-reveal` proves that a panel the user hid stays off the screen through replies, sharing, a meeting switch and
  opening Settings.
- `sharing-hides` proves that sharing hides the panel without a fade, Show only asks, a warning that no longer applies closes, and the
  panel returns after the last share only if the user did not hide it.
- `display-gone` proves that a panel whose display is not connected shows in full on another one, and that the choice stays.

Unlocked screen:

- `panel-controls` proves the names of Hide and Stop for VoiceOver, that focus reveals them, and that both work in the
  panel.
- `readable-samples` proves that VoiceOver reads every sentence whole and in order.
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
- Use **Next Reply**, **Start Sharing** and the other items under **Sample Data** in the menu.
- Point at the panel to see **Hide** and **Stop**. Drag it by its background.

## Driving it with verify.sh

Preconditions: the baseline in the [index](README.md).

- **Panel.** Run `apps/macos/scripts/verify.sh run first-placement panel-grows hide-and-show`.
- **Hiding.** Run `apps/macos/scripts/verify.sh run no-surprise-reveal sharing-hides display-gone`.
- **Unlocked screen.** Run `apps/macos/scripts/verify.sh run @unlocked` and leave the Mac alone until it ends. The `focus`
  journeys fill the screen for a few seconds.
- **Faults.** Run `apps/macos/scripts/verify.sh faults first-placement panel-grows hide-and-show no-surprise-reveal` and
  `apps/macos/scripts/verify.sh faults sharing-hides display-gone saved-goes-away`. A journey name stands for all of its faults.
- **Proof.** No check reads the drawn text, so look at the pictures for cut or overlapping words. `panel-controls` has
  Hide and Stop in Light and Dark. `panel-grows` has pictures of every reply in Light and Dark. `sharing-hides` has one of the warning.

## Gotchas

- Behind the lock no app can become active, so `never-active` proves something only on an unlocked screen.
- Move the pointer away from the top center of the screen before an unlocked run. Over the panel it would show the
  buttons, so the run exits 2 instead of starting.
- macOS can refuse when the harness switches between its own apps or brings Settings to the front. That exits 2 and says
  nothing about Turnlilt.
- macOS does not bring Settings to the front when the menu item is pressed through the Accessibility API, which is not a
  user's click. `focus-returns` activates Turnlilt itself, so it proves where
  the keyboard goes when Settings closes, not that a click on Settings… brings the window to the front.
- `focus` and `focus-returns` keep the menu bar visible above the fullscreen call, for the test call's process only, because
  macOS lists no menu item while the bar is hidden. Usually it is hidden, and that case is a device check.
- `focus` sends letters to whichever window of the call has the keyboard. They are not real key presses, which need a
  permission that Turnlilt Verify does not have.
- Return and Escape in the warning are pressed in an app test only.
- A move is made through the Accessibility API, not with a mouse. A press is not a mouse click.
- Not covered: a real screen share, unplugging a display, a camera display, VoiceOver itself, Full Keyboard Access, and
  Increase Contrast, Reduce Motion and Reduce Transparency switched on in the system.
