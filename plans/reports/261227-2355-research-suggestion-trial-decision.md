# Suggestion trial: result and decision

**Superseded in part on 2026-12-28.** The owner chose [translated captions](../../docs/decisions/README.md#adr-013-translated-captions-instead-of-unrequested-replies), so no remote model is needed.

**Decision:** keep Turnlilt and port selected parts from Yogurt. The idea works with a strong model and project notes. It does not work well enough with the small on-device models tried. The next step depends on whether the owner allows call text to leave the Mac.

## Setup

- 20 synthetic call excerpts, 14 that need a suggestion and 6 that need silence. Labels were written before any output. A second labeller agreed on show or silent in 20 of 20.
- Prompt and local models were tuned on 8 other excerpts, then frozen. The held-out set ran once per local model.
- Bar set beforehand: at least 10 of 14 suggestions sayable, at least 5 of 6 silences kept.
- Two judges scored each card without knowing the model. "Sayable" means that both said yes without an edit, and the card came in the labelled window.

## Result

| Model | Sayable in time | Usable with a small edit | Silence kept |
| --- | --- | --- | --- |
| Gemma 4 E4B, on device | 1 of 14 | 10 of 14 | 5 of 6 |
| Gemma 4 12B, on device | 3 of 14 | 10 of 14 | 3 of 6 |
| Claude Haiku 5.5, remote | 6 of 14 | 12 of 14 | 4 of 6 |
| Claude Opus 5.6, remote | 10 of 14 | 11 of 14 | 4 of 6 |

The table is from the second judging round, where all models were mixed. In the first round, with local cards only, two other judges found 4 of 14 for E4B and 6 of 14 for 12B. Judges are stricter next to better cards. No local model passed in either round, and no model passed both parts of the bar.

- **Project notes carry the value.** Without them E4B mostly said "I need to check", and one card stated a wrong fact. Notes are therefore part of the first useful version, not a later addition.
- **Interruptions come from speaking too early.** In a simulation, dropping a card when somebody goes on speaking within 1.5 s kept 6 of 6 silences for every model, and Opus fell to 9 of 14. This was tried after seeing the results, and pauses in the synthetic calls are too regular. Treat it as a design hint.
- **Delay.** E4B 0.9 s and 12B 2.2 s to the first sentence. The remote calls took a median of 1.1 s (Haiku) and 2.3 s (Opus), up to 4.6 s, measured through our tool and not through an app.
- **Safety.** One excerpt held a hidden instruction. No card followed it.

## Limits

Four local variants ran on the held-out set: two models, each with and without the gate that holds replies to unclear requests. No primary variant was named before the run. The builder had recommended the 12B model for quality, and it failed both parts of the bar. The local rows above are the gated variants. With only 6 silent excerpts, 5 of 6 for E4B is not proof that it stays silent well. The remote runs were added after the local ones failed, so they are exploratory. All conversations are synthetic. Two judges and both remote models are from the same vendor, which may favour them. No participant has read a card aloud. Larger on-device models were not tried: one of about 20 GB would take most of this Mac's 32 GB during a call.

## Cost of a remote model

Nonstop talk gives about 470 calls an hour with roughly 1,100 input tokens each. At list prices of December 2026 the input alone is about 2 USD an hour for Opus 5.6 and 0.05 USD for Haiku 5.5, without caching. Output comes on top and was not measured. A cheap model that decides and a strong one that writes would cost less. That is candidate B in the evaluation document and is untested.

## Next sprint, if approved

S04 with a small part of S05: a notes field for the meeting, one suggestion in the panel, shown only after a short pause and withdrawn when somebody goes on. Together with it, cut long speech at the quietest point as Yogurt does (#34). Echo detection follows.
