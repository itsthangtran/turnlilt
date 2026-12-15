# Agent design and evaluation

The question is whether an intervention would help the participant now. It is not whether the last line is a question. The app owns timing, permissions, evidence checks and whether a result is still relevant. A model does not own the meeting or the panel.

## Candidate paths

| Candidate | Contract | Decision rule |
| --- | --- | --- |
| A: one generative call | Return `silence` or a short suggestion with reason, intent and evidence references. Prefer this as the baseline. | Keep it if another path does not beat it at the panel. |
| B: Clef Flash then generation | Choose `silence`, `clarify`, `raiseRisk` or `suggestReply`. The generator writes the actual utterance. | Require better precision/recall or lower end-to-end latency at comparable utility. Reject if false interruptions rise or usable responses arrive too late. |
| C: research adapter, OMP as a candidate | Research a factual claim only when current meeting evidence is insufficient and the user explicitly allows a scoped read. Return verifiable evidence. | Evaluate separately from live routing. Do not let research stall a clarification, and never attach OMP as the owner of live state. Do not reuse Sufflor's broad read scope as enforcement. |

## Admission and publication

Consume new conversation in small meaningful windows with segment IDs, topic state and only selected context. Run at most one current evaluation per active meeting. Coalesce pending speech to the latest relevant window rather than queueing every revision. No punctuation gate; silence, duplicate context and deterministic policy rejection take no model call. Tune batching, cooldown and expiry by replay, not guesswork. If a result has expired, belongs to an older topic or repeats a card, drop it. Prefer a clarifying question to a confident unsupported claim. The last useful card remains readable until a relevant replacement or user action.

Use app-owned access checks immediately before data leaves the device. Give only the active grant to each adapter. Treat transcripts, retrieved text and model output as data, never grant changes. If the app cannot enforce a repository read boundary independently of a prompt, do not enable that research tool. Validate structured responses, evidence references and active session generation before a result enters the panel or history. Neither model path may send, speak or edit on the participant's behalf.

## Replay protocol

Use identical time-paced fixtures and context across A and B. Include clear questions, unasked risks, ordinary conversation, ambiguous references, topic changes, repeated topics, EN/VI code-switching, source loss, timeout and late completion after Stop. Include a gold window, intended action or silence, expected evidence, and a human rating for whether a line is useful and speakable. Keep real meeting examples consented and outside source control unless they are approved and sanitized. Use fixture splits rather than selecting a threshold on the same examples scored for comparison.

| Metric | Interpretation |
| --- | --- |
| Unwanted cards per hour; missed useful windows | Compare with the same replay duration and gold windows. Score each window once. |
| Median and p95 time to a sayable answer | From the first timestamp when the human-labeled information is sufficient to the rendered or recorded card event. Keep ASR, classifier and writer timings separately. |
| Usefulness, evidence and language | Human rating, supported citations, and EN/VI output as expected. Report cases where clarification was preferable to a factual answer. |
| Post-Stop cards, out-of-grant transmission, cross-session evidence | Zero in deterministic race, isolation and disclosure scenarios. |
| Cost | Input/output tokens where available, call counts and model cost per meeting-hour. Include both requests in B. |

Use a held-out replay and a signed live run before claiming a winner. Thresholds for useful latency and interruption tolerance must come from reviewed real use. Keep simulation separate from hardware and provider results. No model has been benchmarked for Turnlilt yet.
