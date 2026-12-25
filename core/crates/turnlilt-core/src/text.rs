use std::fmt;
use std::sync::Arc;

/// Text that a person wrote or said, such as a meeting title. Its `Debug` output never contains
/// it, so that no log, panic or error report can. Ask for it with [`UserText::as_str`] where it is
/// shown or stored. Cheap to clone.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
pub struct UserText(Arc<str>);

impl UserText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for UserText {
    fn from(text: String) -> Self {
        Self(text.into())
    }
}

impl From<&str> for UserText {
    fn from(text: &str) -> Self {
        Self(text.into())
    }
}

impl fmt::Debug for UserText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<user text>")
    }
}
