# Turnlilt

Turnlilt helps people who work in English as a second language with online meetings on a Mac. It has three equal parts: understand the call, say what you mean, and keep hold of the meeting afterwards. English comes first, and Vietnamese supports it. Recording, captions and notes run on this Mac. One thing can leave it, and only when you ask for it in a meeting: a question about your project goes to Claude, with the three minutes of talk before it as text.

| Part | Today |
| --- | --- |
| Understand the call | **Built.** Captions of what the others say: each finished sentence in large Vietnamese, with its English smaller below it. |
| Say what you mean | **Partly built.** Point at a question in the captions and get a few sentences to say from your own project, with the lines that prove them. A short input for your own thoughts is not built. |
| Keep hold of the meeting | **Partly built.** The Library keeps every meeting as a note in both languages, with search, projects, copy and export. There is no summary. |

**The captions leave by themselves when you share or record your screen,** but others can see them for a moment, and a share can be missed. To be sure, hide them with Control-Shift-Command-H before you share. Captions that you hid come back with each new meeting.

It was tried with made-up voices, with recorded meetings and with one video on a MacBook Air. Live calls with a real microphone are untested. There is no installer.

## Your first start

[Build the menu app](#build-the-menu-app) lists what the build needs. The caption model takes 5.2 GB of disk space, and its first download takes a while.

1. **Build with your certificate.** macOS then remembers your answers about the microphone and system audio after the next build. `security find-identity -v -p codesigning` lists your identities. The long code in a line is the SHA-1.

   ```sh
   TURNLILT_SIGN_IDENTITY=<certificate SHA-1> apps/turnlilt/scripts/build.sh
   open apps/turnlilt/.build/Turnlilt.app
   ```

2. **Wait a minute before your first meeting.** Turnlilt loads the translator once after the launch. After a new build this took 45 seconds on an M1 Max, later 2 to 9. You can start earlier: English comes at once, and the panel says “Getting Vietnamese ready…”.
3. **Choose Turnlilt > Start Meeting** in the menu bar, and allow the microphone and system audio when macOS asks. Tell the others in the call that you record.
4. **Read the panel.** On an M1 Max, Vietnamese comes about 1.5 seconds after a sentence ends, and after more than 2 seconds for about one sentence in seven. A MacBook Air is slower. Scroll up over the panel to read from the start of the meeting, and choose **Back to now** to return. **Settings…** has the text size, the opacity and **Show Vietnamese**, and a change shows at once.
5. **Choose Stop Meeting.** **Open Note** shows the newest meeting. **Open Turnlilt** shows the Library with all of them. Right-click a meeting or project, or press Control-Return on it, to rename, move or delete it.
6. **If you want answers from a project,** install Claude Code, sign in there, and in **Settings…** turn on **Answers with Claude Code**. In the Library, press **+** beside Projects and choose **From a Code Folder…**. The folder must be tracked by Git. The menu shows under **Start Meeting** which project is used. In a meeting, point at a question in the captions and choose **Find Answer**. That one click sends the question, the three minutes of talk before it, with the words of the others, and the code that Claude reads to your Claude account. Nothing asks you again in the meeting, so turn it off where your company or the others in the call do not allow that. An answer took 12 to 44 seconds. Most answers say “Not certain”, also right ones, and one with “Found in the code” can be wrong, so look at its lines. Claude gets code and documents of these kinds only: TypeScript, JavaScript, SQL, GraphQL, Prisma, Kotlin, Swift and Markdown. Files with a name or a line that looks like a password are left out, so a question about a login screen may find nothing. That check can miss a password.

The words and their Vietnamese stay in the profile until you delete the meeting. The sound is not kept unless you turn on Keep Audio in Settings. The app has no player for it.

If the panel says “Vietnamese isn’t available”, the build has no caption model. Run `node scripts/fetch-models.mjs caption` and build again. Recording and English captions work without it.

An update keeps a copy of the old data. [Go back to a backup](docs/restore-a-backup.md) says how to use it.

## Build the menu app

You need an Apple Silicon Mac with macOS 26, Xcode, Rustup, CMake and Node.js. Run these commands from the repository root:

```sh
apps/turnlilt/scripts/build.sh
cargo test --locked -p turnlilt-app
profile=$(mktemp -d)
open -n apps/turnlilt/.build/Turnlilt.app --args --profile "$profile" --real-inputs
```

- The first build downloads the speech model (530 MB) and checks it. It also fetches the source of llama.cpp. The app itself never downloads anything.
- A build signed with a certificate also downloads the caption model and requires it. Without a certificate the build succeeds without it, and the app then has no Vietnamese.
- Quit Turnlilt before you replace the app. Never write into the model file of an app that runs: the translator reads it all the time.
- A launch with `--profile` cannot record without `--real-inputs`.

To try the app without recording anyone, quit and open the sample meeting. Its sound, words and translations are made up, and it opens no microphone:

```sh
open -n apps/turnlilt/.build/Turnlilt.app --args --profile "$profile" --sample-meeting
```

**Turnlilt > Sample Data** starts and ends a made-up screen share, and breaks the translation or the transcript, to show what the app does then.

## Check the portable core

```sh
cargo test --locked --no-fail-fast -p turnlilt-core
node scripts/check-core-dependencies.mjs
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
```

## Read on

New here? Read the [overview](docs/README.md) and then the [plan](plans/261215-1455-turnlilt/plan.md). Coding agents also follow [AGENTS.md](AGENTS.md).
