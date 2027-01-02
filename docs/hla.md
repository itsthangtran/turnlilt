# Architecture

Turnlilt is one Mac app around a portable Rust core. The core decides everything about a meeting and owns the data. The app draws its state and talks to macOS. Speech recognition and translation run in two helper processes, so they can fail without harm to a recording.

**Built,** except for the input for the user's own words and everything in [deferred](deferred.md).

```mermaid
flowchart TD
  Inputs[Capture: microphone and Mac sound] -->|Frames| Ring[Bounded ring]
  Ring --> Runtime[Core: recorder]
  Session[Core: session coordinator] -->|Open, stop, close| Runtime
  Runtime --> Store[(Core: store)]
  Runtime -->|Sound| Speech[Speech helper]
  Speech -->|Text and gaps| Runtime
  Runtime -->|State| App[Mac app: menu, panel, note, Library]
  App -->|Start, Stop, Hide| Session
  App -->|One sentence| Caption[Caption helper]
  Caption -->|Vietnamese| App
  App -->|Whole translations| Store
  Store -->|Notes and search| App
  App -->|Find Answer, Send, another style| Answers[Core: answers]
  Answers -->|Question, only with consent| Answer[Answer crate]
  Project[(Project folder)] -->|Temporary copy| Answer
  Answer <-->|Question, facts, wording| Claude[Claude Code of the user]
  Claude <-->|Leaves the Mac| Service((Claude))
  Answer -->|Facts and wording| Answers
  Answers -->|Card| App
```

## Who owns what

| Owner | What it does | When it fails |
| --- | --- | --- |
| Session coordinator | Start, Stop, Resume and Switch, one after the other. It alone decides when a meeting records. No I/O. | It never says Saved when something is missing. |
| Capture | Frames of each input, and signals about it | The two inputs fail apart. A silent input is not a lost one. No other device takes its place. |
| Speech | Text and gaps with positions in the sound | Recording and Stop go on. The gap shows. |
| Store | SQLite, kept audio, migration, search, deletion | What was committed stays. After a crash the next start recovers it. |
| `captions` in the core | Which sentences show and what is translated next | English goes on. |
| `Captioner` in the app | Loads the translator and hands sentences back and forth | The panel says that Vietnamese is not available. |
| `answers` in the core | Whether a question may be sent: a recording, a project, a consent for both, and a click for each. Which card shows. | Nothing is sent. Another meeting or project takes the consent back. |
| `turnlilt-answer` | The temporary copy of the project, and Claude Code in its own process | The card says why, and whether the request may have been sent. Recording and captions go on. |
| Visibility in the core | Whether the panel may show. Hide wins over everything. | When unsure, hidden. |
| App | Windows, menu, permissions, shortcut | Moving or closing a window never changes a recording. |

The app drives the translation, because only what shows needs it.

## Boundaries

- Nothing leaves the Mac, except a question about a project that the user sends himself ([disclosure](architecture/disclosure.md#answers-from-a-project)). Turnlilt has no account, server, plugin system or process that always runs.
- Disk, models and windows never run on the thread of the audio callback.
- A helper opens no device and no connection, and writes no words to a file.
- The app ships its models and never downloads one.
- The core has no macOS code. The [platform boundary](architecture/platform-boundary.md) has the rules, and `scripts/check-core-dependencies.mjs` checks them.
