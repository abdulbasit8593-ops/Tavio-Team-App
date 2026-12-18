//! The bench report file.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

/// Writes `report` as pretty JSON to `<dir>/<stamp>.json`, creating `dir`. The stamp may hold only
/// ASCII letters, digits, `-` and `_`, so the file can never land outside `dir`.
pub fn write_report(dir: &Path, stamp: &str, report: &serde_json::Value) -> std::io::Result<PathBuf> {
    let safe = !stamp.is_empty() && stamp.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !safe {
        return Err(Error::new(ErrorKind::InvalidInput, format!("bad report stamp: {stamp:?}")));
    }
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{stamp}.json"));
    let text = serde_json::to_string_pretty(report).map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
    std::fs::write(&path, text)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_only_under_the_given_folder() {
        let dir = tempfile::tempdir().unwrap();
        let p = write_report(dir.path(), "2026-11-12_10-00-00", &serde_json::json!({ "picked": "scheme" })).unwrap();
        assert_eq!(p, dir.path().join("2026-11-12_10-00-00.json"));
        assert!(std::fs::read_to_string(&p).unwrap().contains("scheme"));
        for bad in ["../x", "a/b", "a\\b", "", "a.b"] {
            assert_eq!(write_report(dir.path(), bad, &serde_json::json!({})).unwrap_err().kind(), std::io::ErrorKind::InvalidInput, "{bad}");
        }
    }
}
