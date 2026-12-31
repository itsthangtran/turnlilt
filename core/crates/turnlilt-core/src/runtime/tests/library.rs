//! From the live captions to the note, through Stop, and what the windows of the library ask.

use super::words::{Engine, listening};
use super::*;
use crate::ErrorCode;
use crate::caption::{TranslationEvent, TranslationRequest};
use crate::captions::Captions;
use crate::notes::{NoteId, NoteSummary, Sentence, SessionState};

const SYSTEM: Source = Source::SystemAudio;

/// The captions of a client, and a translator that answers when the test says so.
struct Screen {
    captions: Captions,
    /// What the translator works on.
    asked: Option<TranslationRequest>,
}

impl Screen {
    fn new() -> Self {
        let mut captions = Captions::default();
        captions.set_vietnamese(true);
        Self {
            captions,
            asked: None,
        }
    }

    fn follow(&mut self, core: &Core, state: &State) {
        let transcript = state.transcript.as_deref();
        self.read(core, state.meeting.generation, transcript);
    }

    /// Takes the stored words, as a client does once after Stop.
    fn reread(&mut self, core: &Core, generation: u64) {
        let note = saved(core);
        let note = core.note(&note).unwrap();
        self.read(core, Generation(generation), note.transcripts.last());
    }

    fn read(
        &mut self,
        core: &Core,
        generation: Generation,
        transcript: Option<&crate::transcript::TranscriptView>,
    ) {
        self.captions.follow(generation, transcript, Instant::now());
        self.go_on(core);
    }

    fn go_on(&mut self, core: &Core) {
        core.keep_translations(self.captions.take_whole());
        self.asked = self.captions.next_request().or(self.asked.take());
    }

    /// Answers with the words themselves, marked. Returns them.
    #[track_caller]
    fn answer(&mut self, core: &Core) -> String {
        let request = self.asked.take().expect("a sentence waits");
        let event = TranslationEvent::Translated {
            line: request.line,
            text: format!("vi {}", request.text.as_str()).into(),
        };
        self.captions.hear(event, Instant::now());
        self.go_on(core);
        request.text.as_str().to_owned()
    }
}

fn saved(core: &Core) -> NoteId {
    let state = core.state();
    state.meeting.outcome.as_ref().unwrap().saved.note
}

/// Every sentence of a note. A star says that it has the Vietnamese for exactly its words.
fn sentences(core: &Core, note: &NoteId) -> Vec<String> {
    let note = core.note(note).unwrap();
    let show = |it: &Sentence| {
        let english = it.english.as_str();
        match &it.vietnamese {
            Some(text) if text.as_str() == format!("vi {english}") => format!("*{english}"),
            Some(text) => format!("{english} / {}", text.as_str()),
            None => english.to_owned(),
        }
    };
    note.sentences.iter().flatten().map(show).collect()
}

/// Records a call in which one segment is still open, with one sentence translated on the screen.
fn first_sentence(rig: &Rig, engine: &Engine, screen: &mut Screen, generation: u64) {
    let text = "We ship it on Friday. The budget";
    let sentence = begin_with(rig, engine, screen, generation, text);
    assert_eq!(sentence, "We ship it on Friday.");
}

/// Records a call whose open segment has this text, and translates its first sentence. Returns it.
fn begin_with(
    rig: &Rig,
    engine: &Engine,
    screen: &mut Screen,
    generation: u64,
    text: &str,
) -> String {
    rig.record(Inputs::Both);
    rig.play(&BOTH, 4 * SECOND);
    engine.open(generation, SYSTEM, 1, 0);
    engine.text(generation, (SYSTEM, 1, 1), RATE, text, false);
    let state = rig.after(MS, "shown", |s| {
        s.transcript
            .as_ref()
            .is_some_and(|it| !it.segments.is_empty())
    });
    screen.follow(&rig.core, &state);
    screen.answer(&rig.core)
}

fn stop_with(rig: &Rig, engine: &Engine, generation: u64, text: &str) {
    rig.core.stop_meeting();
    rig.wait("stopped", || {
        engine.with(Generation(generation), |heard| heard.stop.is_some())
    });
    engine.text(generation, (SYSTEM, 1, 2), 2 * RATE, text, true);
    engine.finish(generation);
    assert_eq!(rig.finished().0, OutcomeKind::Saved);
}

#[test]
fn what_was_whole_on_the_screen_is_in_the_note_after_stop_and_the_rest_follows() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    let mut screen = Screen::new();
    first_sentence(&rig, &engine, &mut screen, 1);
    let text = "We ship it on Friday. The budget is too high.";
    stop_with(&rig, &engine, 1, text);
    // Nothing else is needed for the first one, so Quit would not lose it either.
    let note = saved(&rig.core);
    let expected = ["*We ship it on Friday.", "The budget is too high."];
    rig.wait("kept", || sentences(&rig.core, &note) == expected);

    // The other one was not translated yet. Its answer comes while the next meeting records.
    screen.reread(&rig.core, 1);
    assert!(screen.captions.waits());
    let mut next = Screen::new();
    first_sentence(&rig, &engine, &mut next, 2);
    let revision = rig.core.state().translations_revision;
    screen.answer(&rig.core);
    assert!(!screen.captions.waits());
    rig.until("told", |s| s.translations_revision > revision);
    stop_with(&rig, &engine, 2, "We ship it on Friday. The budget is low.");
    let other = saved(&rig.core);
    rig.core.quit();
    rig.until("may exit", |s| s.may_exit);
    drop(rig);

    let core = Core::open(profile.path()).unwrap();
    let expected = ["*We ship it on Friday.", "*The budget is too high."];
    assert_eq!(sentences(&core, &note), expected);
    let expected = ["*We ship it on Friday.", "The budget is low."];
    assert_eq!(sentences(&core, &other), expected);
}

#[test]
fn a_sentence_that_the_last_words_correct_gets_the_right_vietnamese() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    let mut screen = Screen::new();
    first_sentence(&rig, &engine, &mut screen, 1);
    stop_with(
        &rig,
        &engine,
        1,
        "We ship it on Monday. The budget is fine now.",
    );
    let note = saved(&rig.core);
    screen.reread(&rig.core, 1);
    screen.answer(&rig.core);
    screen.answer(&rig.core);
    let expected = ["*We ship it on Monday.", "*The budget is fine now."];
    rig.wait("kept", || sentences(&rig.core, &note) == expected);
}

/// The final text turns the meaning of the translated sentence around and leaves these two.
fn withdraw(live: &str, last: &str, [first, second]: [&str; 2]) {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    let mut screen = Screen::new();
    begin_with(&rig, &engine, &mut screen, 1, live);
    stop_with(&rig, &engine, 1, last);
    let note = saved(&rig.core);
    screen.reread(&rig.core, 1);
    // The newest comes first. The store takes them in order, so once it has this one, it has also
    // decided about the withdrawn one, for which no other has come yet.
    assert_eq!(screen.answer(&rig.core), second);
    let has_second = |all: &[String]| all.last() == Some(&format!("*{second}"));
    rig.wait("kept", || has_second(&sentences(&rig.core, &note)));
    let expected = [first.to_owned(), format!("*{second}")];
    assert_eq!(sentences(&rig.core, &note), expected);
    assert_eq!(screen.answer(&rig.core), first);
    assert!(!screen.captions.waits());
    let expected = [format!("*{first}"), format!("*{second}")];
    rig.wait("corrected", || sentences(&rig.core, &note) == expected);
}

#[test]
fn one_equal_word_at_the_end_does_not_keep_a_withdrawn_statement() {
    withdraw(
        "I think it is done today. I",
        "I do not think it is done today. I",
        ["I do not think it is done today.", "I"],
    );
}

#[test]
fn the_same_words_inside_of_a_longer_sentence_do_not_keep_its_vietnamese() {
    withdraw(
        "That is right for us. We agree",
        "I don't think that is right for us. We agree on it.",
        ["I don't think that is right for us.", "We agree on it."],
    );
}

#[test]
fn a_joined_sentence_is_one_in_the_note() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    let mut screen = Screen::new();
    rig.record(Inputs::Both);
    rig.play(&BOTH, 4 * SECOND);
    let texts = ["We need one more person.", "Who knows both systems."];
    for (number, text) in (1..).zip(texts) {
        engine.open(1, SYSTEM, number, u64::from(number - 1) * RATE);
        let end = u64::from(number) * RATE;
        engine.text(1, (SYSTEM, number, 1), end, text, true);
        let state = rig.after(MS, "shown", |s| {
            let segments = s.transcript.iter().flat_map(|it| &it.segments);
            segments.filter(|it| it.is_final).count() == number as usize
        });
        screen.follow(&rig.core, &state);
        screen.answer(&rig.core);
    }
    rig.core.stop_meeting();
    rig.wait("stopped", || {
        engine.with(Generation(1), |heard| heard.stop.is_some())
    });
    engine.finish(1);
    rig.finished();
    let expected = ["*We need one more person who knows both systems."];
    let note = saved(&rig.core);
    rig.wait("kept", || sentences(&rig.core, &note) == expected);
}

#[test]
fn a_translation_that_cannot_be_stored_never_touches_the_meeting() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    lock(&rig.core.store).refuse("INSERT ON translations");
    let mut screen = Screen::new();
    first_sentence(&rig, &engine, &mut screen, 1);
    // `stop_with` checks that the meeting is saved.
    let text = "We ship it on Friday. The budget is too high.";
    stop_with(&rig, &engine, 1, text);
    let note = saved(&rig.core);
    let expected = ["We ship it on Friday.", "The budget is too high."];
    assert_eq!(sentences(&rig.core, &note), expected);
    // The disk works again, and the next one brings the first one along.
    lock(&rig.core.store).allow();
    screen.reread(&rig.core, 1);
    screen.answer(&rig.core);
    let expected = ["*We ship it on Friday.", "*The budget is too high."];
    rig.wait("kept", || sentences(&rig.core, &note) == expected);
}

#[test]
fn the_list_follows_and_a_deleted_note_stays_gone() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    rig.keep_audio();
    let revision = || rig.core.state().library_revision;
    let before = revision();
    let mut screen = Screen::new();
    first_sentence(&rig, &engine, &mut screen, 1);
    let recording = |note: &NoteSummary| note.sessions[0].state == SessionState::Recording;
    rig.wait("begun", || rig.core.notes().unwrap().iter().any(recording));
    let started = revision();
    assert!(started > before);
    let note = rig.core.notes().unwrap().remove(0);
    assert!(note.is_in_use());
    let refused = rig.core.delete_note(&note.id).unwrap_err();
    assert_eq!(refused.code(), ErrorCode::NoteInUse);
    assert_eq!(revision(), started, "nothing changed");
    // Filing and naming do not wait for the end.
    let folder = rig.core.create_folder("Payments").unwrap();
    rig.core.move_note(&note.id, Some(folder)).unwrap();
    rig.core.rename_note(&note.id, "Rollout").unwrap();
    assert!(revision() >= started + 3);
    let filed = revision();
    let text = "We ship it on Friday. The budget is too high.";
    stop_with(&rig, &engine, 1, text);
    assert!(revision() > filed);
    let note = rig.core.notes().unwrap().remove(0);
    assert_eq!(
        (note.title.as_str(), note.folder),
        ("Rollout", Some(folder))
    );

    screen.reread(&rig.core, 1);
    rig.core.delete_note(&note.id).unwrap();
    screen.answer(&rig.core);
    let media = profile.path().join(MEDIA_DIR);
    assert_eq!(fs::read_dir(media).unwrap().count(), 0);
    drop(rig);
    let core = Core::open(profile.path()).unwrap();
    assert_eq!(core.notes().unwrap(), []);
    assert_eq!(core.search("Friday", 5).unwrap(), []);
    assert_eq!(core.state().kept_audio, []);
}

#[test]
fn a_search_finds_titles_and_both_languages_without_accents() {
    let profile = TempDir::new().unwrap();
    let (rig, engine) = listening(&profile);
    let mut screen = Screen::new();
    first_sentence(&rig, &engine, &mut screen, 1);
    let text = "We ship it on Friday. The budget is too high. Friday it is then.";
    stop_with(&rig, &engine, 1, text);
    let first = saved(&rig.core);
    rig.core
        .rename_note(&first, "Đường đi đợt triển khai")
        .unwrap();
    screen.reread(&rig.core, 1);
    while screen.asked.is_some() {
        screen.answer(&rig.core);
    }
    first_sentence(&rig, &engine, &mut Screen::new(), 2);
    stop_with(&rig, &engine, 2, "Nothing to say.");
    rig.wait("kept", || {
        let all = sentences(&rig.core, &first);
        all.iter().all(|it| it.starts_with('*'))
    });

    let search = |words: &str, most| rig.core.search(words, most).unwrap();
    let found = search("duong DOT", 5);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].note, found[0].lines.len()), (first, 0));
    let title = found[0].title.as_str();
    let marked = found[0].title_matches.iter().map(|it| &title[it.clone()]);
    assert_eq!(marked.collect::<Vec<_>>(), ["Đường", "đợt"]);

    // A line is the same sentence that the note shows, with the words marked in both languages.
    let found = search("fríday", 5);
    assert_eq!(found.len(), 1);
    let note = rig.core.note(&first).unwrap();
    let lines: Vec<_> = found[0].lines.iter().map(|it| &it.sentence).collect();
    assert_eq!(lines, [&note.sentences[0][0], &note.sentences[0][2]]);
    let line = &found[0].lines[0];
    assert_eq!(line.session, note.summary.sessions[0].id);
    assert_eq!(
        &line.sentence.english.as_str()[line.english[0].clone()],
        "Friday"
    );
    let vietnamese = line.sentence.vietnamese.as_ref().unwrap().as_str();
    assert_eq!(&vietnamese[line.vietnamese[0].clone()], "Friday");
    let cut = search("friday", 1).remove(0);
    assert_eq!((cut.lines.len(), cut.has_more), (1, true));

    // Together in one sentence, not only in one meeting.
    assert_eq!(search("vi budget high", 5)[0].lines.len(), 1);
    assert_eq!(search("budget friday", 5), []);
    assert_eq!(search(" ?", 5), []);
}
