# Motion

Motion explains a change and never competes with reading. Motion is not a token family here; use these values.

| Name | Duration | Easing | Use |
|---|---|---|---|
| `motion-instant` | 0 ms | — | Status changes; Reduce Motion replacements |
| `motion-fast` | 120 ms | ease-out | Native hover and press, disclosure chevron |
| `motion-standard` | 200 ms | ease-in-out | Disclosure open and close, sheet content |
| `motion-reply-out` | 80 ms | ease-in | Old reply fades out |
| `motion-reply-in` | 160 ms | ease-out | New reply fades in |

**Replacing a reply:** fade the old one out (`motion-reply-out`), resize the panel instantly from its top edge, fade the new one in (`motion-reply-in`). No sliding, scaling, blurring or staggering.

**Instant, always:** panel moves between displays, status glyph and word changes, anything during Stop. Nothing in the panel changes while the user reviews an earlier reply. The menu bar recording dot never pulses or blinks.

**Reduce Motion:** every movement becomes instant; reply replacement keeps one 100 ms crossfade so the change is still noticed.
