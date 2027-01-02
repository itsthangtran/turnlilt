use std::path::PathBuf;
use std::process::Command;

use tempfile::TempDir;

use super::sessions_tests::{die_with_uncommitted_pages_on_the_disk, fill_the_disk};
use super::*;
use crate::answers::{AnswerSettings, SpeakingStyle};
use crate::notes::{Project, ProjectId};

const CHILD_PROFILE: &str = "TURNLILT_TEST_INTERRUPTED_PROFILE";
const CHILD_STAGE: &str = "TURNLILT_TEST_INTERRUPTED_STAGE";
const OLD: [i64; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

const RELEASED_V2: &str = "
    CREATE TABLE panel_bounds (
        display TEXT PRIMARY KEY,
        left REAL NOT NULL,
        top REAL NOT NULL,
        width REAL NOT NULL,
        height REAL NOT NULL
    );
    CREATE TABLE preferences (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        preferred_display TEXT REFERENCES panel_bounds (display),
        hide_shortcut TEXT,
        revision INTEGER NOT NULL
    );
    INSERT INTO panel_bounds VALUES ('left', 0.1, 0.2, 0.3, 0.4);
    INSERT INTO panel_bounds VALUES ('right', 0.5, 0.25, 0.3, 0.4);
    INSERT INTO preferences VALUES (1, 'right', 'control+J', 7);
    PRAGMA user_version = 2;";

const RELEASED_V3: &str = "
    ALTER TABLE preferences ADD COLUMN keep_audio TEXT NOT NULL DEFAULT 'off';
    CREATE TABLE spaces (
        id TEXT PRIMARY KEY NOT NULL,
        name TEXT NOT NULL
    );
    CREATE TABLE notes (
        id TEXT PRIMARY KEY NOT NULL,
        space_id TEXT NOT NULL REFERENCES spaces (id),
        title TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    CREATE TABLE sessions (
        id TEXT PRIMARY KEY NOT NULL,
        note_id TEXT NOT NULL REFERENCES notes (id),
        ordinal INTEGER NOT NULL,
        kind TEXT NOT NULL,
        state TEXT NOT NULL,
        keep_audio TEXT NOT NULL,
        started_at INTEGER NOT NULL,
        ended_at INTEGER,
        end_reason TEXT,
        UNIQUE (note_id, ordinal)
    );
    CREATE TABLE session_inputs (
        session_id TEXT NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
        source TEXT NOT NULL,
        device_uid TEXT,
        rate INTEGER CHECK (rate > 0),
        cutoff INTEGER,
        committed INTEGER NOT NULL DEFAULT 0 CHECK (committed >= 0),
        end_reason TEXT,
        PRIMARY KEY (session_id, source),
        CHECK (committed <= cutoff)
    );
    CREATE TABLE gaps (
        session_id TEXT NOT NULL,
        source TEXT NOT NULL,
        start_frame INTEGER NOT NULL,
        end_frame INTEGER CHECK (end_frame >= start_frame),
        start_ns INTEGER NOT NULL,
        end_ns INTEGER CHECK (end_ns >= start_ns),
        reason TEXT NOT NULL,
        FOREIGN KEY (session_id, source) REFERENCES session_inputs ON DELETE CASCADE
    );
    CREATE INDEX gaps_by_input ON gaps (session_id, source, start_frame);
    CREATE TABLE clock_marks (
        session_id TEXT NOT NULL,
        source TEXT NOT NULL,
        frame INTEGER NOT NULL,
        session_ns INTEGER NOT NULL,
        PRIMARY KEY (session_id, source, frame, session_ns),
        FOREIGN KEY (session_id, source) REFERENCES session_inputs ON DELETE CASCADE
    ) WITHOUT ROWID;
    -- The file holds the first `frames` accepted frames. Gaps are left out, not filled.
    CREATE TABLE media (
        session_id TEXT NOT NULL,
        source TEXT NOT NULL,
        file TEXT NOT NULL UNIQUE,
        state TEXT NOT NULL DEFAULT 'retained',
        frames INTEGER NOT NULL DEFAULT 0 CHECK (frames >= 0),
        expires_at INTEGER,
        PRIMARY KEY (session_id, source),
        FOREIGN KEY (session_id, source) REFERENCES session_inputs
    );
    UPDATE preferences SET keep_audio = '30_days';
    INSERT INTO spaces VALUES ('space', 'Personal');
    INSERT INTO notes VALUES ('note', 'space', 'Weekly', 1000);
    INSERT INTO sessions VALUES
        ('0123456789abcdef0123456789abcdef', 'note', 1, 'start', 'saved', 'until_deleted',
         1000, 2000, 'stopped');
    INSERT INTO session_inputs VALUES
        ('0123456789abcdef0123456789abcdef', 'mic', 'built-in', 48000, 12, 12, 'stopped'),
        ('0123456789abcdef0123456789abcdef', 'system', NULL, 44100, 0, 0, 'device');
    INSERT INTO gaps VALUES
        ('0123456789abcdef0123456789abcdef', 'mic', 4, 6, 40, 60, 'overflow'),
        ('0123456789abcdef0123456789abcdef', 'system', 0, NULL, 0, NULL, 'device');
    INSERT INTO clock_marks VALUES ('0123456789abcdef0123456789abcdef', 'mic', 12, 120);
    INSERT INTO media VALUES
        ('0123456789abcdef0123456789abcdef', 'mic', '0123456789abcdef0123456789abcdef-mic.caf',
         'retained', 10, NULL);
    PRAGMA user_version = 3;";
const RELEASED_V4: &str = "
    ALTER TABLE session_inputs ADD COLUMN transcribed INTEGER CHECK (transcribed <= committed);
    CREATE TABLE segments (
        session_id TEXT NOT NULL,
        id INTEGER NOT NULL,
        source TEXT NOT NULL,
        revision INTEGER NOT NULL,
        start_frame INTEGER NOT NULL,
        end_frame INTEGER NOT NULL CHECK (end_frame > start_frame),
        start_ns INTEGER NOT NULL,
        end_ns INTEGER NOT NULL CHECK (end_ns >= start_ns),
        text TEXT NOT NULL,
        language TEXT,
        PRIMARY KEY (session_id, id),
        FOREIGN KEY (session_id, source) REFERENCES session_inputs ON DELETE CASCADE
    );
    -- Audio that has no words. Audio that is missing itself is in `gaps`.
    CREATE TABLE transcript_gaps (
        session_id TEXT NOT NULL,
        source TEXT NOT NULL,
        start_frame INTEGER NOT NULL,
        end_frame INTEGER CHECK (end_frame >= start_frame),
        start_ns INTEGER NOT NULL,
        end_ns INTEGER CHECK (end_ns >= start_ns),
        reason TEXT NOT NULL,
        FOREIGN KEY (session_id, source) REFERENCES session_inputs ON DELETE CASCADE
    );
    CREATE INDEX transcript_gaps_by_input ON transcript_gaps (session_id, source);
    UPDATE session_inputs SET transcribed = 12 WHERE source = 'mic';
    INSERT INTO segments VALUES
        ('0123456789abcdef0123456789abcdef', 1, 'mic', 2, 0, 12, 0, 120, 'Xin chào.', 'vi');
    PRAGMA user_version = 4;";
const RELEASED_V5: &str = "
    ALTER TABLE preferences ADD COLUMN caption_size TEXT NOT NULL DEFAULT 'm';
    ALTER TABLE preferences ADD COLUMN caption_opacity TEXT NOT NULL DEFAULT '100';
    ALTER TABLE preferences ADD COLUMN show_vietnamese INTEGER NOT NULL DEFAULT 1
        CHECK (show_vietnamese IN (0, 1));
    UPDATE preferences SET caption_size = 'l', caption_opacity = '80', show_vietnamese = 0;
    PRAGMA user_version = 5;";
const RELEASED_V6: &str = "
    CREATE TABLE folders (
        id TEXT PRIMARY KEY NOT NULL,
        space_id TEXT NOT NULL REFERENCES spaces (id),
        name TEXT NOT NULL
    );
    ALTER TABLE notes ADD COLUMN folder_id TEXT REFERENCES folders (id) ON DELETE SET NULL;
    CREATE TABLE translations (
        session_id TEXT NOT NULL,
        segment INTEGER NOT NULL,
        start INTEGER NOT NULL CHECK (start >= 0),
        last_segment INTEGER NOT NULL,
        stop INTEGER NOT NULL,
        text TEXT NOT NULL,
        PRIMARY KEY (session_id, segment, start),
        FOREIGN KEY (session_id, segment) REFERENCES segments ON DELETE CASCADE,
        CHECK ((segment, start) < (last_segment, stop))
    ) WITHOUT ROWID;
    -- Files of deleted notes that may still be there.
    CREATE TABLE removed_audio (file TEXT PRIMARY KEY NOT NULL) WITHOUT ROWID;
    -- Backups of versions before this one have a deleted note and must go.
    CREATE TABLE removed_backups (before INTEGER PRIMARY KEY NOT NULL);
    -- Earlier versions left copies of words in unused parts of the file. With a row here, the file
    -- must be written anew.
    CREATE TABLE rewrite_due (id INTEGER PRIMARY KEY CHECK (id = 1));
    INSERT INTO rewrite_due SELECT 1 WHERE EXISTS (SELECT 1 FROM notes);
    DELETE FROM rewrite_due;
    PRAGMA user_version = 6;";
const RELEASED_V7: &str = "
    ALTER TABLE preferences ADD COLUMN hide_while_shared INTEGER NOT NULL DEFAULT 1
        CHECK (hide_while_shared IN (0, 1));
    UPDATE preferences SET hide_while_shared = 0;
    INSERT INTO folders VALUES ('000000000000000000000000000000aa', 'space', 'Clients');
    UPDATE notes SET folder_id = '000000000000000000000000000000aa';
    INSERT INTO translations VALUES
        ('0123456789abcdef0123456789abcdef', 1, 0, 1, 10, 'Chào.');
    PRAGMA user_version = 7;";
const RELEASED_V8: &str = "
    CREATE TABLE projects (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        folder TEXT NOT NULL UNIQUE,
        style TEXT NOT NULL
    );
    ALTER TABLE preferences ADD COLUMN chosen_project INTEGER REFERENCES projects (id);
    ALTER TABLE preferences ADD COLUMN answers_on INTEGER NOT NULL DEFAULT 0
        CHECK (answers_on IN (0, 1));
    ALTER TABLE preferences ADD COLUMN answer_style TEXT NOT NULL DEFAULT 'natural';
    ALTER TABLE preferences ADD COLUMN answer_instruction TEXT NOT NULL DEFAULT '';
    INSERT INTO projects VALUES (4, 'clients', '/code/clients', 'casual');
    UPDATE preferences SET chosen_project = 4, answers_on = 1, answer_style = 'professional',
        answer_instruction = 'Short.';
    PRAGMA user_version = 8;";
const HEADER_AND_TEN_FRAMES: usize = 68 + 10 * 2;
const AUDIO: (&str, [u8; HEADER_AND_TEN_FRAMES]) = (
    "0123456789abcdef0123456789abcdef-mic.caf",
    [3; HEADER_AND_TEN_FRAMES],
);

pub(super) fn old_store(version: i64) -> TempDir {
    let profile = TempDir::new().unwrap();
    raw(&profile)
        .execute_batch(match version {
            1 => {
                "CREATE TABLE preferences (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    removed_setting INTEGER NOT NULL,
                    revision INTEGER NOT NULL
                );
                INSERT INTO preferences VALUES (1, 1, 7);
                PRAGMA user_version = 1;"
            }
            2..=8 => RELEASED_V2,
            _ => unreachable!(),
        })
        .unwrap();
    if version >= 3 {
        raw(&profile).execute_batch(RELEASED_V3).unwrap();
        if version >= 4 {
            raw(&profile).execute_batch(RELEASED_V4).unwrap();
        }
        if version >= 5 {
            raw(&profile).execute_batch(RELEASED_V5).unwrap();
        }
        if version >= 6 {
            raw(&profile).execute_batch(RELEASED_V6).unwrap();
        }
        if version >= 7 {
            raw(&profile).execute_batch(RELEASED_V7).unwrap();
        }
        if version >= 8 {
            raw(&profile).execute_batch(RELEASED_V8).unwrap();
        }
        let media = profile.path().join(crate::media::MEDIA_DIR);
        fs::create_dir(&media).unwrap();
        fs::write(media.join(AUDIO.0), AUDIO.1).unwrap();
    }
    profile
}

fn raw(profile: &TempDir) -> Connection {
    Connection::open(profile.path().join(DATABASE_FILE)).unwrap()
}

fn backup(profile: &TempDir, version: i64) -> PathBuf {
    let name = format!("{DATABASE_FILE}.v{version}-backup");
    assert!(version != 1 || name == V1_BACKUP_FILE);
    profile.path().join(name)
}

fn suffixed(path: PathBuf, suffix: &str) -> PathBuf {
    let mut path = path.into_os_string();
    path.push(suffix);
    path.into()
}

pub(super) fn content(path: &Path) -> (i64, Vec<String>) {
    let conn = Connection::open(path).unwrap();
    let version = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut rows = Vec::new();
    for table in tables {
        let mut query = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = query.column_count();
        let mut found = query.query([]).unwrap();
        while let Some(row) = found.next().unwrap() {
            let mut text = format!("{table}|");
            for column in 0..columns {
                text.push_str(&format!("{:?}|", row.get_ref(column).unwrap()));
            }
            rows.push(text);
        }
    }
    (version, rows)
}

fn old_content(version: i64) -> (i64, Vec<String>) {
    let content = content(&old_store(version).path().join(DATABASE_FILE));
    assert_eq!((content.0, content.1.is_empty()), (version, false));
    content
}

fn assert_still_old(profile: &TempDir, version: i64) {
    assert_eq!(
        content(&profile.path().join(DATABASE_FILE)),
        old_content(version)
    );
}

fn answers_after(version: i64) -> AnswerSettings {
    let id = ProjectId(0xaa_u128.to_be_bytes());
    let clients = Project {
        id,
        name: "Clients".into(),
        code: None,
        style: None,
    };
    match version {
        ..7 => AnswerSettings::default(),
        7 => AnswerSettings {
            projects: vec![clients],
            ..AnswerSettings::default()
        },
        _ => AnswerSettings {
            is_on: true,
            projects: vec![Project {
                code: Some("/code/clients".into()),
                style: Some(SpeakingStyle::Casual),
                ..clients
            }],
            chosen: Some(id),
            style: SpeakingStyle::Professional,
            instruction: "Short.".into(),
        },
    }
}

fn assert_migrates(profile: &TempDir, version: i64) {
    let mut store = Store::open(profile.path()).unwrap();
    assert_eq!(store.take_recovery(), Recovery::default());
    let preferences = store.preferences().unwrap();
    drop(store);
    let bounds = |left, top| RelativeBounds {
        left,
        top,
        width: 0.3,
        height: 0.4,
    };
    let (placement, shortcut) = match version {
        1 => (PanelPlacement::default(), Some(Shortcut::DEFAULT)),
        _ => (
            PanelPlacement {
                preferred_display: Some("right".into()),
                displays: [
                    ("left".into(), bounds(0.1, 0.2)),
                    ("right".into(), bounds(0.5, 0.25)),
                ]
                .into_iter()
                .collect(),
            },
            Some("control+J".parse().unwrap()),
        ),
    };
    let expected = Preferences {
        placement,
        hide_shortcut: shortcut,
        keep_audio: match version {
            3.. => KeepAudio::Days30,
            _ => KeepAudio::Off,
        },
        captions: match version {
            5.. => CaptionStyle {
                size: TextSize::L,
                opacity: Opacity::Percent80,
                vietnamese: false,
                hides_while_shared: version < 7,
            },
            _ => CaptionStyle::default(),
        },
        answers: answers_after(version),
        revision: 7,
    };
    assert_eq!(preferences, expected);
    if version > 1 {
        let (_, rows) = content(&profile.path().join(DATABASE_FILE));
        let is_in_the_preferences =
            |row: &String| version == 8 && (row.starts_with("projects") || row.starts_with("pref"));
        let old = old_content(version).1.into_iter();
        for old in old.filter(|row| !is_in_the_preferences(row)) {
            let now = match old.strip_prefix("folders|") {
                Some(folder) => format!("projects|{folder}"),
                None => old,
            };
            assert!(
                rows.iter().any(|row| row.starts_with(&now)),
                "a migration may only add columns at the end: {now}"
            );
        }
    }
    assert_eq!(content(&backup(profile, version)), old_content(version));
    for passed in version..SCHEMA_VERSION {
        assert_eq!(content(&backup(profile, passed)).0, passed);
        assert!(!suffixed(backup(profile, passed), ".partial").exists());
    }
    let media = profile.path().join(crate::media::MEDIA_DIR);
    if version < 3 {
        assert!(!media.exists());
    } else {
        assert_eq!(fs::read(media.join(AUDIO.0)).unwrap(), AUDIO.1);
    }
}

fn assert_migration_fails(profile: &TempDir, version: i64, reached: Reached) {
    let error = Store::open_with(profile.path(), reached).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreMigrationFailed);
    assert_still_old(profile, version);
}

fn schema(profile: &TempDir) -> Vec<(String, String)> {
    raw(profile)
        .prepare("SELECT name, coalesce(sql, '') FROM sqlite_master ORDER BY name")
        .unwrap()
        .query_map([], |row| {
            let sql: String = row.get(1)?;
            let words: Vec<_> = sql.split_whitespace().collect();
            Ok((row.get(0)?, words.join(" ")))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn an_old_store_migrates_once_and_keeps_every_backup() {
    let new = TempDir::new().unwrap();
    drop(Store::open(new.path()).unwrap());
    for version in OLD {
        let profile = old_store(version);
        assert_migrates(&profile, version);
        assert_eq!(schema(&profile), schema(&new), "same tables as a new store");
        let mut store = Store::open(profile.path()).unwrap();
        store.set_hide_shortcut(None).unwrap();
        drop(store);
        let preferences = Store::open(profile.path()).unwrap().preferences().unwrap();
        assert_eq!((preferences.hide_shortcut, preferences.revision), (None, 8));
    }
}

#[test]
fn restored_backup_opens_as_the_old_store() {
    for version in OLD {
        let profile = old_store(version);
        assert_migrates(&profile, version);
        fs::copy(
            backup(&profile, version),
            profile.path().join(DATABASE_FILE),
        )
        .unwrap();
        assert_still_old(&profile, version);
        assert_migrates(&profile, version);
    }
}

fn leaving(stage: Stage, conn: &Connection) -> i64 {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    version - i64::from(stage == Stage::BeforeCommit)
}

#[test]
fn interrupted_child() {
    let Some(profile) = std::env::var_os(CHILD_PROFILE) else {
        return;
    };
    let stage = std::env::var(CHILD_STAGE).unwrap();
    let _ = Store::open_with(Path::new(&profile), &|reached, conn| {
        if format!("{} {reached:?}", leaving(reached, conn)) == stage {
            die_with_uncommitted_pages_on_the_disk(conn);
        }
    });
}

#[test]
fn interrupted_migration_leaves_a_usable_old_store() {
    let steps = |version| (version..SCHEMA_VERSION).map(move |step| (version, step));
    for (version, step) in OLD.into_iter().flat_map(steps) {
        for stage in [
            Stage::Start,
            Stage::BackupWritten,
            Stage::BackupReady,
            Stage::BeforeCommit,
        ] {
            let profile = old_store(version);
            let stage_name = format!("{step} {stage:?}");
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "store::tests::interrupted_child"])
                .envs([
                    (CHILD_PROFILE, profile.path().as_os_str()),
                    (CHILD_STAGE, stage_name.as_ref()),
                ])
                .output()
                .unwrap();
            assert!(
                !child.status.success(),
                "the child must die at {stage_name}"
            );
            let journal = profile.path().join(format!("{DATABASE_FILE}-journal"));
            let half_written = fs::metadata(journal).is_ok_and(|file| file.len() > 0);
            if step == version {
                assert_eq!(half_written, stage == Stage::BeforeCommit, "{stage_name}");
                assert_still_old(&profile, version);
            } else {
                assert!(half_written, "a finished journal is left: {stage_name}");
                assert_eq!(content(&profile.path().join(DATABASE_FILE)).0, step);
            }
            assert_migrates(&profile, version);
            for passed in version..SCHEMA_VERSION {
                let second = suffixed(backup(&profile, passed), "-2");
                assert!(!second.exists(), "the same backup is not written twice");
            }
        }
    }
}

#[test]
fn full_disk_during_migration_changes_nothing() {
    const NEED_NO_ROOM: [i64; 2] = [4, 6];
    for version in OLD.into_iter().filter(|it| !NEED_NO_ROOM.contains(it)) {
        let profile = old_store(version);
        assert_migration_fails(&profile, version, &|stage, conn| {
            if stage == Stage::BackupReady {
                fill_the_disk(conn);
            }
        });
        assert_migrates(&profile, version);
    }
}

#[test]
fn a_store_that_another_program_reads_is_not_even_copied() {
    for version in OLD {
        let profile = old_store(version);
        let reader = raw(&profile);
        let read = "BEGIN; SELECT count(*) FROM sqlite_schema";
        reader.execute_batch(read).unwrap();
        let error = Store::open(profile.path()).err().unwrap();
        for file in fs::read_dir(profile.path()).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            assert!(!name.contains("-backup"), "{name}");
        }
        assert_eq!(error.code(), ErrorCode::StoreInUse);
    }
}

#[test]
fn migration_needs_a_backup() {
    for version in OLD {
        let profile = old_store(version);
        let obstacle = suffixed(backup(&profile, version), ".partial");
        fs::create_dir(&obstacle).unwrap();
        fs::write(obstacle.join("x"), b"").unwrap();
        assert_migration_fails(&profile, version, &|_, _| {});
        fs::remove_dir_all(obstacle).unwrap();
        assert_migrates(&profile, version);
    }
}

#[test]
fn a_backup_with_the_wrong_version_or_content_stops_the_migration() {
    const LAST_BYTE_OF_THE_VERSION: usize = 63;
    const LAST_BYTE_OF_THE_COUNT_OF_UNUSED_PAGES: usize = 39;
    let damages = [
        LAST_BYTE_OF_THE_VERSION,
        LAST_BYTE_OF_THE_COUNT_OF_UNUSED_PAGES,
    ];
    let cases = OLD.into_iter();
    for (version, damaged) in cases.flat_map(|old| damages.map(|byte| (old, byte))) {
        let profile = old_store(version);
        let partial = suffixed(backup(&profile, version), ".partial");
        assert_migration_fails(&profile, version, &|stage, _| {
            if stage == Stage::BackupWritten {
                let mut bytes = fs::read(&partial).unwrap();
                bytes[damaged] = 9;
                fs::write(&partial, bytes).unwrap();
            }
        });
        assert!(!backup(&profile, version).exists(), "{version} {damaged}");
        assert_migrates(&profile, version);
    }
}

#[test]
fn an_existing_file_with_the_backup_name_is_kept() {
    for version in OLD {
        let profile = old_store(version);
        let first = backup(&profile, version);
        let second = suffixed(first.clone(), "-2");
        fs::write(&first, b"mine").unwrap();
        fs::create_dir(&second).unwrap();
        drop(Store::open(profile.path()).unwrap());
        assert_eq!(fs::read(&first).unwrap(), b"mine");
        assert!(second.is_dir());
        assert_eq!(content(&suffixed(first, "-3")), old_content(version));
    }
}

#[test]
fn an_older_backup_is_kept_and_a_repeated_one_is_not_copied_again() {
    for version in OLD {
        let profile = old_store(version);
        let first = backup(&profile, version);
        let second = suffixed(first.clone(), "-2");
        for _ in 0..3 {
            assert_migration_fails(&profile, version, &|stage, conn| {
                if stage == Stage::BackupReady {
                    conn.pragma_update(None, "query_only", true).unwrap();
                }
            });
            assert!(first.exists());
            assert!(!second.exists());
        }
        raw(&profile)
            .execute_batch("UPDATE preferences SET revision = 8;")
            .unwrap();
        let changed = content(&profile.path().join(DATABASE_FILE));
        drop(Store::open(profile.path()).unwrap());
        assert_eq!(content(&first), old_content(version));
        assert_eq!(content(&second), changed);
    }
}

#[cfg(unix)]
#[test]
fn read_only_profile_is_not_migrated() {
    use std::os::unix::fs::PermissionsExt;
    for version in OLD {
        let profile = old_store(version);
        let set = |mode| {
            fs::set_permissions(profile.path(), fs::Permissions::from_mode(mode)).unwrap();
        };
        set(0o555);
        let result = Store::open(profile.path());
        set(0o755);
        let error = result.err().unwrap();
        assert_eq!(error.code(), ErrorCode::StoreMigrationFailed);
        assert_still_old(&profile, version);
        assert_migrates(&profile, version);
    }
}

#[test]
fn a_v1_store_without_its_row_is_refused_unchanged() {
    let profile = old_store(1);
    raw(&profile)
        .execute_batch("DELETE FROM preferences;")
        .unwrap();
    let error = Store::open(profile.path()).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreMigrationFailed);
    let version: i64 = raw(&profile)
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1);
}
