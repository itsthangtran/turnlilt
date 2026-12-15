# M2: Session core, capture and ASR

**Depends on:** M1 passed. **Status:** Pending.

- Create isolated app data ownership and session-scoped SQLite persistence. Define stable meeting IDs, a monotonic offset clock and a recoverable local recording state.
- Implement Space/Folder resolution and a pinned context snapshot. Connect capture and local ASR with revisions, final segments and scoped hotwords. Distinguish soft hardware loss from quiet audio.
- Exercise the Start/Stop coordinator with deterministic events for Stop in preparation, Stop with late speech, lost source, incomplete storage and crash recovery. Only locally drain already received audio after Stop.

**Evidence:** targeted state, isolation, timing, EN/VI and crash tests plus a real two-source recording. A second session must not read the first session's transcript; an unretained session must not leave raw audio behind. Retain a usable prefix if local finalize fails. Use a scratch profile and never write to Sufflor storage.
