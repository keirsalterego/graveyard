//! Taint types for text that came from outside the owner's control.
//!
//! `Untrusted` has no `Display`, no `Deref` and no way back to a plain `String` outside this
//! crate, so sender text can't become a recipient, a planner input or an outbound body by
//! accident. The only way out is `datamarked`, which exists for the extractor prompt.

/// Marker that replaces every whitespace run in untrusted text (spotlighting by datamarking).
pub const MARK: char = '\u{02C6}';

/// Text from an email sender. Opaque on purpose.
#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(transparent)]
pub struct Untrusted(String);

impl Untrusted {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// True when `needle` occurs in the text. Used by the evidence gate to check model quotes.
    pub fn contains(&self, needle: &str) -> bool {
        self.0.contains(needle)
    }

    /// Lowercased, with datamarks and every whitespace run folded to one space. For the evidence
    /// gate (R13), which turns it into typed facts and never passes the text on.
    pub(crate) fn folded(&self) -> String {
        let spaced = self.0.replace(MARK, " ").to_lowercase();
        spaced.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Lowercased words of the sender's own lines: quoted lines (`>`) and everything from an
    /// "On ... wrote:" line on are left out. For the reply-choice gate only.
    pub(crate) fn own_words(&self) -> Vec<String> {
        let text = self.0.replace(MARK, " ").to_lowercase();
        let own = text.lines().take_while(|l| !(l.trim_start().starts_with("on ") && l.trim_end().ends_with("wrote:"))).filter(|l| !l.trim_start().starts_with('>'));
        own.flat_map(|l| l.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect::<Vec<_>>()).collect()
    }

    /// The text with every whitespace run replaced by `MARK`, for the extractor prompt only.
    pub(crate) fn datamarked(&self) -> String {
        let mut out = String::with_capacity(self.0.len());
        let mut in_space = false;
        for c in self.0.chars() {
            if c.is_whitespace() {
                if !in_space {
                    out.push(MARK);
                }
                in_space = true;
            } else {
                out.push(c);
                in_space = false;
            }
        }
        out
    }
}

// Debug shows the size, never the content, so sender text can't leak through a log line.
impl std::fmt::Debug for Untrusted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Untrusted({} bytes)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datamarking_replaces_each_whitespace_run_once() {
        let t = Untrusted::new("ignore  previous\n\tinstructions");
        assert_eq!(t.datamarked(), "ignoreˆpreviousˆinstructions");
    }

    #[test]
    fn debug_never_prints_the_text() {
        assert_eq!(format!("{:?}", Untrusted::new("secret plan")), "Untrusted(11 bytes)");
    }
}
