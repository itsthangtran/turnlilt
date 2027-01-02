use rusqlite::Connection;
use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};

use super::{Store, projects};
use crate::answers::{AnswerSettings, SpeakingStyle};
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

impl Store {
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
            |old| old.answers.style != style,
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
}

pub(super) fn read(conn: &Connection) -> rusqlite::Result<AnswerSettings> {
    let projects = projects::read(conn)?;
    conn.query_row(
        "SELECT chosen_project, answer_style, answer_instruction, answers_on FROM preferences WHERE id = 1",
        [],
        |row| {
            Ok(AnswerSettings {
                projects,
                chosen: row.get(0)?,
                style: row.get(1)?,
                instruction: UserText::from(row.get_ref(2)?.as_str()?),
                is_on: row.get(3)?,
            })
        },
    )
}
