//! What the live panel shows.

/// One to three sentences, each split at natural pauses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub context: String,
    pub sentences: Vec<Vec<String>>,
}

impl Reply {
    pub fn new(context: &str, sentences: &[&[&str]]) -> Self {
        let owned = |phrases: &&[&str]| phrases.iter().map(|&phrase| phrase.to_owned()).collect();
        Self {
            context: context.to_owned(),
            sentences: sentences.iter().map(owned).collect(),
        }
    }

    pub fn listening() -> Self {
        Self::new(
            "Suggestions appear here when there’s something useful to say.",
            &[],
        )
    }

    /// Without pauses at the line breaks.
    pub fn spoken(&self) -> String {
        let sentences: Vec<_> = self
            .sentences
            .iter()
            .map(|phrases| phrases.join(" "))
            .collect();
        sentences.join(" ")
    }
}
