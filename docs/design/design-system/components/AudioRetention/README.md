# AudioRetention

Whether the raw meeting audio is kept for playback (**Keep Audio**), and how a note looks when audio is or isn’t available.

## Keep Audio
- A native pop-up in Settings: **Off** (default), **7 Days**, **30 Days**, **90 Days**, **Until Deleted**. Help text: “Notes and transcripts are always kept. Audio is kept only for playback.”
- **Per recording:** chosen in the start summary before each recording (*MeetingLifecycle*), starting from the Settings value; Resume starts from Settings again. While recording, the pop-up is locked and the meeting menu shows it read-only (“Keep Audio · 30 Days”, “Set before each recording”).
- No retroactive changes: changing Settings, or a later recording’s choice, never changes audio already kept or not kept.
- Off means no raw audio is written to disk. Notes and transcripts never depend on this setting. Keep Audio being on is not proof that audio was kept: show “Audio available” only for audio verified on disk.

## Playback availability
| Treatment | Shown where the playback bar would be |
|---|---|
| Audio available | The playback bar, and “Audio kept until 14 Jan 2027.” in `app-caption` (recorded 15 Dec 2026, 30 Days) |
| Audio not retained | Info: “Audio wasn’t kept for this meeting. You can still read the transcript.” |
| Audio expired | Info: “Audio expired on 10 Dec 2026. You can still read the transcript.” (recorded 3 Dec 2026, 7 Days) |
| Audio deleted | Info: “Audio was deleted. You can still read the transcript.” |
| Audio unavailable | Warning: “Audio can’t be found. You can still read the transcript.” |
| Playback unavailable while saving | Progress: “Audio will be available after saving.” |

## Rules
- No playback bar, play button or scrubber unless audio can actually play. Never a disabled bar that looks usable.
- Timestamps stay links in every case: they move to that passage in the transcript (and play from there only when audio is available). Tooltip: “Go to 12:20” without audio, “Play from 12:20” with it.
- Calm, plain words: never “purged”, “retention policy” or file paths.

## Validation
Native: what happens to an expiry date when the clock or time zone changes. Participants: whether Off as the default is understood before the first meeting.
