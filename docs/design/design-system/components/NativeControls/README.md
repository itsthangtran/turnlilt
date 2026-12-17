# NativeControls

Native macOS controls as they appear with Turnlilt tokens, in every state. They are references, not redesigns.

## Covered
Primary and default buttons, pop-up button (including an inherited first item), text field (with error), toggle, checkbox, toggle button (on/off, for Useful and Incorrect), search field, token field, keyboard shortcut keycaps. States: default, hover, pressed, focused, disabled.

## Rules
- Always use the native control; only labels, layout and the accent (`accent-fill`) come from Turnlilt.
- **Shape follows place.** Buttons in content (cards, inline messages, popovers, sheets, settings pages) are the native push button: 22pt, `radius-m`; a plain text button (Dismiss, Copy, Close) is 24pt. The window’s toolbar row (the row under a note’s title: Notes / Transcript, the folder pull-down, the recording capsule or Resume) uses 28pt capsules on `bg-subtle`, 12pt Medium, so every control in it shares one height. Floating bars (recording capsule, playback, ask field) are capsules too.
- One primary button per view.
- Field errors sit under the field: `xmark.octagon`, the problem and the fix (“A folder named Hiring already exists. Choose another name.”). Hotwords may contain spaces; a duplicate hotword is a warning, not an error.
- Labels in Title Case on buttons, sentence case on checkboxes and help text.
- A button that opens another window, view or app ends with an ellipsis (“Open System Settings…”, “Edit Folders…”), as in menus.

## Patterns built from these
- **Recording capsule** (*RecordingStatus*): microphone level, meeting menu, Stop Meeting.
- **Keep Audio** pop-up and its per-meeting override (*AudioRetention*).
- **Inherited values** in pop-ups and token fields, and **Restore Personal Settings** (*PreferenceInheritance*).
- **Useful / Incorrect** toggle buttons (*SuggestionFeedback*).
- **Privacy review** sheet: **Use On-Device Only** is the default button (*PrivacyDisclosure*).
- **Hide Suggestions / Show Suggestions:** one menu item and one button whose title swaps; never a checkbox labeled “Hidden”.
- Controls grow with the system text size; labels wrap before they truncate.

## Don’t
Custom-drawn toggles or segmented controls, custom-drawn pill buttons outside the toolbar row and the floating bars (a native control that macOS itself draws as a capsule is fine), mixing control heights in one row, tiny icon-only buttons.
