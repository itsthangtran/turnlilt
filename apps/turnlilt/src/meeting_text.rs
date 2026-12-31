//! The words and signs for a [`MeetingState`]. Decides nothing about recording: the same state
//! always gives the same words.

use std::fmt;
use std::time::{Duration, SystemTime};

use turnlilt_core::audio::{EndCause, InputProblem};
use turnlilt_core::session::{
    Access, Blocker, InputCause, InputState, KeptAudio as Audio, MeetingState, MissingAudio,
    Outcome, OutcomeKind, Phase, Problem, Source,
};
use turnlilt_core::speech::{SHORT_LOSS, SpeechState};
use turnlilt_core::{KeepAudio, KeptAudio, Recovered, State};

use crate::controls::Icon;
use crate::note::{Clock, epoch_ms};

/// Everything that is always at hand: the menu bar item, its menu and the panel.
#[derive(Debug, Default)]
pub struct Shown {
    pub menu: Menu,
    pub glyph: Glyph,
    pub panel: Panel,
}

/// `keeps_audio` tells whether the running meeting keeps its audio.
pub fn shown(
    state: &State,
    keeps_audio: bool,
    panel_visible: bool,
    clock: &Clock,
    now: SystemTime,
) -> Shown {
    if state.broken {
        return broken(state.meeting.indicator);
    }
    let meeting = &state.meeting;
    let mut shown = Shown {
        menu: menu(meeting, panel_visible, now),
        glyph: glyph(meeting),
        panel: panel(meeting),
    };
    shown.menu.silence = silence(meeting, clock, now);
    shown.panel.hint.clone_from(&shown.menu.silence);
    if shown.menu.offers_start {
        shown.menu.keeps = keeps(state.preferences.keep_audio);
    }
    let Some(speech) = speech(state, keeps_audio) else {
        return shown;
    };
    if meeting.phase == Phase::Recording {
        let words = speech.words.clone();
        if speech.is_warning {
            let message = shown.panel.message.take();
            shown.panel.message = Some(match message {
                Some((sign, message)) => (sign, format!("{message} {words}")),
                None => (Icon::Warning, words),
            });
            shown.panel.microphone = false;
            if shown.glyph.symbol == Some("record.circle") {
                shown.glyph.symbol = Some("exclamationmark.circle");
                shown.glyph.label += " without a transcript";
            }
        } else {
            shown.panel.hint = Some(words);
        }
    }
    shown.menu.speech = Some(speech);
    shown
}

/// The page of System Settings that can remove a blocker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    MicrophoneAccess,
    SystemAudioAccess,
    Sound,
}

impl Fix {
    /// How to get there by hand, for when macOS does not open the page.
    pub const fn path(self) -> &'static str {
        match self {
            Self::MicrophoneAccess => {
                "Couldn’t open System Settings. Go to Privacy & Security > Microphone there."
            }
            Self::SystemAudioAccess => {
                "Couldn’t open System Settings. Go to Privacy & Security > Screen & System Audio Recording there."
            }
            Self::Sound => "Couldn’t open System Settings. Go to Sound there.",
        }
    }

    const fn of(blocker: Blocker) -> Option<Self> {
        match blocker {
            Blocker::PermissionDenied { source } => Some(match source {
                Source::Microphone => Self::MicrophoneAccess,
                Source::SystemAudio => Self::SystemAudioAccess,
            }),
            Blocker::NotConnected { .. } => Some(Self::Sound),
            Blocker::CheckTimedOut
            | Blocker::PlaceMissing
            | Blocker::SetupNotSaved
            | Blocker::DidNotOpen { .. }
            | Blocker::InputMayBeOpen { .. }
            | Blocker::PreviousNotSaved => None,
        }
    }
}

// Menu bar

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyph {
    /// An SF Symbol. `None` shows the mark alone.
    pub symbol: Option<&'static str>,
    /// What VoiceOver says for the menu bar item.
    pub label: String,
}

impl Default for Glyph {
    fn default() -> Self {
        Self {
            symbol: None,
            label: "Turnlilt".to_owned(),
        }
    }
}

/// A circle means that an input is or may be open. Only the core's indicator decides that.
pub fn glyph(state: &MeetingState) -> Glyph {
    let glyph = |symbol, detail: &str| Glyph {
        symbol,
        label: match detail {
            "" => "Turnlilt".to_owned(),
            _ => format!("Turnlilt, {detail}"),
        },
    };
    let waits = records_nothing(state);
    if state.indicator || waits {
        let trouble = if state.indicator {
            Some("exclamationmark.circle")
        } else {
            Some("exclamationmark.triangle")
        };
        let recording = if waits { "not recording" } else { "recording" };
        return match &state.problem {
            Some(Problem::InputMayBeOpen {
                source: Source::Microphone,
            }) => glyph(trouble, "the microphone may still be on"),
            Some(Problem::InputMayBeOpen {
                source: Source::SystemAudio,
            }) => glyph(trouble, "system audio may still be recording"),
            Some(Problem::InputMissing { source }) => glyph(
                trouble,
                &format!("{recording}, {}", spoken(missing(*source, state))),
            ),
            Some(Problem::SwitchBlocked { .. }) => {
                glyph(trouble, &format!("{recording}, couldn’t switch"))
            }
            _ if waits => glyph(trouble, recording),
            Some(Problem::NotStarted { .. } | Problem::NextNotStarted { .. }) | None => {
                glyph(Some("record.circle"), recording)
            }
        };
    }
    let outcome = state.outcome.as_ref().filter(|it| !is_complete(it));
    let attention = match (&state.problem, outcome.map(|it| it.kind)) {
        (Some(Problem::NotStarted { blocker }), _) => spoken(reason(*blocker)),
        (Some(Problem::NextNotStarted { .. }), _) => "the next meeting did not start".to_owned(),
        (_, Some(OutcomeKind::Saved)) => "part of a meeting wasn’t recorded".to_owned(),
        (_, Some(OutcomeKind::WordsMissing)) => "some words of a meeting are missing".to_owned(),
        (_, Some(OutcomeKind::NothingTranscribed)) => "nothing from a meeting was kept".to_owned(),
        (_, Some(OutcomeKind::Incomplete)) => "a meeting stopped early".to_owned(),
        (_, Some(OutcomeKind::NotSaved)) => "a meeting couldn’t be saved".to_owned(),
        _ => return glyph(None, ""),
    };
    glyph(Some("exclamationmark.triangle"), &attention)
}

/// A sentence as part of a longer label.
fn spoken(sentence: &str) -> String {
    let text = sentence.strip_suffix('.').unwrap_or(sentence);
    let mut rest = text.chars();
    let first = rest.next().into_iter().flat_map(char::to_lowercase);
    first.chain(rest).collect()
}

// Menu

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Menu {
    /// "Recording · 12 min", "Not recording right now" or "Saving…".
    pub header: Option<String>,
    pub problem: Option<String>,
    /// Why, when `problem` alone does not say it.
    pub detail: Option<&'static str>,
    pub fix: Option<Fix>,
    /// An input that this recording lost, when `problem` is about something else.
    pub lost: Option<&'static str>,
    /// From [`silence`].
    pub silence: Option<String>,
    /// From [`speech`]. Below Start, or while a meeting records.
    pub speech: Option<Speech>,
    /// That the audio of the next meeting is kept. Below Start.
    pub keeps: Option<String>,
    /// How the last meeting ended. Only while the panel does not show it.
    pub outcome: Option<String>,
    pub outcome_failed: bool,
    pub offers_start: bool,
    pub offers_stop: bool,
    pub offers_switch: bool,
    pub offers_keep_recording: bool,
    pub offers_dismiss: bool,
}

/// Without the texts, because they can name a meeting or say what was said in it.
impl fmt::Debug for Menu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Menu")
            .field("fix", &self.fix)
            .field("lost", &self.lost)
            .field("outcome_failed", &self.outcome_failed)
            .field("offers_start", &self.offers_start)
            .field("offers_stop", &self.offers_stop)
            .field("offers_switch", &self.offers_switch)
            .field("offers_keep_recording", &self.offers_keep_recording)
            .field("offers_dismiss", &self.offers_dismiss)
            .finish_non_exhaustive()
    }
}

pub fn menu(state: &MeetingState, panel_visible: bool, now: SystemTime) -> Menu {
    let header = match state.phase {
        Phase::Recording => Some(recording(state, now)),
        Phase::Stopping => Some("Saving…".to_owned()),
        Phase::Idle | Phase::Preparing => None,
    };
    let (problem, detail, blocker) = match &state.problem {
        Some(Problem::InputMayBeOpen { source }) => {
            (Some(may_be_open(*source).to_owned()), None, None)
        }
        Some(Problem::InputMissing { source }) => {
            (Some(missing(*source, state).to_owned()), None, None)
        }
        Some(Problem::NotStarted { blocker }) => {
            (Some(reason(*blocker).to_owned()), None, Some(*blocker))
        }
        Some(Problem::SwitchBlocked { blocker, .. }) => (
            Some(switch_blocked(state)),
            Some(reason(*blocker)),
            Some(*blocker),
        ),
        Some(Problem::NextNotStarted { title, blocker }) => (
            Some(next_not_started(title.as_str(), state.outcome.as_ref())),
            // The sentence about the meeting before it already says this.
            (*blocker != Blocker::PreviousNotSaved).then(|| reason(*blocker)),
            Some(*blocker),
        ),
        None => (None, waiting(state).map(|(_, why)| why), None),
    };
    let next_failed = matches!(state.problem, Some(Problem::NextNotStarted { .. }));
    let outcome = state
        .outcome
        .as_ref()
        .filter(|_| !panel_visible && state.phase == Phase::Idle && !next_failed);
    let is_action = matches!(
        state.problem,
        Some(
            Problem::NotStarted { .. }
                | Problem::NextNotStarted { .. }
                | Problem::SwitchBlocked { .. }
        )
    );
    let fix = match waiting(state) {
        Some((source, _)) => Fix::of(Blocker::PermissionDenied { source }),
        None => blocker.and_then(Fix::of),
    };
    let records = state.phase == Phase::Recording;
    Menu {
        header,
        problem,
        detail,
        fix,
        lost: also_lost(state),
        silence: None,
        speech: None,
        keeps: None,
        outcome: outcome.map(ending),
        outcome_failed: outcome.is_some_and(|it| it.kind == OutcomeKind::NotSaved),
        offers_start: state.can_start && fix.is_none(),
        offers_stop: matches!(state.phase, Phase::Preparing | Phase::Recording),
        offers_switch: records && state.switch.is_none(),
        offers_keep_recording: records && state.switch.is_some(),
        // A complete meeting goes away by itself.
        offers_dismiss: is_action || outcome.is_some_and(|it| !is_complete(it)),
    }
}

// Panel

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Controls {
    /// Hide and Stop, on hover and focus.
    #[default]
    Meeting,
    /// Hide, on hover and focus. There is nothing left to stop.
    Saving,
    /// Dismiss, always.
    Outcome,
}

/// What the panel shows about the recording.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Panel {
    /// Shows above the caption. Never cut off.
    pub message: Option<(Icon, String)>,
    /// Shows there too, but gives way to a message.
    pub hint: Option<String>,
    /// Whether captions may still show.
    pub keeps_captions: bool,
    pub controls: Controls,
    /// Whether the microphone records.
    pub microphone: bool,
}

impl fmt::Debug for Panel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Panel")
            .field("keeps_captions", &self.keeps_captions)
            .field("controls", &self.controls)
            .field("microphone", &self.microphone)
            .finish_non_exhaustive()
    }
}

pub fn panel(state: &MeetingState) -> Panel {
    let records = state.phase == Phase::Recording;
    let message = match &state.problem {
        Some(Problem::InputMayBeOpen { source }) => {
            Some((Icon::Warning, may_be_open(*source).to_owned()))
        }
        Some(Problem::InputMissing { source }) if records => {
            let lost = missing(*source, state);
            let words = match source {
                _ if records_nothing(state) => lost.to_owned(),
                Source::Microphone => format!("{lost} Others are still being recorded."),
                Source::SystemAudio => format!("{lost} Your microphone is still being recorded."),
            };
            Some((Icon::Warning, words))
        }
        Some(Problem::SwitchBlocked { blocker, .. }) => Some((
            Icon::Warning,
            format!("{} {}", switch_blocked(state), reason(*blocker)),
        )),
        Some(Problem::NextNotStarted { title, .. }) if state.phase == Phase::Idle => {
            let outcome = state.outcome.as_ref();
            let failed = outcome.is_some_and(|it| it.kind == OutcomeKind::NotSaved);
            let sign = if failed { Icon::Error } else { Icon::Warning };
            Some((sign, next_not_started(title.as_str(), outcome)))
        }
        _ if state.phase == Phase::Stopping => Some((Icon::Busy, "Saving…".to_owned())),
        _ if records => None,
        _ if let Some((_, why)) = waiting(state) => Some((Icon::Busy, why.to_owned())),
        _ => state
            .outcome
            .as_ref()
            .map(|outcome| (outcome_icon(outcome), ending(outcome))),
    };
    let message = match (message, also_lost(state)) {
        (Some((icon, message)), Some(lost)) => Some((icon, format!("{message} {lost}"))),
        (None, Some(lost)) => Some((Icon::Warning, lost.to_owned())),
        (message, None) => message,
    };
    let message = match message {
        Some((icon, message)) if records_nothing(state) => Some((
            icon,
            format!("{message} Nothing is being recorded right now."),
        )),
        message => message,
    };
    let plain = message.is_none();
    Panel {
        message,
        hint: None,
        keeps_captions: records || plain,
        controls: match state.phase {
            Phase::Preparing | Phase::Recording => Controls::Meeting,
            Phase::Stopping => Controls::Saving,
            Phase::Idle if plain => Controls::Meeting,
            Phase::Idle => Controls::Outcome,
        },
        microphone: plain
            && state
                .inputs
                .iter()
                .any(|input| input.source == Source::Microphone && input.state == InputState::Open),
    }
}

/// What to do once the core broke. Nothing else in its state matters then.
pub const BROKEN: (&str, &str) = (
    "Turnlilt can’t record any more.",
    "Quit and open it again. It then recovers what was saved.",
);

/// `may_hear` tells whether an input is or may be open.
fn broken(may_hear: bool) -> Shown {
    let (problem, advice) = BROKEN;
    let menu = Menu {
        problem: Some(problem.to_owned()),
        detail: Some(advice),
        ..Menu::default()
    };
    let (symbol, label) = if may_hear {
        (
            "exclamationmark.circle",
            "Turnlilt can’t record any more, an input may still be on",
        )
    } else {
        ("exclamationmark.triangle", "Turnlilt can’t record any more")
    };
    let glyph = Glyph {
        symbol: Some(symbol),
        label: label.to_owned(),
    };
    let panel = Panel {
        message: Some((Icon::Error, format!("{problem} {advice}"))),
        hint: None,
        keeps_captions: false,
        // There is nothing to stop, and dismissing would repair nothing.
        controls: Controls::Saving,
        microphone: false,
    };
    Shown { menu, glyph, panel }
}

/// Whether all of the meeting was recorded and saved, so that the user need not learn anything.
pub fn is_complete(outcome: &Outcome) -> bool {
    outcome.kind == OutcomeKind::Saved
        && not_recorded(&outcome.missing).is_none()
        && audio_lost(outcome.audio, &outcome.missing).is_none()
}

pub fn outcome_icon(outcome: &Outcome) -> Icon {
    match outcome.kind {
        OutcomeKind::Saved if is_complete(outcome) => Icon::Done,
        OutcomeKind::NotSaved => Icon::Error,
        _ => Icon::Warning,
    }
}

// Questions

#[derive(Clone, PartialEq, Eq)]
pub struct Question {
    pub question: String,
    pub detail: String,
    pub confirm: &'static str,
    /// The default, which changes nothing.
    pub cancel: &'static str,
}

impl fmt::Debug for Question {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Question").finish_non_exhaustive()
    }
}

pub fn switch_question(from: &str, to: &str) -> Question {
    let from = short(from);
    Question {
        question: format!("Stop {from} and start {}?", short(to)),
        detail: format!("{from} will be saved first."),
        confirm: "Stop and Start",
        cancel: "Keep Recording",
    }
}

// Sentences

/// The meeting goes on, but every input is lost. One of them may come back.
pub fn records_nothing(state: &MeetingState) -> bool {
    let may_record = |it: InputState| matches!(it, InputState::Open | InputState::MayBeOpen);
    state.phase == Phase::Recording && !state.inputs.iter().any(|it| may_record(it.state))
}

const MINUTE: Duration = Duration::from_secs(60);

/// "Recording · 12 min".
pub fn recording(state: &MeetingState, now: SystemTime) -> String {
    if records_nothing(state) {
        return "Not recording right now".to_owned();
    }
    let started = state.meeting.as_ref().and_then(|it| it.started_at);
    let elapsed = started.and_then(|started| now.duration_since(started).ok());
    format!("Recording · {}", length(elapsed.unwrap_or_default()))
}

/// How long until [`recording`] says another minute. `None` when no meeting records.
pub fn until_next_minute(state: &MeetingState, now: SystemTime) -> Option<Duration> {
    let started = state
        .meeting
        .as_ref()
        .filter(|_| state.phase == Phase::Recording)?
        .started_at?;
    let elapsed = now.duration_since(started).unwrap_or_default();
    Some(MINUTE - Duration::from_nanos((elapsed.as_nanos() % MINUTE.as_nanos()) as u64))
}

pub const fn may_be_open(source: Source) -> &'static str {
    match source {
        Source::Microphone => "The microphone may still be on. Quit Turnlilt to turn it off.",
        Source::SystemAudio => "System audio may still be recording. Quit Turnlilt to stop it.",
    }
}

/// Why a running meeting has no sound from this input. Names a cause only when macOS told it.
pub fn missing(source: Source, state: &MeetingState) -> &'static str {
    let input = state.inputs.iter().find(|input| input.source == source);
    let never_opened = input.is_some_and(|input| input.state == InputState::Missing);
    let (microphone, system) = match input.and_then(|input| input.cause) {
        Some(InputCause::NotOpened(InputProblem::Denied)) => {
            ("Microphone access is off.", "System audio access is off.")
        }
        Some(InputCause::NotOpened(InputProblem::NotConnected)) => (
            "No microphone is connected.",
            "System audio isn’t available.",
        ),
        Some(InputCause::Ended(EndCause::AccessLost { .. })) => (
            "Microphone access was turned off.",
            "System audio access was turned off.",
        ),
        Some(InputCause::Ended(EndCause::DeviceGone)) => {
            ("Microphone disconnected.", "System audio stopped.")
        }
        _ if never_opened => ("The microphone didn’t open.", "System audio didn’t open."),
        _ => ("The microphone stopped.", "System audio stopped."),
    };
    match source {
        Source::Microphone => microphone,
        Source::SystemAudio => system,
    }
}

/// A meeting that does not start yet, because an input gives nothing. macOS does not tell whether it
/// is asking the user or access is off.
pub fn waiting(state: &MeetingState) -> Option<(Source, &'static str)> {
    let mut inputs = state.inputs.iter();
    let input = inputs.find(|input| input.access == Some(Access::Needed))?;
    let why = match input.source {
        Source::Microphone => {
            "Turnlilt can’t hear the microphone yet. Allow access if macOS asks, or turn it on in System Settings."
        }
        Source::SystemAudio => {
            "Turnlilt can’t hear this Mac yet. Allow access if macOS asks, or turn it on in System Settings."
        }
    };
    (state.phase == Phase::Preparing).then_some((input.source, why))
}

/// A Mac that plays nothing for less than this is not worth a word.
const SILENCE: Duration = Duration::from_secs(60);

/// How long until [`silence`] says something. `None` when it already does, or never will.
pub fn until_silence(state: &MeetingState, now: SystemTime) -> Option<Duration> {
    let since = state.silent_since?;
    let quiet = now.duration_since(since).unwrap_or_default();
    SILENCE.checked_sub(quiet).filter(|left| !left.is_zero())
}

/// "No sound from this Mac since 14:05". Not a problem: a Mac that plays nothing looks the same.
pub fn silence(state: &MeetingState, clock: &Clock, now: SystemTime) -> Option<String> {
    let since = state
        .silent_since
        .filter(|_| state.phase == Phase::Recording)?;
    let quiet = now.duration_since(since).ok()?;
    let since = clock.time(epoch_ms(since));
    (quiet >= SILENCE).then(|| format!("No sound from this Mac since {since}"))
}

/// The core names one problem at a time. A gap in the recording must show beside any other.
pub fn also_lost(state: &MeetingState) -> Option<&'static str> {
    let named = match state.problem {
        Some(Problem::InputMissing { source } | Problem::InputMayBeOpen { source }) => Some(source),
        _ => None,
    };
    let mut inputs = state.inputs.iter();
    let lost = inputs.find(|input| {
        matches!(input.state, InputState::Missing | InputState::Lost) && Some(input.source) != named
    })?;
    (state.phase == Phase::Recording).then(|| missing(lost.source, state))
}

fn switch_blocked(state: &MeetingState) -> String {
    let title = state
        .meeting
        .as_ref()
        .map(|meeting| short(meeting.title.as_str()));
    let title = title.unwrap_or_else(|| "This meeting".to_owned());
    if records_nothing(state) {
        return format!("Couldn’t switch. {title} is not over.");
    }
    format!("Couldn’t switch. {title} is still recording.")
}

fn next_not_started(title: &str, after: Option<&Outcome>) -> String {
    let next = format!("{} did not start.", short(title));
    let Some(outcome) = after else { return next };
    let previous = short(outcome.title.as_str());
    let previous = match outcome.kind {
        OutcomeKind::Saved => format!("{previous} is saved."),
        OutcomeKind::WordsMissing => {
            let audio = audio(outcome.audio);
            format!("{previous} is saved. {WORDS_MISSING} {audio}")
        }
        OutcomeKind::NothingTranscribed => {
            format!("Nothing from {previous} was kept. {NOTHING_KEPT}")
        }
        OutcomeKind::Incomplete => {
            let at = clock(outcome.length);
            format!("{previous} stopped at {at}. Everything before that is saved.")
        }
        OutcomeKind::NotSaved => format!("{previous} couldn’t be saved."),
    };
    format!("{} {next}", with_missing(previous, outcome))
}

/// At the end, in the middle or everywhere. The note shows where.
pub const WORDS_MISSING: &str = "Some words are missing.";

/// Why nothing of a meeting is left. It names no cause, because the meeting may have been silent.
pub const NOTHING_KEPT: &str = "There is no transcript, and Keep Audio was off.";

/// What the inputs did not record, or nothing if that is less than a second for each.
pub fn not_recorded(missing: &[MissingAudio]) -> Option<String> {
    let sentence = |it: &MissingAudio| {
        let (whole, part, pieces) = match it.source {
            Source::Microphone => (
                "Your voice wasn’t recorded.",
                "Your voice is",
                "Your voice has",
            ),
            Source::SystemAudio => (
                "Others weren’t recorded.",
                "Others are",
                "The audio of others has",
            ),
        };
        if it.whole {
            return whole.to_owned();
        }
        let lost = lost_length(it.length);
        // None of them is long enough to cost a word, so this must not sound like it.
        if it.most_at_once < SHORT_LOSS {
            return format!("{pieces} short gaps, {lost} in all.");
        }
        format!("{part} missing for {lost}.")
    };
    let told = missing
        .iter()
        .filter(|it| it.whole || it.length >= Duration::from_secs(1));
    let sentences: Vec<_> = told.map(sentence).collect();
    (!sentences.is_empty()).then(|| sentences.join(" "))
}

/// Adds what the inputs did not record, if anything of the meeting is left.
fn with_missing(sentence: String, outcome: &Outcome) -> String {
    let is_left = !matches!(
        outcome.kind,
        OutcomeKind::NotSaved | OutcomeKind::NothingTranscribed
    );
    // Words that are missing always say what became of the audio.
    let lost = audio_lost(outcome.audio, &outcome.missing)
        .filter(|_| outcome.kind != OutcomeKind::WordsMissing)
        .map(str::to_owned);
    let more = not_recorded(&outcome.missing).into_iter().chain(lost);
    more.filter(|_| is_left).fold(sentence, |sentence, more| {
        let stop = if sentence.ends_with('.') { "" } else { "." };
        format!("{sentence}{stop} {more}")
    })
}

/// What the user must know about the transcript, before a meeting or while it runs.
#[derive(Clone, PartialEq, Eq)]
pub struct Speech {
    pub words: String,
    /// Without it nothing is wrong, and it passes by itself.
    pub is_warning: bool,
}

impl fmt::Debug for Speech {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Speech")
            .field("is_warning", &self.is_warning)
            .finish_non_exhaustive()
    }
}

/// `keeps_audio` tells whether the running meeting keeps its audio.
pub fn speech(state: &State, keeps_audio: bool) -> Option<Speech> {
    let records = state.meeting.phase == Phase::Recording;
    if !records && !state.meeting.can_start {
        return None;
    }
    let words = match state.speech {
        SpeechState::Ready => return None,
        SpeechState::Loading => "Getting the transcript ready…",
        SpeechState::NotWorking if records_nothing(&state.meeting) => {
            "There is no transcript right now."
        }
        SpeechState::NotWorking if records && keeps_audio => {
            "There is no transcript right now. Recording continues."
        }
        SpeechState::NotWorking if records => {
            "There is no transcript right now. Recording continues. What is said now won’t be kept, because Keep Audio is off."
        }
        SpeechState::NotWorking if state.preferences.keep_audio == KeepAudio::Off => {
            "Turnlilt can’t transcribe on this Mac right now. Nothing of a meeting would be kept, because Keep Audio is off."
        }
        SpeechState::NotWorking => "Turnlilt can’t transcribe on this Mac right now.",
    };
    Some(Speech {
        words: words.to_owned(),
        is_warning: state.speech == SpeechState::NotWorking,
    })
}

/// What stays on this Mac besides the note, before a meeting starts.
fn keeps(keep_audio: KeepAudio) -> Option<String> {
    let until = match keep_audio {
        KeepAudio::Off => return None,
        KeepAudio::Days7 => "for 7 days",
        KeepAudio::Days30 => "for 30 days",
        KeepAudio::Days90 => "for 90 days",
        KeepAudio::UntilDeleted => "until you delete it",
    };
    Some(format!("The audio will be kept {until}."))
}

pub const fn audio(audio: Audio) -> &'static str {
    match audio {
        Audio::Kept => "The audio was kept.",
        Audio::Partly {
            missing: Source::Microphone,
        } => "Only the audio of others was kept.",
        Audio::Partly {
            missing: Source::SystemAudio,
        } => "Only the audio of your voice was kept.",
        Audio::NotKept => "The audio wasn’t kept.",
        Audio::Unavailable => "The audio can’t be found.",
        Audio::Deleted => "The audio was deleted.",
    }
}

/// What became of audio that should be there. Nothing for a source that was never recorded, because
/// [`not_recorded`] already says that.
pub fn audio_lost(kept: Audio, missing: &[MissingAudio]) -> Option<&'static str> {
    let is_lost = match kept {
        Audio::Partly { missing: source } => {
            !missing.iter().any(|it| it.source == source && it.whole)
        }
        Audio::Unavailable => true,
        Audio::Kept | Audio::NotKept | Audio::Deleted => false,
    };
    is_lost.then(|| audio(kept))
}

/// How a meeting ended.
pub fn ending(outcome: &Outcome) -> String {
    let ending = match outcome.kind {
        OutcomeKind::Saved => format!("Saved · {}", length(outcome.length)),
        OutcomeKind::WordsMissing => {
            let (length, audio) = (length(outcome.length), audio(outcome.audio));
            format!("Saved · {length}. {WORDS_MISSING} {audio}")
        }
        OutcomeKind::NothingTranscribed => {
            format!("Nothing from this meeting was kept. {NOTHING_KEPT}")
        }
        OutcomeKind::Incomplete => {
            let at = clock(outcome.length);
            format!("Stopped at {at}. Everything before that is saved.")
        }
        OutcomeKind::NotSaved => "This meeting couldn’t be saved.".to_owned(),
    };
    with_missing(ending, outcome)
}

/// The number of lines from [`earlier`].
pub const EARLIER: usize = 4;

/// What an earlier launch left behind: a meeting that was cut off, audio that no meeting shows,
/// audio that is past its time, and files that this launch could not check. Only tells, and waits
/// until no meeting runs.
pub fn earlier(state: &State) -> [Option<String>; EARLIER] {
    if state.meeting.phase != Phase::Idle {
        return Default::default();
    }
    let undeleted = "Audio past its time couldn’t be deleted yet. Turnlilt tries again every hour.";
    let unchecked =
        "Some audio files couldn’t be checked. Turnlilt tries again the next time it opens.";
    [
        cut_off(&state.recovered),
        kept_audio(&state.kept_audio),
        (state.undeleted_audio > 0).then(|| undeleted.to_owned()),
        (state.media_problems > 0).then(|| unchecked.to_owned()),
    ]
}

fn cut_off(meetings: &[Recovered]) -> Option<String> {
    let lost = meetings
        .iter()
        .filter(|it| it.kind == OutcomeKind::NotSaved);
    let (count, lost) = (meetings.len(), lost.count());
    Some(match (meetings, lost) {
        ([], _) => return None,
        ([meeting], 0) => {
            let at = clock(meeting.length);
            format!("An earlier meeting stopped at {at}. Everything before that is saved.")
        }
        ([_], _) => "An earlier meeting couldn’t be saved.".to_owned(),
        (_, 0) => {
            format!("{count} earlier meetings stopped early. Everything before that is saved.")
        }
        (_, lost) if lost == count => format!("{count} earlier meetings couldn’t be saved."),
        (_, lost) => format!("{count} earlier meetings stopped early. {lost} couldn’t be saved."),
    })
}

fn kept_audio(recordings: &[KeptAudio]) -> Option<String> {
    let size = size(recordings.iter().map(|it| it.bytes).sum());
    kept_without_meeting(recordings.len()).map(|kept| format!("{kept} · {size}."))
}

/// Without its full stop, because the menu adds the size.
pub fn kept_without_meeting(recordings: usize) -> Option<String> {
    match recordings {
        0 => None,
        1 => Some("Audio of an earlier recording is still on this Mac without its meeting".into()),
        count => Some(format!(
            "Audio of {count} earlier recordings is still on this Mac without their meetings"
        )),
    }
}

/// As Finder counts: 1 MB is a million bytes.
pub fn size(bytes: u64) -> String {
    match bytes / 1_000_000 {
        0 => "under 1 MB".to_owned(),
        megabytes @ 1..1000 => format!("{megabytes} MB"),
        megabytes => format!("{}.{} GB", megabytes / 1000, megabytes % 1000 / 100),
    }
}

pub const fn reason(blocker: Blocker) -> &'static str {
    use Source::{Microphone, SystemAudio};
    match blocker {
        Blocker::PermissionDenied { source: Microphone } => "Microphone access is off.",
        Blocker::PermissionDenied {
            source: SystemAudio,
        } => "System audio access is off.",
        Blocker::NotConnected { source: Microphone } => "No microphone is connected.",
        Blocker::NotConnected {
            source: SystemAudio,
        } => "System audio isn’t available.",
        Blocker::CheckTimedOut => "The permission check took too long.",
        Blocker::PlaceMissing => "The folder for this meeting is missing.",
        Blocker::SetupNotSaved => "The new meeting couldn’t be saved, so recording didn’t start.",
        Blocker::DidNotOpen { source: Microphone } => {
            "The microphone didn’t open, so recording didn’t start."
        }
        Blocker::DidNotOpen {
            source: SystemAudio,
        } => "System audio didn’t open, so recording didn’t start.",
        Blocker::InputMayBeOpen { source: Microphone } => {
            "An earlier recording may still be using the microphone."
        }
        Blocker::InputMayBeOpen {
            source: SystemAudio,
        } => "An earlier recording may still be using system audio.",
        Blocker::PreviousNotSaved => "The meeting before it wasn’t saved completely.",
    }
}

/// Titles come from calendars and can be long. The words around them must stay readable. An accent
/// that is stored apart from its letter never counts and is never cut off.
fn short(title: &str) -> String {
    const LONGEST: usize = 30;
    let is_accent = |letter: char| ('\u{300}'..='\u{36F}').contains(&letter);
    let mut letters = title.char_indices().filter(|(_, it)| !is_accent(*it));
    let Some((cut, _)) = letters.nth(LONGEST - 1) else {
        return title.to_owned();
    };
    match letters.next() {
        None => title.to_owned(),
        Some(_) => format!("{}…", title[..cut].trim_end()),
    }
}

/// "42 min" or "1 h 5 min". Never rounds up.
pub fn length(length: Duration) -> String {
    let minutes = length.as_secs() / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => "under 1 min".to_owned(),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// How much is missing: "under 1 s", "12 s", "12 min 30 s" or "1 h 5 min". Never says less than it is.
pub fn lost_length(lost: Duration) -> String {
    let seconds = lost.as_secs() + u64::from(lost.subsec_nanos() > 0);
    match (seconds / 60, seconds % 60) {
        _ if lost < Duration::from_secs(1) => "under 1 s".to_owned(),
        (0, seconds) => format!("{seconds} s"),
        (minutes @ 1..60, 1..) => format!("{minutes} min {} s", seconds % 60),
        _ => length(Duration::from_secs(seconds.next_multiple_of(60))),
    }
}

/// "31:02" or "1:31:02".
pub fn clock(at: Duration) -> String {
    let seconds = at.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

#[cfg(test)]
#[path = "meeting_text_tests.rs"]
mod tests;
