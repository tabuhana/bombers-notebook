//! What is said about the person's own AI.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A key or a PIN. It is said only to the brain, and shows in nothing that is printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(key: &str) -> Self {
        Self(key.trim().into())
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a secret")
    }
}

/// One to connect. With the name of one that is there, it takes its place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewAi {
    pub name: String,
    /// Such as `http://localhost:11434/v1`.
    pub address: String,
    pub key: Option<Secret>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// What the AI has to keep to, whatever the turns say.
    pub rules: Option<String>,
    pub turns: Vec<Turn>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub by: Speaker,
    pub words: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Speaker {
    Person,
    Ai,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ask;

    #[test]
    fn a_key_is_never_printed() {
        let ai = NewAi {
            name: "Home".into(),
            address: "https://ai.example/v1".into(),
            key: Some(Secret::new(" not-to-be-seen\n")),
        };
        assert_eq!(ai.key.as_ref().unwrap().reveal(), "not-to-be-seen");
        let printed = format!("{:?}", Ask::Connect { n: 1, ai });
        assert!(!printed.contains("not-to-be-seen"), "{printed}");
    }
}
