use std::path::PathBuf;
use std::process::Command;

use tempfile::TempDir;

use super::*;

const CHILD_PROFILE: &str = "TURNLILT_TEST_INTERRUPTED_PROFILE";
const CHILD_STAGE: &str = "TURNLILT_TEST_INTERRUPTED_STAGE";

/// The version 1 tables with one saved change. Version 1 named its single setting differently.
/// The migration never reads that column.
fn v1_store() -> TempDir {
    let profile = TempDir::new().unwrap();
    raw(&profile)
        .execute_batch(
            "CREATE TABLE preferences (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                removed_setting INTEGER NOT NULL,
                revision INTEGER NOT NULL
            );
            INSERT INTO preferences VALUES (1, 1, 7);
            PRAGMA user_version = 1;",
        )
        .unwrap();
    profile
}

fn raw(profile: &TempDir) -> Connection {
    Connection::open(profile.path().join(DATABASE_FILE)).unwrap()
}

/// Schema version, the removed setting and the revision.
fn v1_row(path: PathBuf) -> (i64, i64, i64) {
    let conn = Connection::open(path).unwrap();
    let version = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    conn.query_row(
        "SELECT removed_setting, revision FROM preferences",
        [],
        |row| Ok((version, row.get(0)?, row.get(1)?)),
    )
    .unwrap()
}

fn assert_still_v1(profile: &TempDir) {
    assert_eq!(v1_row(profile.path().join(DATABASE_FILE)), (1, 1, 7));
}

fn assert_migrates(profile: &TempDir) {
    let preferences = Store::open(profile.path()).unwrap().preferences().unwrap();
    assert_eq!(preferences.revision, 7);
    assert_eq!(preferences.placement, PanelPlacement::default());
    assert_eq!(preferences.hide_shortcut, Some(Shortcut::DEFAULT));
    assert_eq!(v1_row(profile.path().join(V1_BACKUP_FILE)), (1, 1, 7));
    assert!(!profile.path().join(PARTIAL_BACKUP_FILE).exists());
}

fn assert_migration_fails(profile: &TempDir, reached: Reached) {
    let error = Store::open_with(profile.path(), reached).err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreMigrationFailed);
    assert_still_v1(profile);
}

#[test]
fn v1_store_migrates_once_and_keeps_a_backup() {
    let profile = v1_store();
    assert_migrates(&profile);
    let mut store = Store::open(profile.path()).unwrap();
    store.set_hide_shortcut(None).unwrap();
    drop(store);
    let preferences = Store::open(profile.path()).unwrap().preferences().unwrap();
    assert_eq!((preferences.hide_shortcut, preferences.revision), (None, 8));
}

#[test]
fn restored_backup_opens_as_the_old_store() {
    let profile = v1_store();
    assert_migrates(&profile);
    fs::copy(
        profile.path().join(V1_BACKUP_FILE),
        profile.path().join(DATABASE_FILE),
    )
    .unwrap();
    assert_still_v1(&profile);
    assert_migrates(&profile);
}

/// Does nothing on its own. The next test runs it in a process of its own, which dies in the
/// middle of a migration.
#[test]
fn interrupted_child() {
    let Some(profile) = std::env::var_os(CHILD_PROFILE) else {
        return;
    };
    let stage = std::env::var(CHILD_STAGE).unwrap();
    let _ = Store::open_with(Path::new(&profile), &|reached, conn| {
        if format!("{reached:?}") == stage {
            // Puts the changed pages in the store file, so that only the journal can undo them.
            conn.cache_flush().unwrap();
            std::process::abort();
        }
    });
}

#[test]
fn interrupted_migration_leaves_a_usable_v1_store() {
    for stage in [
        Stage::Start,
        Stage::BackupWritten,
        Stage::BackupReady,
        Stage::BeforeCommit,
    ] {
        let profile = v1_store();
        let stage_name = format!("{stage:?}");
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "store::tests::interrupted_child"])
            .envs([
                (CHILD_PROFILE, profile.path().as_os_str()),
                (CHILD_STAGE, stage_name.as_ref()),
            ])
            .output()
            .unwrap();
        assert!(!child.status.success(), "the child must die at {stage:?}");
        let journal = profile.path().join(format!("{DATABASE_FILE}-journal"));
        let half_written = fs::metadata(journal).is_ok_and(|file| file.len() > 0);
        assert_eq!(half_written, stage == Stage::BeforeCommit, "{stage:?}");
        assert_still_v1(&profile);
        assert_migrates(&profile);
    }
}

#[test]
fn full_disk_during_migration_changes_nothing() {
    let profile = v1_store();
    // SQLite reports SQLITE_FULL at this limit, as it does for a full disk.
    assert_migration_fails(&profile, &|stage, conn| {
        if stage == Stage::BackupReady {
            let pages: i64 = conn
                .pragma_query_value(None, "page_count", |row| row.get(0))
                .unwrap();
            conn.query_row(&format!("PRAGMA max_page_count = {pages}"), [], |_| Ok(()))
                .unwrap();
        }
    });
    assert_migrates(&profile);
}

#[test]
fn migration_needs_a_backup() {
    let profile = v1_store();
    // A directory in the way stops the copy on every OS.
    let obstacle = profile.path().join(PARTIAL_BACKUP_FILE);
    fs::create_dir(&obstacle).unwrap();
    fs::write(obstacle.join("x"), b"").unwrap();
    assert_migration_fails(&profile, &|_, _| {});
    fs::remove_dir_all(obstacle).unwrap();
    assert_migrates(&profile);
}

#[test]
fn a_backup_with_the_wrong_version_or_content_stops_the_migration() {
    // Offsets in the SQLite file header: the last byte of the user version, and of the number of
    // unused pages, which only the integrity check reads.
    for damaged in [63, 39] {
        let profile = v1_store();
        let partial = profile.path().join(PARTIAL_BACKUP_FILE);
        assert_migration_fails(&profile, &|stage, _| {
            if stage == Stage::BackupWritten {
                let mut bytes = fs::read(&partial).unwrap();
                bytes[damaged] = 9;
                fs::write(&partial, bytes).unwrap();
            }
        });
        assert!(!profile.path().join(V1_BACKUP_FILE).exists(), "{damaged}");
        assert_migrates(&profile);
    }
}

#[test]
fn an_existing_file_with_the_backup_name_is_kept() {
    let profile = v1_store();
    let second = profile.path().join(format!("{V1_BACKUP_FILE}-2"));
    let third = profile.path().join(format!("{V1_BACKUP_FILE}-3"));
    fs::write(profile.path().join(V1_BACKUP_FILE), b"mine").unwrap();
    fs::create_dir(&second).unwrap();
    drop(Store::open(profile.path()).unwrap());
    assert_eq!(
        fs::read(profile.path().join(V1_BACKUP_FILE)).unwrap(),
        b"mine"
    );
    assert!(second.is_dir());
    assert_eq!(v1_row(third), (1, 1, 7));
}

#[test]
fn an_older_backup_is_kept_and_a_repeated_one_is_not_copied_again() {
    let profile = v1_store();
    let second = profile.path().join(format!("{V1_BACKUP_FILE}-2"));
    // Fails after the backup each time, as on a full disk.
    for _ in 0..3 {
        assert_migration_fails(&profile, &|stage, conn| {
            if stage == Stage::BackupReady {
                conn.pragma_update(None, "query_only", true).unwrap();
            }
        });
        assert!(profile.path().join(V1_BACKUP_FILE).exists());
        assert!(!second.exists());
    }
    raw(&profile)
        .execute_batch("UPDATE preferences SET revision = 8;")
        .unwrap();
    drop(Store::open(profile.path()).unwrap());
    assert_eq!(v1_row(profile.path().join(V1_BACKUP_FILE)), (1, 1, 7));
    assert_eq!(v1_row(second), (1, 1, 8));
}

#[cfg(unix)]
#[test]
fn read_only_profile_is_not_migrated() {
    use std::os::unix::fs::PermissionsExt;
    let profile = v1_store();
    let set = |mode| {
        fs::set_permissions(profile.path(), fs::Permissions::from_mode(mode)).unwrap();
    };
    set(0o555);
    let result = Store::open(profile.path());
    set(0o755);
    let error = result.err().unwrap();
    assert_eq!(error.code(), ErrorCode::StoreMigrationFailed);
    assert_still_v1(&profile);
    assert_migrates(&profile);
}

#[test]
fn a_v1_store_without_its_row_is_refused_unchanged() {
    let profile = v1_store();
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
