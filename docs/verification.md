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

Use [UX-01 through UX-24](product-design.md#acceptance-scenarios) for the signed rehearsal. Run these cases in the owning backlog item first. A missing device, permission or provider is not a pass.

| Boundary | Exercise | Required evidence |
| --- | --- | --- |
| Entry | Ignore a one-minute notification, start from a recurring event, deny calendar access and start manually. Remove the remembered Folder, then the Space. | No automatic join or recording. One click for valid settings. No Folder is visible on deletion. Missing Space blocks capture. |
| Capture | Compare Off, a per-session override, all three expiry intervals and Until Deleted with a controlled clock and restart. | No raw file when Off. Only due media expires. Report deletion failures. Transcript navigation survives without playback. |
| Visibility | Try camera and fallback placement, drag, reconnect, cover Live, place it beside the call, then share. Test both manual and detected Hide and a conflicting shortcut. | Check the receiver’s view. No duplicate reply or manual reveal. Record detection misses. Status and Stop remain accessible with a crowded menu bar. The mic meter rests in silence. |
| Stop | Stop while hidden and visible. Hover and focus Saved. Interrupt a write. | No unsolicited window. Only successful saves time out after 10 active seconds. Errors persist. Library opens before summary. |
| Continuation | Resume an older note and switch Folders. Repeat clicks, inject a failed transition, revoke access, reuse offsets and deliver late work. | One active capture at most. Distinct sessions, fresh grants, explicit gaps, correct audio and summary sources. No cross-Space continuation or stale publication. |
| Ask | Try Live, a moved note, Folder, Space and unscoped Home. Deny access, revoke during dispatch and invalidate citations before display. | No unauthorized retrieval or send. No implicit Home scope, live grant reuse, cross-Space citation or project write. Verify refusal without evidence and source revision on success. |

### Interaction checks

| Scenario | Exercise | Pass condition |
| --- | --- | --- |
| UX-17 | Share with a synthetic reply. Cancel, confirm, Hide, Show, change shares and deliver a late confirmation. Switch meetings while sharing. | Inspect the receiver’s view and record detection limits by app and sharing mode. No manual reveal, stale exception or persistent override. Confirm participants understand that others may see the reply. |
| UX-18 | Place Live beside the call. Toggle floating, cover Live, drag, reconnect and restart. Repeat under manual Hide and automatic protection. | Preference and position survive restart. Zero visible suggestions when hidden, otherwise one eligible current reply. No focus loss or duplicate arrival. |
| UX-19 | Compare one event across notification, menu and Home. Remove a Folder, Space or input. Deny permission, double-click and activate two entries together. | Identical displayed and applied settings, including destination and retention. No silent fallback. At most one capture. Selecting the active occurrence opens its note. |
| UX-20 | Dismiss, block B, then try a valid cross-Space switch. Inject Stop during transition, a partial save, failed write, lost B permission and a late result from A. | Before cutoff, blocked B leaves A visibly recording with Stop. After cutoff, failures leave B stopped with accurate recovery status. On success, require distinct notes, fresh permissions, no overlap and no leaked state. |

For UX-20 record the elapsed time from Stop A to B’s first accepted frame using one monotonic clock. Report the gap separately from summary and inference timing. Check that B never opens an input before A closes and commits. Do not claim gapless switching.

## Sources and disclosure

Use isolated synthetic sources and a controlled destination. Keep raw text out of reports. Record the event order and pass or fail per boundary. A simulated transport does not establish provider behavior.

| Case | Exercise | Required result |
| --- | --- | --- |
| UX-21 · K01 | Add a document and two checkouts offline. Include an escaping symlink, secrets, dependencies, an unsupported file and an unreadable path. Start while preparing. | Zero configuration after OS access, network calls, repository writes or Start waits. Show partial coverage. Removal during refresh prevents republishing removed entries. |
| UX-22 · K02, K03 | Pair docs saying three retries with disabled local defaults. Change branch, edit an uncommitted file and revoke access during lookup. Ask for the test and deployed value. | Cite exact permitted revisions or abstain. No production claim, cross-project hit, stale card or retroactive citation change. Compare [retrieval paths](agent-evaluation.md#project-evidence-comparison). |
| UX-23 · S08, ASK1 | Cancel in review and between approval and handoff. Stop local work, interrupt dispatch, time out after confirmed send, then deliver late results. | No transmission before approval or after cancellation. Compare copy to independent transport evidence. Unknown is not unsent. No late publication, automatic retry or promise of deletion. |
| UX-24 · S08, ASK1, ASK2 | Compare the displayed fields to each actual send. Try a new destination, revoked grant, different Folder, resumed session and follow-up. Include hidden text in a derived query. | Every send has the current purpose, destination, field and source authority. No raw code, private fields or derived leaks. Recheck before publication. No inherited grant. |

## Evidence for review

Record the item ID, build revision, environment, anonymized fixture ID, expected outcome, observed result and verdict. Include measurements with units and the pre-agreed limit. Separate replay, hardware and provider runs. Mark unavailable checks **not run** and name the blocker. Link the sanitized result from the phase. Keep longer reports under `plans/reports/`.

Use synthetic inputs or explicit consent. Keep raw recordings, transcript samples, repository excerpts, secrets and identifying screenshots out of reports. A failed privacy or integrity check blocks acceptance. Disable the affected path, preserve recoverable data and repeat the failed scenario before review.
