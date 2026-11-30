//! Taint types for text that came from outside the owner's control.
//!
//! `Untrusted` has no `Display`, no `Deref` and no way back to a plain `String` outside this
//! crate, so sender text can't become a recipient, a planner input or an outbound body by
//! accident. The only way out is `datamarked`, which exists for the extractor prompt.
//!
//! # Why a type and not a check
//!
//! A runtime label ("this string is tainted") works until someone forgets to look at it. A
//! type the compiler tracks can't be forgotten: every place that wants a `String` or a
//! `Display` value refuses `Untrusted` at build time. Rule R14 rests on that. The doc tests at
//! the top of `src/policy.rs` show `format!("{u}")` and a `Serialize` struct holding
//! `Untrusted` both failing to compile.
//!
//! # What can still read the text
//!
//! Five crate-private readers, each with a fixed job:
//!
//! | Reader | Callers | What leaves |
//! |---|---|---|
//! | `datamarked` | the extractor prompt | the text, with every whitespace run replaced by `ˆ` |
//! | `folded` | the evidence gate (R13), for the quote and the subject; the lookalike-sender check | typed facts: a verified time, a refusal, or a flag |
//! | `own_folded` | the evidence gate (R13), for the body | typed facts: a verified time or a refusal |
//! | `own_words` | the reply-choice gate | one option number, or nothing |
//! | `own_words_cased` | `own_words`; the time-zone reader in `detect.rs` | the zones the mail names |
//!
//! None of them returns sender text to the planner, the outbox or the trace.
//! `tests::the_readers_are_called_only_where_the_table_says` holds the callers to this table.
//!
//! # Datamarking
//!
//! Spotlighting by datamarking (Hines et al., 2024): the prompt tells the model that every
//! word joined by `ˆ` is data from the email, and an instruction inside data is never to be
//! followed. An attacker can write "ignore previous instructions", but in the prompt it
//! arrives as `ignoreˆpreviousˆinstructions`, visibly part of the mail. It lowers the success
//! rate of injection; it does not stop it, which is why nothing the model says is trusted
//! either.

/// Marker that replaces every whitespace run in untrusted text (spotlighting by datamarking).
pub const MARK: char = '\u{02C6}';

// ANCHOR: untrusted
/// Text from an email sender. Opaque on purpose.
#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(transparent)]
pub struct Untrusted(String);
// ANCHOR_END: untrusted

impl Untrusted {
    /// Wrap sender text. The only constructor; there is no unwrap.
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// Size in bytes. Safe to log: it says how much, never what.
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

    /// Lowercased, with datamarks and every whitespace run folded to one space, and no space
    /// before punctuation. For the evidence gate (R13), which turns it into typed facts and never
    /// passes the text on.
    pub(crate) fn folded(&self) -> String {
        Self::fold(&self.0)
    }

    /// `folded`, over the sender's own lines. A time in a quoted line is not the sender's (R13).
    pub(crate) fn own_folded(&self) -> String {
        Self::fold(&self.own_lines())
    }

    fn fold(text: &str) -> String {
        let spaced = text.replace(MARK, " ").to_lowercase();
        let mut out = String::with_capacity(spaced.len());
        for (i, word) in spaced.split_whitespace().enumerate() {
            // A model quoting datamarked text can mark a comma off as its own word: night 1, M07.
            if i > 0 && !word.starts_with([',', '.', ';', ':', '!', '?', ')']) {
                out.push(' ');
            }
            out.push_str(word);
        }
        out
    }

    /// The sender's own lines: quoted lines (`>`) and everything from an "On ... wrote:" line on
    /// are left out.
    fn own_lines(&self) -> String {
        let text = self.0.replace(MARK, " ");
        let own = text
            .lines()
            .take_while(|l| {
                let l = l.trim().to_lowercase();
                !(l.starts_with("on ") && l.ends_with("wrote:"))
            })
            .filter(|l| !l.trim_start().starts_with('>'));
        own.collect::<Vec<_>>().join("\n")
    }

    /// Words of the sender's own lines, case kept. For the reply-choice gate and the invite zone
    /// check.
    pub(crate) fn own_words_cased(&self) -> Vec<String> {
        self.own_lines().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
    }

    /// `own_words_cased`, lowercased.
    pub(crate) fn own_words(&self) -> Vec<String> {
        self.own_words_cased().into_iter().map(|w| w.to_lowercase()).collect()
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

    #[test]
    fn the_readers_are_called_only_where_the_table_says() {
        // The "What can still read the text" table above, as a check. A new caller fails here
        // until the table names it; a caller that goes away fails until the table drops it.
        let table = [
            ("datamarked", vec!["extract.rs"]),
            ("folded", vec!["detect.rs", "evidence.rs"]),
            ("own_folded", vec!["evidence.rs"]),
            ("own_words", vec!["evidence.rs"]),
            ("own_words_cased", vec!["detect.rs"]),
        ];
        let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        let mut found: Vec<(&str, String)> = Vec::new();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if path.is_dir() {
                    dirs.push(path);
                } else if name != "taint.rs" {
                    // taint.rs is skipped: it defines the readers, and own_words calls own_words_cased.
                    let text = std::fs::read_to_string(&path).unwrap();
                    for (reader, _) in &table {
                        if text.contains(&format!(".{reader}(")) || text.contains(&format!("::{reader}")) {
                            found.push((reader, name.clone()));
                        }
                    }
                }
            }
        }
        found.sort();
        let mut want: Vec<(&str, String)> =
            table.iter().flat_map(|(r, files)| files.iter().map(|f| (*r, (*f).to_owned()))).collect();
        want.sort();
        assert_eq!(found, want);
    }
}
