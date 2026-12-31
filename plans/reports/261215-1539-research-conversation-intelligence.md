# Conversation intelligence: when to show a line

Research conducted 2026-12-15, 15:40 ICT (Asia/Saigon). **Recommendation:** keep one live model call as the control. Let the app track an unresolved opportunity and decide whether a proposed line is still worth showing. Compare timing policies before adding another model.

[Evidence](#evidence) · [Trade-offs](#trade-offs) · [Next steps](#next-steps) · [Open questions](#open-questions)

## Evidence

Scope: online decisions for a private macOS panel in EN/VI technical meetings. I reviewed 2026 primary publications, author reports and security guidance. I favored studies that distinguish an online decision from hindsight, identify participants or datasets, and explain the task. Results below are source-reported, not Turnlilt measurements. No provider or implementation was evaluated.

### Timing and attention

- [PITCH, October preprint](https://arxiv.org/abs/2610.25896) isolated placement of a fixed message. In 35 synchronous chats, 89 participants supplied 1,091 judgments for 384 contributions, including acceptable windows and “never.” Reported best-turn accuracy fell from 57.8% with full history to 19.0% online. This motivates prefix-only replay and explicit waiting, not a delay in seconds for speech.
- [Speak for Me, EMNLP](https://aclanthology.org/2026.emnlp-main.1377/) reports prompt-only delegates missing 51.4% of an absent participant's opportunities on AMI. A blanket delay could make that failure worse. Track open issues and coverage, not just interruptions. Delegating speech for an absent person is different from helping a present one.
- [Jarvis, University of Washington preprint](https://jarvis.cs.washington.edu/) reports silence in 97% of self-resolved cases on a synthetic document-grounded dataset and separately describes a 23-person live study. Test spontaneous correction explicitly. Its spoken interventions compete for the floor; a private line may be useful before a speaker finishes. Do not copy a fixed turn count.
- [InsightToast, UIST](https://dl.acm.org/doi/10.1145/3830398.3830522) describes peripheral information retrieval in meetings ([study summary, 16 participants](https://arxiv.org/abs/2608.31115)). This supports testing a glanceable side channel. It does not establish that multiple agents, charts or frequent alerts improve a short spoken reply.

### Attribution, evidence and speech

- [Mori et al., SIGdial](https://aclanthology.org/2026.sigdial-1.47/) study graded address judgments and cues such as gaze and backchannels. Two audio tracks lack these visual cues. Keep the addressee uncertain independently of the speaker. Do not add camera access or assume a single remote voice.
- [CoMMA, AACL](https://aclanthology.org/2026.aacl-long.88/) distinguishes missing evidence from conflicting claims. Preserve source versions, clarify a conflict or abstain. Its memory QA task does not justify a long-lived graph or cross-meeting memory. [OWASP ASI06](https://genai.owasp.org/agentic-applications-2026/asi06-memory-context-poisoning) adds a separate reason to track provenance: untrusted text must not create permissions or durable facts.
- [Mas-Mollà et al., Interspeech](https://www.isca-archive.org/interspeech_2026/masmolla26_interspeech.pdf) compare streaming emission policies across three English datasets. Compare final-only admission with stable partials under identical arrival times. [ViMedCSS, LREC](https://lrec.elra.info/lrec2026-main-445) isolates inserted English terms in Vietnamese medical speech. Use the evaluation method, not the medical vocabulary or model rankings, for technical meetings.

## Trade-offs

| Choice | First comparison | Evidence that would change it |
| --- | --- | --- |
| One call vs classifier then writer | Hold policy and text scope fixed. Count both sends, including classifier calls ending in silence. | The split path reduces unnecessary work or improves timely utility without more interruptions or disclosure. |
| Recent turns vs working memory | Replay a deferred question, a corrected decision and a return to an earlier subject. | Keep only state that recovers useful windows without reviving settled issues. |
| Pinned snippets vs broader retrieval | Compare recent turns alone with the same turns plus authorized matching excerpts. | Consider a more complex index only for repeated, measured retrieval misses within the same scope. Never widen grants to improve recall. |
| Final text vs partials | Replay the same audio with real revision arrivals, including negation, a changed number and an edited name. | Allow earlier dispatch only if timely useful lines improve without unsafe claims or extra disclosure. |

A useful comparison separates the model's content from the coordinator's timing. First hold the candidate text fixed to measure placement. Then run the full pipeline. A card present in the event log but hidden behind history is not a successful intervention.

## Next steps

1. Review the [proposed policy](261231-1932-draft-live-replies.md) using paired examples where the same opening leads to a reply, a correction or silence.
2. Before scoring, agree on acceptable timing windows, interruption tolerance, language and disclosure with participants. Keep calibration meetings out of the test set.
3. After separate sprint approval, collect the [evaluation evidence](261231-1932-draft-reply-evaluation.md) and change one variable at a time. Do not select a provider from these studies.

## Open questions

- What interruption and miss rates are acceptable for a direct question versus an unsolicited risk?
- Are stable partial transcripts ever acceptable for remote processing, or should all remote input remain final-only?
- Does a participant want to supply a session-local form of address? Without one, do not infer identity from a roster or device name.
