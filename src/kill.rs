//! Kill switch L1: a latch file. `graveyard kill` creates it; the engine checks it before every
//! email and before every effect, and a run refuses to start while it exists.
//! `graveyard kill --clear` removes it. The model port polls it during a call (`ports::model`).

use std::path::Path;

/// Default latch path, relative to the working directory.
pub const LATCH: &str = "KILL";

pub fn latched(latch: &Path) -> bool {
    latch.exists()
}

/// Create the latch. The file holds when and why, for the report.
///
/// # Errors
///
/// When the file cannot be written.
pub fn set(latch: &Path, reason: &str) -> std::io::Result<()> {
    std::fs::write(latch, format!("{} {reason}\n", chrono::Utc::now().to_rfc3339()))
}

/// Remove the latch. A missing latch is not an error.
///
/// # Errors
///
/// When the file exists but cannot be removed.
pub fn clear(latch: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(latch) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_then_clear() {
        let dir = tempfile::tempdir().unwrap();
        let latch = dir.path().join("KILL");
        assert!(!latched(&latch));
        set(&latch, "test").unwrap();
        assert!(latched(&latch));
        clear(&latch).unwrap();
        clear(&latch).unwrap();
        assert!(!latched(&latch));
    }
}
