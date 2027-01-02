use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};
use rusqlite::{Connection, Transaction, params};
use unicode_normalization::UnicodeNormalization;

use super::library::{found, trimmed_name};
use super::notes::read_error;
use super::sessions::{self, Fault, one};
use super::{Store, fault_point, read_preferences};
use crate::answers::SpeakingStyle;
use crate::notes::{NoteId, PROJECT_NAME, Project, ProjectId};
use crate::{CoreError, ErrorCode, Preferences, UserText};

const NAMELESS: &str = "Project";

const FOLDERS_BECOME_PROJECTS: [&str; 8] = [
    "ALTER TABLE projects RENAME TO code_folders",
    "ALTER TABLE folders RENAME TO projects",
    "ALTER TABLE notes RENAME COLUMN folder_id TO project_id",
    "ALTER TABLE projects ADD COLUMN code TEXT",
    "ALTER TABLE projects ADD COLUMN style TEXT",
    "CREATE UNIQUE INDEX projects_by_code ON projects (code)",
    "ALTER TABLE preferences DROP COLUMN chosen_project",
    "ALTER TABLE preferences ADD COLUMN chosen_project TEXT
         REFERENCES projects (id) ON DELETE SET NULL",
];

const TABLES_WITH_NEW_REFERENCES: [&str; 3] = ["projects", "notes", "preferences"];

const LIVE_NOTE: &str = "SELECT note_id FROM sessions
    WHERE rowid = (SELECT max(rowid) FROM sessions) AND state IN ('preparing', 'recording')";

impl ToSql for ProjectId {
    fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
        format!("{:032x}", u128::from_be_bytes(self.0)).to_sql(target)
    }
}

impl FromSql for ProjectId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let id = u128::from_str_radix(value.as_str()?, 16);
        id.map(|id| Self(id.to_be_bytes()))
            .map_err(|_| FromSqlError::InvalidType)
    }
}

pub(crate) struct CodeFolder {
    path: String,
    name: String,
}

impl CodeFolder {
    pub(crate) fn find(folder: &Path) -> Result<Self, CoreError> {
        let find = || {
            let real = folder.is_absolute().then(|| folder.canonicalize().ok())??;
            let name = real.file_name()?.to_str()?.to_owned();
            let path = real.to_str()?.to_owned();
            real.is_dir().then_some(Self { path, name })
        };
        find().ok_or(CoreError::new(ErrorCode::RequestInvalid))
    }
}

type Changed<T> = Result<(T, Preferences), CoreError>;

impl Store {
    pub(crate) fn projects(&self) -> Result<Vec<Project>, CoreError> {
        read(&self.conn).map_err(|error| read_error(error.into()))
    }

    pub(crate) fn create_project(&mut self, name: &str) -> Changed<ProjectId> {
        self.change_projects(|tx| {
            let name = composed(name);
            let name = trimmed_name(&name, PROJECT_NAME)?;
            is_free_in_the_only_space(tx, name, None)?;
            add(tx, name)
        })
    }

    pub(crate) fn create_project_from(&mut self, code: &CodeFolder) -> Changed<ProjectId> {
        self.change_projects(|tx| {
            let id = add(tx, &free_name(tx, &code.name)?)?;
            set_code(tx, id, code)?;
            Ok(id)
        })
    }

    pub(crate) fn rename_project(&mut self, id: ProjectId, name: &str) -> Changed<()> {
        self.change_projects(|tx| {
            let name = composed(name);
            let name = trimmed_name(&name, PROJECT_NAME)?;
            is_free_in_the_only_space(tx, name, Some(id))?;
            found(tx.execute(
                "UPDATE projects SET name = ?2 WHERE id = ?1",
                params![id, name],
            )?)
        })
    }

    pub(crate) fn delete_project(&mut self, id: ProjectId) -> Changed<()> {
        self.change_projects(|tx| found(tx.execute("DELETE FROM projects WHERE id = ?1", [id])?))
    }

    pub(crate) fn set_project_code(
        &mut self,
        id: ProjectId,
        code: Option<&CodeFolder>,
    ) -> Changed<()> {
        self.change_projects(|tx| match code {
            Some(code) => set_code(tx, id, code),
            None => found(tx.execute("UPDATE projects SET code = NULL WHERE id = ?1", [id])?),
        })
    }

    pub(crate) fn set_project_style(
        &mut self,
        id: ProjectId,
        style: Option<SpeakingStyle>,
    ) -> Changed<()> {
        self.change_projects(|tx| {
            found(tx.execute(
                "UPDATE projects SET style = ?2 WHERE id = ?1",
                params![id, style],
            )?)
        })
    }

    pub(crate) fn choose_project(
        &mut self,
        id: Option<ProjectId>,
        is_meeting_live: bool,
    ) -> Changed<()> {
        self.change_projects(|tx| {
            found(tx.execute(
                "UPDATE preferences SET chosen_project = ?1
                 WHERE ?1 IS NULL OR EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
                [id],
            )?)?;
            if is_meeting_live {
                tx.execute(
                    &format!("UPDATE notes SET project_id = ?1 WHERE id = ({LIVE_NOTE})"),
                    [id],
                )?;
            }
            Ok(())
        })
    }

    pub(crate) fn move_note(
        &mut self,
        note: &NoteId,
        project: Option<ProjectId>,
        is_meeting_live: bool,
    ) -> Changed<()> {
        let note = sessions::NoteId::from(*note).0;
        self.change_projects(|tx| {
            found(tx.execute(
                "UPDATE notes SET project_id = ?2 WHERE id = ?1 AND (?2 IS NULL OR EXISTS (
                     SELECT 1 FROM projects
                     WHERE projects.id = ?2 AND projects.space_id = notes.space_id))",
                params![note, project],
            )?)?;
            if is_meeting_live {
                tx.execute(
                    &format!("UPDATE preferences SET chosen_project = ?2 WHERE ?1 = ({LIVE_NOTE})"),
                    params![note, project],
                )?;
            }
            Ok(())
        })
    }

    fn change_projects<T>(
        &mut self,
        work: impl FnOnce(&Transaction<'_>) -> Result<T, Fault>,
    ) -> Changed<T> {
        self.change(|tx, _| {
            let value = work(tx)?;
            tx.execute(
                "UPDATE preferences SET revision = revision + 1 WHERE id = 1",
                [],
            )?;
            Ok((value, read_preferences(tx)?))
        })
    }
}

pub(super) fn read(conn: &Connection) -> rusqlite::Result<Vec<Project>> {
    conn.prepare_cached("SELECT id, name, code, style FROM projects ORDER BY rowid")?
        .query_map([], |row| {
            Ok(Project {
                id: row.get(0)?,
                name: UserText::from(row.get_ref(1)?.as_str()?),
                code: row.get_ref(2)?.as_str_or_null()?.map(PathBuf::from),
                style: row.get(3)?,
            })
        })?
        .collect()
}

fn add(tx: &Transaction<'_>, name: &str) -> Result<ProjectId, Fault> {
    Ok(tx.query_row(
        "INSERT INTO projects (id, space_id, name)
         SELECT lower(hex(randomblob(16))), id, ?1 FROM spaces ORDER BY rowid LIMIT 1
         RETURNING id",
        [name],
        |row| row.get(0),
    )?)
}

fn set_code(tx: &Transaction<'_>, id: ProjectId, code: &CodeFolder) -> Result<(), Fault> {
    let is_taken = tx
        .prepare_cached("SELECT 1 FROM projects WHERE code = ?1 AND id <> ?2")?
        .exists(params![code.path, id])?;
    if is_taken {
        return Err(Fault::Is(ErrorCode::CodeTaken));
    }
    found(tx.execute(
        "UPDATE projects SET code = ?2 WHERE id = ?1",
        params![id, code.path],
    )?)
}

fn composed(name: &str) -> String {
    name.nfc().collect()
}

fn key(name: &str) -> String {
    composed(&composed(name.trim()).to_lowercase())
}

fn keys(tx: &Transaction<'_>, except: Option<ProjectId>) -> Result<HashSet<String>, Fault> {
    Ok(tx
        .prepare_cached("SELECT name FROM projects WHERE id IS NOT ?1")?
        .query_map([except], |row| Ok(key(row.get_ref(0)?.as_str()?)))?
        .collect::<rusqlite::Result<_>>()?)
}

fn is_free_in_the_only_space(
    tx: &Transaction<'_>,
    name: &str,
    except: Option<ProjectId>,
) -> Result<(), Fault> {
    if keys(tx, except)?.contains(&key(name)) {
        return Err(Fault::Is(ErrorCode::NameTaken));
    }
    Ok(())
}

fn free_name(tx: &Transaction<'_>, folder: &str) -> Result<String, Fault> {
    let taken = keys(tx, None)?;
    let plain = composed(folder).replace(char::is_control, " ");
    let base = match plain.trim() {
        "" => NAMELESS,
        name => name,
    };
    let mut number = 1_u64;
    loop {
        let end = match number {
            1 => String::new(),
            number => format!(" {number}"),
        };
        let start: String = base.chars().take(PROJECT_NAME - end.len()).collect();
        let name = format!("{}{end}", start.trim_end());
        if !taken.contains(&key(&name)) {
            return Ok(name);
        }
        number += 1;
    }
}

pub(super) fn join_folders_and_projects(tx: &Transaction<'_>) -> Result<(), Fault> {
    let run = |statement: &str| {
        fault_point(tx)?;
        Ok::<_, Fault>(tx.execute_batch(statement)?)
    };
    let chosen: Option<i64> = tx.query_row(
        "SELECT chosen_project FROM preferences WHERE id = 1",
        [],
        |row| row.get(0),
    )?;
    for statement in FOLDERS_BECOME_PROJECTS {
        run(statement)?;
    }
    let mut from_folders = HashMap::new();
    for folder in read(tx)? {
        let name = folder.name.as_str();
        match from_folders.entry(key(name)) {
            Entry::Vacant(place) => {
                place.insert(folder.id);
            }
            Entry::Occupied(_) => {
                fault_point(tx)?;
                one(tx.execute(
                    "UPDATE projects SET name = ?2 WHERE id = ?1",
                    params![folder.id, free_name(tx, name)?],
                )?)?;
            }
        }
    }
    let with_code = tx
        .prepare("SELECT id, name, folder, style FROM code_folders ORDER BY id")?
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<Vec<(i64, String, String, SpeakingStyle)>>>()?;
    let chosen_key = (with_code.iter())
        .find(|it| Some(it.0) == chosen)
        .map(|it| key(&it.1));
    for (old, name, code, style) in with_code {
        let key = key(&name);
        let is_for_the_chosen = chosen != Some(old) && chosen_key.as_ref() == Some(&key);
        let id = match from_folders.entry(key) {
            Entry::Occupied(folder) if !is_for_the_chosen => folder.remove(),
            _ => {
                fault_point(tx)?;
                add(tx, &free_name(tx, &name)?)?
            }
        };
        fault_point(tx)?;
        one(tx.execute(
            "UPDATE projects SET code = ?2, style = ?3 WHERE id = ?1",
            params![id, code, style],
        )?)?;
        if chosen == Some(old) {
            fault_point(tx)?;
            one(tx.execute(
                "UPDATE preferences SET chosen_project = ?1 WHERE id = 1",
                [id],
            )?)?;
        }
    }
    run("DROP TABLE code_folders")?;
    for table in TABLES_WITH_NEW_REFERENCES {
        let is_broken = tx
            .prepare("SELECT 1 FROM pragma_foreign_key_check(?1)")?
            .exists([table])?;
        if is_broken {
            return Err(Fault::Damaged);
        }
    }
    Ok(())
}
