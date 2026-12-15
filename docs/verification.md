# Verification guide

Match the evidence to the claim. A passing replay does not establish that a window preserves focus or that an adapter sent only approved data.

| Claim | Smallest credible check | Failure signal |
| --- | --- | --- |
| Session and disclosure boundaries hold | Order Start, revocation, Stop, source events and late completions deterministically. Inspect outbound field names, destination and generation at dispatch. | Any unauthorized send, stale publication or cross-session read. |
| The recording survives interruption | In a scratch profile, interrupt a write and reopen. Compare the last committed offset with transcript and media. Repeat without retention. | Hidden gap, automatic restart, raw file without retention or another session's audio. |
| The panel leaves the call usable | On a signed two-display build, keep typing in the focused call while cards change. Hide, unplug, reconnect and stop. | Lost input, focus change, unreachable Stop or unexpected reveal. |
| Suggestions help | Use the [replay protocol](agent-evaluation.md#replay-protocol), then a consented live run. | A safety violation, missing acceptance limits or a missed limit. |
| The response can be spoken and trusted | Run the [read-aloud and project tests](agent-evaluation.md#speaking-and-project-continuity) with different styles and source states. | Forced scrolling, altered meaning, a stale decision or a cross-project citation. |
| Review is faithful | Reopen distinct meetings, seek to labeled utterances and cancel summary regeneration. | Wrong source, incorrect language or loss of the last complete revision. |

## Evidence for review

Record the item ID, build revision, environment, anonymized fixture ID, expected outcome, observed result and verdict. Include measurements with units and the pre-agreed limit. Separate replay, hardware and provider runs. Mark unavailable checks **not run** and name the blocker. Link the sanitized result from the phase; keep longer reports under `plans/reports/`.

Use synthetic inputs or explicit consent. Keep raw recordings, transcript samples, repository excerpts, secrets and identifying screenshots out of reports. A failed privacy or integrity check blocks acceptance. Disable the affected path, preserve recoverable data and repeat the failed scenario before review.
