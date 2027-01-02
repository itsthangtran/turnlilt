use std::path::{Path, PathBuf};

use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};
use rusqlite::{Connection, params};

use super::Store;
use crate::answers::{AnswerSettings, Project, ProjectId, SpeakingStyle};
use crate::{CoreError, ErrorCode, Preferences, UserText};

/// The most characters that the instruction for answers can have.
pub const ANSWER_INSTRUCTION: usize = 200;

const STYLES: [(SpeakingStyle, &str); 3] = [
    (SpeakingStyle::Natural, "natural"),
    (SpeakingStyle::Professional, "professional"),
    (SpeakingStyle::Casual, "casual"),
];

impl ToSql for SpeakingStyle {
    fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
        let name = match self {
            Self::Natural => STYLES[0].1,
            Self::Professional => STYLES[1].1,
            Self::Casual => STYLES[2].1,
        };
        name.to_sql(target)
    }
}

impl FromSql for SpeakingStyle {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let name = value.as_str()?;
        let style = STYLES.iter().find(|(_, it)| *it == name);
        style.map(|(it, _)| *it).ok_or(FromSqlError::InvalidType)
    }
}

impl ToSql for ProjectId {
    fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
        self.0.to_sql(target)
    }
}

impl FromSql for ProjectId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        value.as_i64().map(Self)
    }
}

impl Store {
    pub(crate) fn add_project(&mut self, folder: &Path) -> Result<(Preferences, bool), CoreError> {
        let invalid = || CoreError::new(ErrorCode::RequestInvalid);
        if !folder.is_absolute() {
            return Err(invalid());
        }
        let real = folder.canonicalize().map_err(|_| invalid())?;
        if !real.is_dir() {
            return Err(invalid());
        }
        let name = real.file_name().and_then(|it| it.to_str());
        let (Some(name), Some(path)) = (name, real.to_str()) else {
            return Err(invalid());
        };
        self.update(
            |old| {
                let chosen = old.answers.project();
                chosen.is_none_or(|it| it.folder != real)
            },
            |tx| {
                tx.execute(
                    "INSERT INTO projects (name, folder, style)
                     SELECT ?1, ?2, answer_style FROM preferences WHERE id = 1
                     ON CONFLICT (folder) DO NOTHING",
                    [name, path],
                )?;
                tx.execute(
                    "UPDATE preferences SET revision = revision + 1,
                     chosen_project = (SELECT id FROM projects WHERE folder = ?1)
                     WHERE id = 1",
                    [path],
                )
            },
        )
    }

    pub(crate) fn remove_project(
        &mut self,
        id: ProjectId,
    ) -> Result<(Preferences, bool), CoreError> {
        self.knows_project(id)?;
        self.update(
            |_| true,
            |tx| {
                tx.execute(
                    "UPDATE preferences SET chosen_project = coalesce(
                         (SELECT min(id) FROM projects WHERE id > ?1),
                         (SELECT max(id) FROM projects WHERE id < ?1))
                     WHERE chosen_project = ?1",
                    [id],
                )?;
                tx.execute("DELETE FROM projects WHERE id = ?1", [id])?;
                tx.execute(
                    "UPDATE preferences SET revision = revision + 1 WHERE id = 1",
                    [],
                )
            },
        )
    }

    pub(crate) fn choose_project(
        &mut self,
        id: ProjectId,
    ) -> Result<(Preferences, bool), CoreError> {
        self.knows_project(id)?;
        self.update(
            |old| old.answers.chosen != Some(id),
            |tx| {
                tx.execute(
                    "UPDATE preferences SET chosen_project = ?1, revision = revision + 1
                     WHERE id = 1",
                    [id],
                )
            },
        )
    }

    pub(crate) fn set_project_style(
        &mut self,
        id: ProjectId,
        style: SpeakingStyle,
    ) -> Result<(Preferences, bool), CoreError> {
        self.knows_project(id)?;
        self.update(
            |old| {
                let mut projects = old.answers.projects.iter();
                projects.any(|it| it.id == id && it.style != style)
            },
            |tx| {
                tx.execute(
                    "UPDATE projects SET style = ?2 WHERE id = ?1",
                    params![id, style],
                )?;
                tx.execute(
                    "UPDATE preferences SET revision = revision + 1 WHERE id = 1",
                    [],
                )
            },
        )
    }

    pub(crate) fn set_answers_on(&mut self, is_on: bool) -> Result<(Preferences, bool), CoreError> {
        self.update(
            |old| old.answers.is_on != is_on,
            |tx| {
                tx.execute(
                    "UPDATE preferences SET answers_on = ?1, revision = revision + 1
                     WHERE id = 1",
                    [is_on],
                )
            },
        )
    }

    pub(crate) fn set_answer_style(
        &mut self,
        style: SpeakingStyle,
    ) -> Result<(Preferences, bool), CoreError> {
        self.update(
            |old| old.answers.new_style != style,
            |tx| {
                tx.execute(
                    "UPDATE preferences SET answer_style = ?1, revision = revision + 1
                     WHERE id = 1",
                    [style],
                )
            },
        )
    }

    pub(crate) fn set_answer_instruction(
        &mut self,
        text: &str,
    ) -> Result<(Preferences, bool), CoreError> {
        let text = text.trim();
        if text.chars().count() > ANSWER_INSTRUCTION || text.contains(char::is_control) {
            return Err(CoreError::new(ErrorCode::RequestInvalid));
        }
        self.update(
            |old| old.answers.instruction.as_str() != text,
            |tx| {
                tx.execute(
                    "UPDATE preferences SET answer_instruction = ?1, revision = revision + 1
                     WHERE id = 1",
                    [text],
                )
            },
        )
    }

    fn knows_project(&self, id: ProjectId) -> Result<(), CoreError> {
        let known = self.preferences()?.answers.projects;
        if known.iter().any(|it| it.id == id) {
            Ok(())
        } else {
            Err(CoreError::new(ErrorCode::NotFound))
        }
    }
}

pub(super) fn read(conn: &Connection) -> rusqlite::Result<AnswerSettings> {
    let projects = conn
        .prepare_cached("SELECT id, name, folder, style FROM projects ORDER BY id")?
        .query_map([], |row| {
            Ok(Project {
                id: row.get(0)?,
                name: UserText::from(row.get_ref(1)?.as_str()?),
                folder: PathBuf::from(row.get_ref(2)?.as_str()?),
                style: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    conn.query_row(
        "SELECT chosen_project, answer_style, answer_instruction, answers_on FROM preferences WHERE id = 1",
        [],
        |row| {
            Ok(AnswerSettings {
                projects,
                chosen: row.get(0)?,
                new_style: row.get(1)?,
                instruction: UserText::from(row.get_ref(2)?.as_str()?),
                is_on: row.get(3)?,
            })
        },
    )
}
