# Turnlilt on one page

Turnlilt is a macOS app for people who know their subject but work in English as a second language. Its [three parts](decisions/README.md#adr-014-three-equal-parts) are equal: understand the call, say what you mean, and keep hold of the meeting afterwards.

## What a meeting looks like

1. The user chooses **Start Meeting** in the menu bar. Turnlilt records the microphone and the sound of the Mac. It never joins the call.
2. A floating panel shows each finished sentence of the others in large Vietnamese, with its English smaller below it. It never takes the keyboard from the call.
3. After **Stop Meeting** the words and their Vietnamese are in a note. The Library keeps all notes.
4. During the meeting the user can point at a question in the captions and ask for an answer from his project. He gets a few sentences to say, with their sources.

*Not built:* a short input in which the user types a thought and gets a sentence to say.

## How it works

```mermaid
flowchart LR
  Mic[Microphone and Mac sound] --> Core[Core: session and recording]
  Core --> Speech[Speech helper: Cohere Nano]
  Speech -->|English words| Core
  Core --> Store[(SQLite on this Mac)]
  Core --> App[Mac app: panel, note, Library]
  App --> Caption[Caption helper: Gemma 4 E4B]
  Caption -->|Vietnamese| App
  App -->|Whole translations| Core
```

| Part of the code | What it does |
| --- | --- |
| `core/crates/turnlilt-core` | All rules: when a meeting records, stops and is saved, which captions show, what is stored. It knows nothing about macOS. |
| `core/crates/turnlilt-helper` | Starts, limits and ends the two helper processes of the next rows |
| `core/crates/turnlilt-speech` | Sound to English words, in a helper process |
| `core/crates/turnlilt-caption` | English to Vietnamese, in a second helper process |
| `core/crates/turnlilt-answer` | Asks the installed Claude Code about a project, after a click and while the user has it turned on |
| `apps/macos/capture` | The microphone and the sound of the Mac |
| `apps/turnlilt` | The app. The panel and the menu are AppKit, the other windows are Rune. All in Rust. |
| `apps/macos` (the rest) | Scripts, and Turnlilt Verify, which drives the app for the tests |

## Rules that every change keeps

- **Nothing leaves the Mac, with one exception.** A question about a project goes to Claude after a click, while the user has answers turned on in Settings ([rules](architecture/disclosure.md#answers-from-a-project)). There is no network code in the app, the core or the helpers.
- **Recording comes first.** Speech or translation may fail or be slow. They never stop, delay or lose a recording.
- **Never hide a loss.** If sound or words are missing, the app says so. It never says Saved when something is missing.
- **Stored words never change.** The user can delete a meeting, and then its words are really gone.
- **The call keeps the keyboard.** The panel never takes the focus, and Hide always wins.
- **The core owns the data.** The app shows its state and stores nothing itself.
- **Say what was not tried.** A test with made-up voices proves nothing about real people or devices.

## Where to read more

Open these when your change touches them. You do not need them to start.

| Question | Document |
| --- | --- |
| What should the user see, and what is built? | [Product](product-design.md) |
| What is stored, and what are the rules for transcripts, captions and the Library? | [Contracts](lld.md) |
| Who owns what in the code? | [Architecture](hla.md) and [platform boundary](architecture/platform-boundary.md) |
| When do the inputs open and close, and when is a meeting saved? | [Session lifecycle](architecture/session-lifecycle.md) |
| How does sound become words? | [Recording](architecture/recording.md) and [speech](architecture/speech.md) |
| What would sending text need? | [Disclosure](architecture/disclosure.md) |
| Why is it this way? | [Decisions](decisions/README.md) and [reviews of other projects](references.md) |
| What does a screen look like? | [Design snapshot](design/README.md). It does not decide behavior. |
| How is a change checked? | [Verification](verification.md) |
| What comes next, and what later? | [Plan](../plans/261215-1455-turnlilt/plan.md) and [deferred](deferred.md) |
| How did we get here? | [The old records at efc15f8](https://github.com/itsthangtran/turnlilt/tree/efc15f80ed829057491ade86cc1a0598d8f7af8e/plans). They are not in the current tree, so that nobody takes them for a rule. `plans/reports/` holds only the research that an open step still needs. |

The product document says for each section whether it is built, partly built or not built. If a test contradicts a document, attach the result and reopen the decision before you change the contract.
