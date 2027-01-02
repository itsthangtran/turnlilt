//! The projects to choose from, and the one that answers use and that new meetings belong to. The menu
//! and the panel show the same.

use turnlilt_core::UserText;
use turnlilt_core::answers::AnswerSettings;
use turnlilt_core::notes::ProjectId;

pub const NO_PROJECT: &str = "No Project";

/// Without `Debug`, because names are private.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProjectChoice {
    /// In the order they were created.
    pub projects: Vec<(ProjectId, UserText)>,
    pub chosen: Option<ProjectId>,
}

impl ProjectChoice {
    pub fn new(settings: &AnswerSettings) -> Self {
        let projects = settings.projects.iter();
        Self {
            projects: projects.map(|it| (it.id, it.name.clone())).collect(),
            chosen: settings.chosen,
        }
    }

    /// Whether the settings still say this.
    pub fn is_of(&self, settings: &AnswerSettings) -> bool {
        let projects = settings.projects.iter();
        self.chosen == settings.chosen
            && projects
                .map(|it| (it.id, &it.name))
                .eq(self.projects.iter().map(|(id, name)| (*id, name)))
    }

    /// The name of the chosen one.
    pub fn name(&self) -> Option<&str> {
        let mut projects = self.projects.iter();
        let chosen = projects.find(|(id, _)| Some(*id) == self.chosen);
        chosen.map(|(_, name)| name.as_str())
    }
}
