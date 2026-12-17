# NativeControls

Native macOS controls as they appear with Turnlilt tokens, in every state. They are references, not redesigns.

## Covered
Primary and default buttons, pop-up button, text field (with error), toggle, checkbox, search field, token field, keyboard shortcut keycaps. States: default, hover, pressed, focused, disabled.

## Rules
- Always use the native control; only labels, layout and the accent (`accent-fill`) come from Turnlilt.
- **Shape follows place.** Buttons in content (cards, inline messages, popovers, sheets, settings pages) are the native push button: 22pt, `radius-m`; a plain text button (Dismiss, Copy, Close) is 24pt. The window’s toolbar row (the row under a note’s title: Notes / Transcript, the folder pull-down, the recording capsule or Resume) uses 28pt capsules on `bg-subtle`, 12pt Medium, so every control in it shares one height. Floating bars (recording capsule, playback, ask field) are capsules too.
- One primary button per view.
- Field errors sit under the field: `xmark.octagon`, the problem and the fix (“Can’t contain spaces. Try orders-v2.”).
- Labels in Title Case on buttons, sentence case on checkboxes and help text.
- A button that opens another window, view or app ends with an ellipsis (“Open System Settings…”, “Edit Folders…”), as in menus.

## Don’t
Custom-drawn toggles or segmented controls, custom-drawn pill buttons outside the toolbar row and the floating bars (a native control that macOS itself draws as a capsule is fine), mixing control heights in one row, tiny icon-only buttons.
