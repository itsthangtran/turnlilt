# Session lifecycle

**Built,** except where a line says otherwise. Resume, a Folder switch and Switch Meeting work in the core. The app offers no Resume and no Folder switch, and only the sample meeting offers Switch Meeting. Nothing sends text, so the rules about grants wait.

The Rust session coordinator owns transitions, cutoff and publication. In these sequences, UI and Capture communicate through the [native boundary](platform-boundary.md#state-and-effects). Store is a Rust service. Device results do not change state until the core accepts their operation and generation. Frames use the separate [audio path](platform-boundary.md#audio-data-path).

```mermaid
stateDiagram-v2
  [*] --> Preparing: Start
  Preparing --> Recording: capture ready
  Preparing --> Failed: cannot start
  Preparing --> Stopping: user stops
  Recording --> Stopping: Stop or unrecoverable capture fault
  Stopping --> Cancelled: stopped before capture
  Stopping --> Saved: local drain, last words and final commit
  Stopping --> WordsMissing: all audio saved, some words missing
  Stopping --> Recoverable: interrupted with a committed prefix
  Stopping --> Failed: no recoverable data
```

Saving is the user-visible part of Stopping after inputs close or their [close deadline](#ordering-and-failure-rules) passes. Saved requires a complete local commit of all accepted audio and a transcript that reaches the cutoffs. If all audio is committed and finalized, but speech ended incomplete or late or left out [one second or more](#missing-words) of a source, the meeting is WordsMissing. That is neither Saved nor incomplete. Tell the user, also after a restart, and say whether the audio was kept. NothingTranscribed is a special case of WordsMissing: Keep Audio was off, speech was left out and not one word was stored, so nothing of the content is there. The disk did not fail. A quiet meeting with a working engine is Saved. Like WordsMissing, it is final, lets a pending switch go ahead, and its note can be resumed. If no speech engine or model is available, say so before Start. An interrupted or incomplete capture with committed data is Recoverable, not a clean save. Once marked incomplete, a meeting never becomes complete again. A crash with no committed data cannot promise recovery. Stop never reopens the same session.

## Start Meeting

```mermaid
sequenceDiagram
  participant UI as Start entry
  participant Session
  participant Store
  participant Capture
  UI->>Session: Explicit Start
  Session->>Session: Resolve scope and check permissions
  alt Blocked
    Session-->>UI: Explain without recording
  else Valid
    Session->>Store: Persist setup and ready revisions
    Store-->>Session: Commit result
    opt Committed and not cancelled
      Session->>Capture: Open selected inputs
      Capture-->>Session: Ready or source fault
      Session-->>UI: Recording or failure
    end
  end
```

Use the [shared records](../lld.md#records-and-contracts) for identity and clocks. `Start` allocates a session ID and stores the note, the title and Keep Audio before recording. The [language of the meeting](../product-design.md#language) joins them when that setting is built. A per-session serial coordinator owns state transitions. Capture can report `available`, `silence`, `unavailable` or `ended` per source. Silence keeps the session alive. If one input fails to open or is lost, disclose the gap and continue on the remaining input only if that source was already granted. The meeting can still be Saved when all accepted data is committed. A switch destination instead needs [every selected input](#switch-meeting) to open. If no input opens, report that recording did not start. If the last input is lost, finish with a visible incomplete-recording status. A microphone that stops, disconnects or changes its sample rate is not lost yet: it is away, and capture opens the same device again when it is there. Never open another one. While it is away, say so as for a lost input, keep the session alive also when nothing else records, and store the gap up to its first new sound. It is lost when it stays away for ten minutes, fails too often or is no longer allowed. The panel is a projection of state and never becomes a second session owner.

## Stop and finalization

```mermaid
sequenceDiagram
  participant UI
  participant Session
  participant Capture
  participant Store
  UI->>Session: Stop
  Session->>Session: Close live gate and freeze offsets
  Session->>Capture: Close inputs
  Capture-->>Session: Inputs closed
  Session-->>UI: Saving
  Session->>Session: Drain accepted frames and last words, each within its deadline
  Session->>Store: Finalize transcript and media status
  Store-->>Session: Commit outcome
  Session-->>UI: Saved, incomplete or failed
```

Cancel pending work at the cutoff and reject late completions by session ID and generation. Local drain may finish the transcript. Saving waits for the [last words](#last-words), no longer than speech needs and only up to a limit. Stop is idempotent. After a crash, reopen a recoverable saved prefix and mark the session incomplete. Never resume capture automatically or hide a gap. Post-meeting summary is a separate cancellable job over saved data.

### Last words

At the cutoffs, speech recognition still has words to finish. It answers once, complete or not, or its own deadline passes. Inputs close at once and never wait for it. Finalize only after both the audio and speech are settled.

| Ended by | Speech deadline after the cutoff | Reason |
| --- | --- | --- |
| Stop, Quit or anything else but a switch | 10 s | A normal Stop needs about 4 s. After a stall that filled the audio buffers, 10 s is still enough. An engine that needs more is not keeping up. |
| Switch | 5 s | A normal end still fits. A later start would lose the first words of the next meeting, which nobody can get back. |

- When the deadline passes, the words that are not final are missing. Words or an answer that arrive later change nothing.
- Keep two marks apart: the audio is incomplete, and words are missing. Neither is ever cleared, and missing words never mark the audio as incomplete. With both, the audio decides: the meeting is Recoverable, or Failed if nothing was committed.
- The drain deadline concerns only the audio. If every accepted frame is committed by then, it changes nothing and the last words can still be saved.
- After a failed write, or a drain deadline with uncommitted audio, no more words can be saved. Speech then counts as ended with words missing, and nothing waits for it.

### Missing words

- Speech can also leave out a part in the middle: it fell behind, the engine failed or there was none. Add up these parts for each source. From one second in total for one source, the meeting is WordsMissing, also if the audio was kept. The total counts, not each part, so that many short failures do not hide. Count time that two parts share once, and never add up two sources. A part that is still open at the end counts up to the cutoff. A left-out part that reaches the cutoff counts like one in the middle. It is not a missing end, because speech did get there.
- Lost audio, an input that did not open and a lost input are missing audio, not missing words. A sentence goes on across a loss of less than 100 ms: the engine hears silence of the same length there. Losses that begin within a second count together. From 100 ms the sentence ends, because a word may be gone. A loss that ended a sentence does not count for the next one. If speech left out a part across a loss, the time of the loss does not count as missing words. The note records every loss with its true length either way, and the kept audio gets no silence. A missing end of the transcript is always WordsMissing, however short.
- The order is: Recoverable or Failed if audio is missing at the end or the save failed, then NothingTranscribed, then WordsMissing, then Saved. Recovery after a crash follows the same order. NothingTranscribed needs no length: no kept audio, no word and any left-out part are enough.
- With a smaller total it stays Saved. The note [marks each gap that can cost a word](../lld.md#showing-a-transcript).
- A part in which the voice detector heard no speech is no missing word. If nobody knows, count it.
- Always say with the result whether the audio was kept, because then the words are not lost for good. Take that from the files, not from the setting. If the file of only one source is there, name the source that is missing.

## Continuation

- **Resume:** Accept any finished note. Resolve the proposed scope again and require explicit Start through Resume. Never infer permission from the note’s location. A missing Space blocks capture. Reject a different Space and require a new note.
- **Switch active Folder:** Confirm the target within the same Space. Follow [Switch Meeting](#switch-meeting) steps 1 to 3, then start a new session in the same note. As in step 4, every selected input must open. Close the old session through Stop, discard live memory and cancel pending work. Never carry the transcript or captions into the new session. If the transition fails, show the interruption and preserve prior data. Never silently restart.
- **Duplicate action:** Serialize Start, Resume and switches. Ignore repeated activation while preparing or recording the requested session. Ignore a switch while Preparing. Ignore Start and Resume while another session is Preparing, Recording, Stopping or Saving. Only Switch Meeting or a Folder switch replaces a recording session. A move in Library never triggers a switch.

## Switch Meeting

Use one serialized transition for all [entry points](../product-design.md#before-the-meeting). Match the active event by occurrence, not title or recurring series. The same occurrence opens its note. Ignore duplicate or competing activations while a switch is pending. An explicit user Stop cancels pending starts, including during finalization. Reject late callbacks from cancelled transitions.

```mermaid
sequenceDiagram
  participant UI
  participant Session
  participant Capture
  participant Store
  UI->>Session: Switch from A to B
  Session->>Session: Preflight B while A records
  alt B blocked
    Session-->>UI: A still recording, offer Stop
  else B ready
    Session->>Capture: Apply Stop to A
    Capture-->>Session: Inputs closed
    Session->>Store: Drain and finalize A
    Store-->>Session: Save outcome
    opt All audio saved and switch still pending
      Session->>Session: Recheck B and use normal Start
    end
  end
```

1. **Check B while A records.** Bind the explicit switch to A and the displayed destination B. Validate Space, Folder, inputs, permissions, retention and processing choice locally. Do not open B’s inputs, test access to system audio, send text or change A. B’s start tests access once A’s inputs are closed. Cancellation or a blocked check leaves A recording with Stop available. Require a fresh action after a blocked attempt. A capture fault in A during the check cancels the switch and follows the ordinary fault path.
2. **Finish A.** Apply the normal Stop cutoff, close inputs, drain within the deadline, give the [last words](#last-words) their shorter deadline and commit locally. Do not wait for other inference, summary or provider responses. Never admit B on a drain timeout, incomplete audio, failure or an unconfirmed input close. Missing words alone do not stop the switch: A ends as WordsMissing and B goes on. Preserve committed data and offer recovery only when possible. A separate Start requires an informed action after protecting recoverable data.
3. **Recheck B.** Once all of A's audio is saved, validate the displayed setup and any fresh authorization again. A changed destination, lost input or invalid grant blocks admission. Show the change for explicit review rather than substituting a source or project. A stays saved. Never restart it automatically.
4. **Start B.** Use ordinary preparation with a new note and session, including across Spaces. Do not reuse anything of A’s transcript or captions. Only personal preferences and a pending manual Hide carry over. Reassess sharing before rendering. If any selected input fails to open, the displayed setup has changed: close partial inputs and report B as not started.

## Ordering and failure rules

- Allow one active capture. Persist setup before opening inputs. Check first that every selected input is present and allowed. A missing or denied input or a failed setup write ends preparation without recording. An input that fails after this check leaves a gap, as in [Start Meeting](#start-meeting). Stop during preparation invalidates pending opens. Close late handles and discard an empty attempt rather than creating a meeting. Do not open inputs for a new session until every earlier open has been answered and its handle closed. While waiting, stay in Preparing with Stop available. Bound each open by a deadline fixed before the run. At the deadline, treat the input as failed to open. It counts as possibly open until the OS answers, with the same indicator, message and block on new sessions as an unconfirmed close. Close it if it opens late.
- Serialize Stop, revocation, send and publication decisions. At Stop, freeze the last accepted frame offset per source. Reject later frames, even if their timestamps are earlier. Keep the capture indicator until all inputs close. Bound each input close by a deadline fixed before the run. If a close is not confirmed in time, save what was accepted, keep the indicator on and say that the input may still be open. Block any new session, including one waiting in Preparing, until the input closes or the app restarts. Bound the drain by a deadline fixed before the run. On timeout begin no further commit and mark the missing tail incomplete. A commit that is already running can still land. Finalize after it ends and count what it saved. The meeting stays incomplete even if that was the last of it. If that commit never ends, for example on a stuck disk, Saving outlasts the deadline. Never wait for a provider.
- When the Mac sleeps, treat every input of a recording session as lost. Cancel a preparation or pending switch as Stop does. Waking never starts capture.
- Silence of the Mac never ends a recording and is no gap, because a Mac that plays nothing looks like one that withholds its sound. Say since when it has lasted, until the next sound. If the user withdraws the microphone, its gap begins at the last moment at which it was allowed.
- Quit applies Stop without asking, waits within the close, drain and [speech](#last-words) deadlines and exits. A second Quit does not shorten this. Ending the [helper processes](speech.md#where-it-runs) can then take up to 1 s for each of the two. If the save is unfinished by then, the state still says Stopping, and the next launch treats it like a crash.
- Accept only newer revisions of the same segment. The captions follow a changed text. Stored words have no later revision.
- With retention off, keep raw frames in memory only. On a write failure, stop capture, preserve the last committed prefix and report any missing tail. If nothing was committed, report a failed save rather than promising recovery.
- Resolve Keep Audio from the app setting (initially Off) at Start and pin it to the session. For 7, 30 or 90 days, expire media relative to capture end. Until Deleted has no automatic expiry. Block expired playback, remove expired media including on restart, and preserve transcript timestamps. Surface deletion failures. Never change earlier sessions when a preference changes.
