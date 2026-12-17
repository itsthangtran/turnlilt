# Motion

Motion explains a change and never competes with reading. Motion is not a token family here; use these values.

| Name | Duration | Easing | Use |
|---|---|---|---|
| `motion-instant` | 0 ms | — | Status changes; Reduce Motion replacements |
| `motion-fast` | 120 ms | ease-out | Native hover and press, disclosure chevron |
| `motion-standard` | 200 ms | ease-in-out | Disclosure open and close, sheet content |
| `motion-reply-out` | 80 ms | ease-in | Old reply fades out |
| `motion-reply-in` | 160 ms | ease-out | New reply fades in |

**Replacing a reply:** only on a meaningful change in relevance (*Live panel*). Fade the old one out (`motion-reply-out`), resize the panel instantly from its top edge, fade the new one in (`motion-reply-in`). No sliding, scaling, blurring, staggering, typing or per-word animation. A reply removed without a replacement fades out the same way.

**Hide and Show Suggestions:** the panel closes and opens with the system window transition; the Live tab swaps its content instantly. Nothing animates to draw the eye back. Moving a reply between floating and docked, or restoring it after Show, shows it in place: no replacement crossfade and no new announcement.

**Microphone level:** the only continuously moving element, and only because it reports real input. It follows the measured level with short smoothing (rise about 50 ms, fall about 150 ms; verify in a native build) and holds still at its floor in silence. It never idles, breathes or simulates activity.

**Instant, always:** panel moves between displays, status glyph and word changes, anything during Stop and saving. The menu bar mark never changes, pulses or blinks; nothing anywhere pulses.

**Reduce Motion:** every movement becomes instant; reply replacement keeps one 100 ms crossfade so the change is still noticed. The microphone level updates in steps at most four times a second, without easing.
