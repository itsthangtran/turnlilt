# Turnlilt

Turnlilt is a proposed macOS meeting prompter for people working in English as a second language. It follows a conversation and suggests a response the participant can say aloud. The transcript supports evidence and review, not the main live interface.

**Status:** The app records a meeting and turns it into text on this Mac. The note shows the transcript while people speak. The Library lists every meeting, finds words in all of them and opens each one again with its Vietnamese. The live panel shows what others in the call say as English captions with each finished sentence in Vietnamese, translated on this Mac. There are no suggestions yet. Everything was tried with synthetic voices only: real people, real calls and real microphones are untested. The [sprint record](plans/261215-1455-turnlilt/phase-01-native-meeting.md) tracks verification and review. There is no installer.

## Your first start

This is the short way for a Mac on which you want to use Turnlilt. [Build the menu app](#build-the-menu-app) lists what it needs. The caption model takes 5.2 GB of disk space, and its first download takes a while.

1. **Build with your certificate.** macOS then remembers your answers about the microphone and system audio after the next build. `security find-identity -v -p codesigning` lists your identities. The long code in a line is the SHA-1.

   ```sh
   TURNLILT_SIGN_IDENTITY=<certificate SHA-1> apps/turnlilt/scripts/build.sh
   open apps/turnlilt/.build/Turnlilt.app
   ```

2. **Wait a minute before your first meeting.** After the launch, Turnlilt loads the translator once in the background and gives its memory back. The first time after each build this took 45 seconds on an M1 Max, because macOS checks and prepares the new files. Later it takes 2 to 9 seconds. You can start a meeting earlier. English captions come at once, and the panel says “Getting Vietnamese ready…” until Vietnamese works.
3. **Choose Turnlilt > Start Meeting** in the menu bar, and allow the microphone and system audio when macOS asks. Tell the others in the call that you record.
4. **Read the panel.** Vietnamese comes about 1.5 seconds after the end of a sentence, and in about one of seven sentences after more than 2 seconds. A sentence can change once when the speech engine corrects it.
5. **Choose Stop Meeting.** The translator gives back its memory, about 4.2 GB during a meeting. **Open Note** shows the transcript, with the Vietnamese under each sentence that was translated. **Open Turnlilt** shows every meeting.

If the panel says “Vietnamese isn’t available”, the build has no caption model. Run `node scripts/fetch-models.mjs caption` and build again. Recording and English captions work without it.

## Build the menu app

On an Apple Silicon Mac with Xcode, Rustup, CMake and Node.js, run these commands from the repository root. Cargo uses the pinned toolchain and lockfile. The first build downloads the speech model, 530 MB, into `.tools/speech` and checks its SHA-256. The first build also fetches the source of llama.cpp. The caption model is 5.2 GB: a build signed with a certificate downloads it into `.tools/caption` and requires it, and an ad hoc build without it succeeds, says so, and has no captions. To add it to an ad hoc build, run `node scripts/fetch-models.mjs caption` first. The app itself never downloads anything. Quit Turnlilt before you replace the app, and never write into the model file of an app that runs: the translator reads it all the time. The build puts a new file in place of the old one. Leave `TURNLILT_SIGN_IDENTITY` unset for ad hoc signing, or set it locally to the SHA-1 of your Apple Development identity for signed verification.

```sh
apps/turnlilt/scripts/build.sh
cargo test --locked -p turnlilt-app
profile=$(mktemp -d)
open -n apps/turnlilt/.build/Turnlilt.app --args --profile "$profile" --real-inputs
```

The menu bar shows **Turnlilt**. **Start Meeting** records your microphone and the sound of this Mac until you choose **Stop Meeting**. macOS asks for access to each the first time. A launch with `--profile` cannot record without `--real-inputs`. **Open Note** shows the live or the newest note. **Open Turnlilt** shows every meeting in the Library, in folders if you make some. The search field there finds words in titles, English and Vietnamese, also without accents, and opens the note at the line. Right-click a meeting or folder, or press Control-Return on it, to rename, move or delete it. A note can be copied, or saved as plain text or Markdown with **Export…**. Sound becomes text on this Mac, and nothing is sent anywhere. The text and its Vietnamese stay in the profile. The sound is not kept unless you turn on Keep Audio in Settings.

To try the app without recording anyone, quit and open the sample meeting. It has made-up sound, words and translations, opens no microphone and needs a separate profile:

```sh
open -n apps/turnlilt/.build/Turnlilt.app --args --profile "$profile" --sample-meeting
```

The panel shows the call in English while it is said, and each finished sentence in Vietnamese. Scroll up over the panel to read the meeting from its start, and choose **Back to now** to return. Point at the panel to change the text size, the opacity or **Show Vietnamese**, which are in Settings too. Choose **Turnlilt > Sample Data > Break Translation** to see captions without Vietnamese, or **Break Transcript** to see what happens without a speech engine. Drag the panel, quit, and repeat the command with the same profile. The panel should return to the same place. Control-Shift-Command-H hides it from any app, and **Turnlilt > Show Captions** brings it back. Change the shortcut in Settings.

When this version opens a profile from an earlier one, it keeps a copy of the old data beside the new data, in a file such as `turnlilt.sqlite3.v2-backup`, named after the old version. An older profile gets one copy for each version it passes. It never replaces an existing file. If the name is taken, a number follows it, as in `turnlilt.sqlite3.v1-backup-2`. The copies stay until you delete a meeting. They still have its words, so they go with it, and after that there is no way back to the earlier version.

To go back to a backup, quit Turnlilt first. Set `profile` to the profile folder and `backup` to the name of the copy, then run the block below. Without `--profile`, the folder is `com.itsthangtran.turnlilt` in `Library/Application Support` of your home folder. The block moves the current store and its `-journal`, `-wal` and `-shm` files into a new folder and puts the backup in their place. **Never copy a backup over the store while one of those files is still there.** SQLite can then mix newer data into the backup without any error.

```sh
(
  set -e
  cd "$profile"
  test -f "$backup"
  newer=$(mktemp -d ./newer-store.XXXXXX)
  for file in turnlilt.sqlite3 turnlilt.sqlite3-journal turnlilt.sqlite3-wal turnlilt.sqlite3-shm; do
    if [ -e "$file" ]; then mv "$file" "$newer/"; fi
  done
  cp "$backup" turnlilt.sqlite3
)
```

The next start updates the restored store again. Recordings stay in the `media` folder. To undo the restore, quit Turnlilt, delete the same four files from the profile and move everything in the `newer-store` folder back, all together. Turnlilt never looks into that folder, so a meeting that you delete later stays in it.

## Check the portable core

```sh
cargo test --locked --no-fail-fast -p turnlilt-core
node scripts/check-core-dependencies.mjs
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
```

The [platform boundary](docs/architecture/platform-boundary.md) pairs one portable Rust core with an app for each system. Only the macOS app is in scope. Testing the core on Windows and Linux does not imply an app release there.

- [Design guide](docs/README.md): product flow, architecture, decisions and evidence standards.
- [Delivery plan](plans/261215-1455-turnlilt/plan.md): sprint backlog, dependencies and review gates.
- [Agent context](AGENTS.md): scope and safety rules for contributors using coding agents.
