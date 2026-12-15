# M4: Meeting review

**Depends on:** M2 passed. May start alongside M3 once session and card read contracts are fixed. **Status:** Pending.

- Build the Library with folder setup, per-session history, the saved transcript and timeline. Present the summary and decisions first by default. Connect recommendation history when M3 writes real cards.
- Play retained tracks and seek by session-clock offsets. Show a reason when audio was disabled, lost or deleted. Do not treat an unavailable recording as an empty transcript.
- Generate and regenerate local summaries by explicit job lifecycle. Preserve the previous summary during cancellation or failure. Check long meetings, language selection, names and code terms.

**Evidence:** reopen a pair of scoped meetings and seek to known utterances. Run a no-audio session, failed regeneration and a cross-folder move. Verify visually on a real Mac and keep last valid session state if a write fails.
