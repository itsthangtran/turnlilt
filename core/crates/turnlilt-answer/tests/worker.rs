#![cfg(unix)]

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use turnlilt_answer::{AnswerWorker, Surroundings};
use turnlilt_core::answers::{
    AnswerEvent, AnswerId, AnswerProblem, Answerer, Certainty, Facts, Question, Rewording,
    SpeakingStyle, Spoken, Wording,
};
use turnlilt_core::session::Source;
use turnlilt_helper::LONGEST_QUIT;

use AnswerEvent::{Failed, Found, Sending, Worded};

const SOON: Duration = Duration::from_secs(20);
const CONFIG: &str = "export const config = {\n  maxAttempts: 3,\n};\n";

struct Mac {
    place: tempfile::TempDir,
    surroundings: Surroundings,
}

impl Mac {
    fn new() -> Self {
        let place = tempfile::tempdir().unwrap();
        let home = place.path().join("home");
        fs::create_dir_all(home.join("bin")).unwrap();
        let tests = env::current_exe().unwrap();
        let mut places = tests.ancestors().map(|it| it.join("examples/fake_claude"));
        let fake = places.find(|it| it.is_file());
        let fake = fake.expect("cargo test builds the examples");
        symlink(fake, home.join("bin/claude")).unwrap();
        let surroundings = Surroundings {
            user: "someone".into(),
            language: "en_US.UTF-8".into(),
            temporary: place.path().into(),
            programs: [home.join("bin"), "/usr/bin".into(), "/bin".into()].into(),
            finding: SOON,
            wording: SOON,
            home,
        };
        let mac = Self {
            place,
            surroundings,
        };
        mac.write("src/config.ts", CONFIG);
        mac.git(&["init", "--quiet"]);
        mac.git(&["add", "--all"]);
        mac
    }

    fn project(&self) -> PathBuf {
        self.place.path().join("project")
    }

    fn folder(&self) -> PathBuf {
        self.place.path().join("answers")
    }

    fn write(&self, name: &str, text: &str) {
        let file = self.project().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn git(&self, arguments: &[&str]) {
        let mut git = Command::new("git");
        for (name, _) in env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                git.env_remove(name);
            }
        }
        git.args(["-c", "core.excludesFile=/dev/null", "-C"]);
        git.arg(self.project()).args(arguments);
        assert!(git.status().unwrap().success());
    }

    fn note(&self, name: &str) -> String {
        fs::read_to_string(self.surroundings.home.join(name)).unwrap_or_default()
    }

    fn wait_for_note(&self, name: &str) {
        let end = Instant::now() + SOON;
        while self.note(name).is_empty() {
            assert!(Instant::now() < end, "{name}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn left_in(folder: &Path) -> Vec<PathBuf> {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|it| it.path()).collect()
    }

    fn copies(&self) -> Vec<PathBuf> {
        let mut copies = Self::left_in(&self.folder());
        copies.retain(|it| it.is_dir());
        copies
            .iter()
            .flat_map(|it| Self::left_in(it))
            .filter(|it| it.is_dir())
            .collect()
    }

    fn kept_by_claude(&self) -> Vec<PathBuf> {
        Self::left_in(&self.surroundings.home.join(".claude/projects"))
    }

    fn assert_all_processes_end(&self) {
        let end = Instant::now() + Duration::from_secs(2);
        let processes = self.note("processes");
        assert!(!processes.is_empty());
        for id in processes.lines() {
            let runs = || {
                let found = Command::new("/bin/kill").args(["-0", id]).output();
                found.unwrap().status.success()
            };
            while runs() {
                assert!(Instant::now() < end, "a process is left");
                thread::sleep(Duration::from_millis(10));
            }
        }
    }

    fn start(&self) -> Asking {
        let worker = AnswerWorker::new(self.folder(), self.surroundings.clone()).unwrap();
        let (sink, events) = mpsc::channel();
        worker.listen(Box::new(move |event| {
            let _ = sink.send(event);
        }));
        Asking {
            worker,
            events,
            project: self.project(),
        }
    }
}

struct Asking {
    worker: AnswerWorker,
    events: Receiver<AnswerEvent>,
    project: PathBuf,
}

impl Asking {
    fn ask_wishing(&self, id: u64, sentence: &str, wish: &str) {
        self.worker.ask(Question {
            id: AnswerId(id),
            folder: self.project.clone(),
            sentence: sentence.into(),
            talk: vec![Spoken {
                source: Source::Microphone,
                text: "private talk".into(),
            }],
            style: SpeakingStyle::Casual,
            instruction: wish.into(),
        });
    }

    fn ask(&self, id: u64, sentence: &str) {
        self.ask_wishing(id, sentence, "");
    }

    fn next(&self) -> AnswerEvent {
        self.events.recv_timeout(SOON).unwrap()
    }

    fn expect_sending(&self, id: u64) {
        assert_eq!(self.next(), Sending(AnswerId(id)));
    }

    fn expect_answer(&self, id: u64) -> (std::sync::Arc<Facts>, Wording) {
        self.expect_sending(id);
        let facts = match self.next() {
            Found(of, facts) if of == AnswerId(id) => facts,
            other => panic!("no facts: {other:?}"),
        };
        match self.next() {
            Worded(of, wording) if of == AnswerId(id) => (facts, wording),
            other => panic!("no words: {other:?}"),
        }
    }

    fn expect_failure(&self, id: u64, problem: AnswerProblem) {
        assert_eq!(self.next(), Failed(AnswerId(id), problem));
    }

    fn nothing_more(&self) {
        let more = self.events.recv_timeout(Duration::from_millis(300));
        assert!(more.is_err(), "{more:?}");
    }
}

#[test]
fn a_question_gets_facts_with_their_real_line_and_then_words() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask_wishing(1, "private question", "private wish");
    let (facts, wording) = asking.expect_answer(1);
    assert_eq!(facts.certainty, Certainty::FoundInCode);
    assert_eq!(facts.points[0].as_str(), "It tries 3 times.");
    assert_eq!(facts.proofs[0].file, Path::new("src/config.ts"));
    assert_eq!(facts.proofs[0].line, 2);
    assert_eq!(wording.style, SpeakingStyle::Casual);
    assert_eq!(wording.english.as_str(), "We try three times.");
    asking.worker.reword(Rewording {
        id: AnswerId(1),
        facts,
        style: SpeakingStyle::Professional,
        instruction: "".into(),
    });
    asking.expect_sending(1);
    match asking.next() {
        Worded(AnswerId(1), wording) => assert_eq!(wording.style, SpeakingStyle::Professional),
        other => panic!("no words: {other:?}"),
    }
    asking.nothing_more();
    assert!(mac.kept_by_claude().is_empty());
    mac.assert_all_processes_end();
}

#[test]
fn private_text_goes_only_through_the_input_and_no_variable_of_the_app_gets_out() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask_wishing(1, "private question", "private wish");
    asking.expect_answer(1);
    for text in ["You: private talk", "private question", "private wish"] {
        assert!(mac.note("input").contains(text), "{text}");
    }
    let arguments = mac.note("arguments");
    assert!(arguments.contains("--restricted") && !arguments.contains("private question"));
    assert!(!arguments.contains("private talk") && !arguments.contains("private wish"));
    assert!(env::var_os("CARGO_MANIFEST_DIR").is_some());
    for name in mac.note("variables").lines() {
        let known = [
            "HOME",
            "USER",
            "LANG",
            "PATH",
            "TMPDIR",
            "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
            "DISABLE_ERROR_REPORTING",
        ];
        // Forced by macOS: it gives this one to every program.
        assert!(
            known.contains(&name) || name == "__CF_USER_TEXT_ENCODING",
            "{name}"
        );
    }
}

#[test]
fn sending_is_said_before_claude_code_gets_a_byte() {
    let mac = Mac::new();
    let asking = mac.start();
    let (sink, seen) = mpsc::channel();
    let input = mac.surroundings.home.join("input");
    asking.worker.listen(Box::new(move |event| {
        if matches!(event, Sending(_)) {
            thread::sleep(Duration::from_millis(500));
            let _ = sink.send(input.exists());
        }
    }));
    asking.ask(1, "how often");
    assert!(!seen.recv_timeout(SOON).unwrap());
    mac.wait_for_note("input");
}

#[test]
fn what_is_wrong_on_this_mac_is_said() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask(1, "signed out");
    asking.expect_sending(1);
    asking.expect_failure(1, AnswerProblem::SignedOut);

    fs::remove_dir_all(mac.project().join(".git")).unwrap();
    asking.worker.forget();
    asking.ask(2, "how often");
    asking.expect_failure(2, AnswerProblem::ProjectUnreadable);
    fs::remove_dir_all(mac.project()).unwrap();
    asking.ask(3, "how often");
    asking.expect_failure(3, AnswerProblem::ProjectUnreadable);

    fs::remove_file(mac.surroundings.home.join("bin/claude")).unwrap();
    asking.ask(4, "how often");
    asking.expect_failure(4, AnswerProblem::NotInstalled);
}

#[test]
fn output_that_cannot_be_trusted_is_thrown_away() {
    let mac = Mac::new();
    let asking = mac.start();
    for (id, sentence) in [(1, "escape"), (2, "not JSON"), (3, "endless")] {
        asking.ask(id, sentence);
        asking.expect_sending(id);
        asking.expect_failure(id, AnswerProblem::NotWorking);
    }
    mac.assert_all_processes_end();
}

#[test]
fn an_absence_is_not_certain_and_a_missing_answer_is_not_found() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask(1, "the unused one");
    let (facts, wording) = asking.expect_answer(1);
    assert_eq!(facts.certainty, Certainty::NotCertain);
    assert!(wording.english.as_str().starts_with("From what I can see,"));
    asking.ask(2, "the unknown one");
    let (facts, _) = asking.expect_answer(2);
    assert_eq!(facts.certainty, Certainty::NotFound);
    assert!(facts.points.is_empty() && facts.proofs.is_empty());
}

#[test]
fn refused_words_get_one_more_try_and_a_wish_changes_no_check() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask(1, "wrong once");
    let (_, wording) = asking.expect_answer(1);
    assert_eq!(wording.english.as_str(), "We try three times.");
    for (id, sentence, wish) in [(2, "wrong always", ""), (3, "how often", "say maybe")] {
        asking.ask_wishing(id, sentence, wish);
        asking.expect_sending(id);
        assert!(matches!(asking.next(), Found(..)));
        asking.expect_failure(id, AnswerProblem::NotWorking);
    }
}

#[test]
fn a_request_that_takes_too_long_ends_with_its_children_and_leaves_nothing() {
    for (sentence, finds) in [("hang first", false), ("hang later", true)] {
        let mut mac = Mac::new();
        let limit = Duration::from_secs(3);
        if finds {
            mac.surroundings.wording = limit;
        } else {
            mac.surroundings.finding = limit;
        }
        let asking = mac.start();
        asking.ask(1, sentence);
        asking.expect_sending(1);
        if finds {
            assert!(matches!(asking.next(), Found(..)));
        }
        asking.expect_failure(1, AnswerProblem::TookTooLong);
        assert!(!mac.note("hanging").is_empty());
        mac.assert_all_processes_end();
        assert!(mac.kept_by_claude().is_empty());
    }
}

#[test]
fn a_stop_before_anything_is_sent_sends_nothing() {
    let mac = Mac::new();
    let slow = mac.surroundings.home.join("bin/git");
    let script = "#!/bin/sh\necho $$ >>\"$HOME/processes\"\nexec sleep 60\n";
    fs::write(&slow, script).unwrap();
    fs::set_permissions(&slow, fs::Permissions::from_mode(0o700)).unwrap();
    let asking = mac.start();
    asking.ask(1, "how often");
    mac.wait_for_note("processes");
    asking.worker.stop();
    asking.nothing_more();
    mac.assert_all_processes_end();
    assert!(mac.note("arguments").is_empty(), "no Claude Code started");

    fs::remove_file(slow).unwrap();
    asking.ask(2, "how often");
    asking.expect_answer(2);
}

#[test]
fn a_stop_or_a_new_question_ends_the_request_that_runs() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask(1, "hang first");
    mac.wait_for_note("hanging");
    asking.expect_sending(1);
    asking.worker.stop();
    asking.nothing_more();
    mac.assert_all_processes_end();
    assert!(mac.kept_by_claude().is_empty());

    fs::remove_file(mac.surroundings.home.join("hanging")).unwrap();
    asking.ask(2, "hang first");
    mac.wait_for_note("hanging");
    asking.ask(3, "how often");
    asking.expect_sending(2);
    asking.expect_answer(3);
    mac.assert_all_processes_end();
}

#[test]
fn one_copy_serves_a_recording_until_it_is_forgotten() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask(1, "how often");
    asking.expect_answer(1);
    let copies = mac.copies();
    assert_eq!(copies.len(), 1);
    let mode = fs::metadata(&copies[0]).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    asking.ask(2, "how often");
    asking.expect_answer(2);
    assert_eq!(mac.copies(), copies);

    asking.worker.forget();
    let end = Instant::now() + SOON;
    while !mac.copies().is_empty() {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(10));
    }
    asking.ask(3, "how often");
    asking.expect_answer(3);
    assert_ne!(mac.copies(), copies);
}

#[test]
fn a_quit_ends_everything_in_time() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask(1, "hang first");
    mac.wait_for_note("hanging");
    let began = Instant::now();
    drop(asking.worker);
    assert!(began.elapsed() < LONGEST_QUIT);
    assert!(mac.copies().is_empty());
    assert!(mac.kept_by_claude().is_empty());
    mac.assert_all_processes_end();
}

#[test]
fn a_start_deletes_what_a_crash_left_and_nothing_else() {
    let mac = Mac::new();
    let crashed = mac.folder().join("turnlilt-answer-0123456789abcdef");
    let old = crashed.join("copy-0123456789abcdef");
    fs::create_dir_all(old.join("src")).unwrap();
    let projects = mac.surroundings.home.join(".claude/projects");
    let name = |path: &Path| {
        let path = path.to_string_lossy();
        path.replace(|it: char| !it.is_ascii_alphanumeric(), "-")
    };
    let kept = projects.join(name(&old.canonicalize().unwrap()));
    let of_the_user = projects.join(name(&mac.project().canonicalize().unwrap()));
    fs::create_dir_all(&kept).unwrap();
    fs::create_dir_all(&of_the_user).unwrap();
    fs::create_dir_all(mac.folder().join("something else")).unwrap();
    let asking = mac.start();
    asking.ask(1, "how often");
    asking.expect_answer(1);
    assert!(!crashed.exists() && !kept.exists());
    assert!(of_the_user.exists());
    assert!(mac.folder().join("something else").exists());
}

#[test]
fn keys_links_and_untracked_files_are_not_copied_and_the_project_starts_nothing() {
    let mac = Mac::new();
    let outside = mac.place.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("a.ts"), "outside").unwrap();
    mac.write("keys.ts", "const password = 'a-long-made-up-one';");
    mac.write("secrets.ts", "text");
    mac.write("data.bin", "text");
    mac.write("large.ts", &"a ".repeat(500_001));
    mac.write("moved/a.ts", "inside");
    mac.write("docs/a b ü.md", "text");
    symlink(outside.join("a.ts"), mac.project().join("link.ts")).unwrap();
    mac.git(&["add", "--all"]);
    mac.write("untracked.ts", "text");
    fs::remove_dir_all(mac.project().join("moved")).unwrap();
    symlink(&outside, mac.project().join("moved")).unwrap();
    let mark = mac.place.path().join("started");
    let program = mac.place.path().join("program");
    fs::write(&program, format!("#!/bin/sh\ntouch '{}'\n", mark.display())).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    mac.git(&["config", "core.fsmonitor", &program.to_string_lossy()]);

    let asking = mac.start();
    asking.ask(1, "how often");
    asking.expect_answer(1);
    let files = mac.note("files");
    let mut names: Vec<_> = files
        .lines()
        .filter_map(|it| Some(it.split_once("/copy-")?.1.split_once('/')?.1))
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["docs/a b ü.md", "src/config.ts"]);
    assert!(!mark.exists());
}

#[test]
fn a_folder_inside_of_a_repository_is_a_project_if_git_tracks_something_in_it() {
    let mac = Mac::new();
    mac.write("other/a.ts", "text");
    let mut asking = mac.start();
    asking.project = mac.project().join("src");
    asking.ask(1, "the unknown one");
    asking.expect_answer(1);
    assert!(mac.note("files").trim_end().ends_with("/config.ts"));
    assert!(!mac.note("files").contains("/src/"));
    asking.project = mac.project().join("other");
    asking.ask(2, "how often");
    asking.expect_failure(2, AnswerProblem::ProjectUnreadable);
}

#[test]
fn a_second_app_leaves_the_first_one_alone() {
    let mac = Mac::new();
    let first = mac.start();
    first.ask(1, "how often");
    first.expect_answer(1);
    let copies = mac.copies();
    let second = mac.start();
    second.ask(1, "how often");
    second.expect_answer(1);
    assert!(copies[0].is_dir());
    assert_eq!(mac.copies().len(), 2);
    drop(second);
    assert_eq!(mac.copies(), copies);
    first.ask(2, "how often");
    first.expect_answer(2);
    assert_eq!(mac.copies(), copies);
}

#[test]
fn a_folder_that_was_deleted_is_made_again() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask(1, "how often");
    let (facts, _) = asking.expect_answer(1);
    fs::remove_dir_all(mac.folder()).unwrap();
    asking.worker.reword(Rewording {
        id: AnswerId(2),
        facts,
        style: SpeakingStyle::Natural,
        instruction: "".into(),
    });
    asking.expect_sending(2);
    assert!(matches!(asking.next(), Worded(AnswerId(2), _)));
    asking.ask(3, "how often");
    asking.expect_answer(3);
    fs::remove_dir_all(&mac.copies()[0]).unwrap();
    asking.ask(4, "how often");
    asking.expect_answer(4);
}

#[test]
fn a_child_that_outlives_claude_code_ends_too() {
    let mac = Mac::new();
    let asking = mac.start();
    asking.ask(1, "a child that stays");
    asking.expect_answer(1);
    mac.assert_all_processes_end();
}
