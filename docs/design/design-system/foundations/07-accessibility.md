# Accessibility

The product exists to help people read and speak under pressure; these are requirements, not extras.

| Area | Requirement |
|---|---|
| Contrast | The floors in *Color*: spoken text 7:1 in every appearance. |
| Increase Contrast | Use its token values; the panel and floating surfaces get a solid outline. |
| Reduce Transparency | Reading surfaces are already opaque; the sidebar falls back to `bg-sidebar`. |
| Liquid Glass setting (macOS 27) | Chrome must stay legible from clear to tinted; reading surfaces never change with it. |
| Reduce Motion | See *Motion*, including the microphone level. |
| Text size | Live reading sizes S–XL; app text follows system text-size settings. Shared controls (capsule, sheets, token fields, pop-ups) grow with the text and wrap labels before truncating. Nothing breaks at XL. |
| Without color | Every state has a shape and words (*Iconography*, *InlineMessage*, *RecordingStatus*). |
| Recording is always knowable | Whenever capture is on, the menu bar status item says so by shape and by its label, even with suggestions hidden and every window closed or minimized. **Stop Meeting** is always in the menu bar menu. |
| Keyboard | Every action reachable without a pointer, including Stop Meeting, Hide and Show Suggestions, Show Anyway, Switch Meeting, feedback and both privacy reviews. Destructive or exposing choices (Show Anyway, Switch Meeting, Allow, Send) are never the default button. Native focus rings on native views; `focus-ring`, 3pt outside the shape, on custom views. |
| Assistive technology | Every glyph and icon-only control has a text label. Decorative marks (sentence numbers, the turn dash) are hidden; text reads in visual order. A new reply is announced once, complete; a reply that only moves (docked, floating, restored after Show) is not announced again. Status changes are announced once (“Recording stopped. Saving the note.”, “Microphone disconnected. Recording continues with system audio.”). |
| Microphone level | Exposed as “Microphone on, [device]”, with no value changes announced. It is never the only sign that recording is on. |
| 1× displays | Size M keeps the opener at 22pt; status glyphs use their optical size below 12pt. Check the menu bar glyph at 1× (verify). |
