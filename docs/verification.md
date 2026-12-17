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

## Meeting journey checks

Use [UX-01 through UX-16](product-design.md#acceptance-scenarios) for the signed rehearsal. Run these cases in the owning backlog item first. A missing device, permission or provider is not a pass.

| Boundary | Exercise | Required evidence |
| --- | --- | --- |
| Entry | Ignore a one-minute notification, start from a recurring event, deny calendar access and start manually. Remove the remembered Folder, then the Space. | No automatic join or recording. One click for valid settings. No Folder is visible on deletion. Missing Space blocks capture. |
| Capture | Compare Off, a per-session override, all three expiry intervals and Until Deleted with a controlled clock and restart. | No raw file when Off. Only due media expires. Report deletion failures. Transcript navigation survives without playback. |
| Visibility | Try camera and fallback placement, drag, reconnect, cover Live, place it beside the call, then share. Test both manual and detected Hide and a conflicting shortcut. | Check the receiver’s view. No duplicate reply or manual reveal. Record detection misses. Status and Stop remain accessible with a crowded menu bar. The mic meter rests in silence. |
| Stop | Stop while hidden and visible. Hover and focus Saved. Interrupt a write. | No unsolicited window. Only successful saves time out after 10 active seconds. Errors persist. Library opens before summary. |
| Continuation | Resume an older note and switch Folders. Repeat clicks, inject a failed transition, revoke access, reuse offsets and deliver late work. | One active capture at most. Distinct sessions, fresh grants, explicit gaps, correct audio and summary sources. No cross-Space continuation or stale publication. |
| Ask | Try Live, a moved note, Folder, Space and unscoped Home. Deny access, revoke during dispatch and invalidate citations before display. | No unauthorized retrieval or send. No implicit Home scope, live grant reuse, cross-Space citation or project write. Verify refusal without evidence and source revision on success. |

## Evidence for review

Record the item ID, build revision, environment, anonymized fixture ID, expected outcome, observed result and verdict. Include measurements with units and the pre-agreed limit. Separate replay, hardware and provider runs. Mark unavailable checks **not run** and name the blocker. Link the sanitized result from the phase. Keep longer reports under `plans/reports/`.

Use synthetic inputs or explicit consent. Keep raw recordings, transcript samples, repository excerpts, secrets and identifying screenshots out of reports. A failed privacy or integrity check blocks acceptance. Disable the affected path, preserve recoverable data and repeat the failed scenario before review.
