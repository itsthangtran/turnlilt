# AudioRetention

Whether the raw meeting audio is kept for playback (**Keep Audio**), and how a note looks when audio is or isn’t available.

## Keep Audio
- A native pop-up in Settings: **Off** (default), **7 Days**, **30 Days**, **90 Days**, **Until Deleted**. Help text: “Notes and transcripts are always kept. Audio is kept only for playback.”
- Per-meeting override in the meeting menu: **Keep Audio for This Meeting** ▸ **Same as Settings (Off)**, then the same choices. It applies to the current recording; a resumed recording starts from the Settings value.
- Off means no raw recording is written to disk. Notes and transcripts never depend on this setting.

## Playback availability
| Treatment | Shown where the playback bar would be |
|---|---|
| Audio available | The playback bar, and “Audio kept until 14 Jan 2027.” in `app-caption` |
| Audio not retained | Info: “Audio wasn’t kept for this meeting. You can still read the transcript.” |
| Audio expired | Info: “Audio expired on 9 Jan 2027. You can still read the transcript.” |
| Audio deleted | Info: “Audio was deleted. You can still read the transcript.” |
| Audio unavailable | Warning: “Audio can’t be found. You can still read the transcript.” |
| Playback unavailable while saving | Progress: “Audio will be available after saving.” |

## Rules
- No playback bar, play button or scrubber unless audio can actually play. Never a disabled bar that looks usable.
- Timestamps stay links in every case: they move to that passage in the transcript (and play from there only when audio is available). Tooltip: “Go to 12:20” without audio, “Play from 12:20” with it.
- Calm, plain words: never “purged”, “retention policy” or file paths.

## Validation
Native: what happens to an expiry date when the clock or time zone changes. Participants: whether Off as the default is understood before the first meeting.
