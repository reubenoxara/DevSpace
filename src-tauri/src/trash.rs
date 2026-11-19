//! Moving a folder or file to the user's Trash, so a deletion can be undone
//! in Finder (Put Back), through `NSFileManager`. Deleting a runner agent, a
//! client, a repo, a Claude account or a pipeline file goes this way.

use std::path::{Path, PathBuf};

use objc2_foundation::{NSFileManager, NSString, NSURL};

/// Moves `path` to the Trash and returns where it went. Refuses a symbolic
/// link, so only the folder itself is ever moved.
pub fn move_to_trash(path: &Path) -> Result<PathBuf, String> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| format!("Couldn't find {}: {e}", path.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{} is a symbolic link.", path.display()));
    }
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let mut moved: Option<objc2::rc::Retained<NSURL>> = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut moved))
        .map_err(|e| {
            format!(
                "Couldn't move it to the Trash: {}",
                e.localizedDescription()
            )
        })?;
    Ok(moved
        .and_then(|u| u.path())
        .map(|p| PathBuf::from(p.to_string()))
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_symbolic_link_and_a_missing_path() {
        let tmp = tempfile::tempdir().unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(tmp.path(), &link).unwrap();
        assert!(move_to_trash(&link).unwrap_err().contains("symbolic link"));
        assert!(link.exists(), "the link stays where it was");
        assert!(move_to_trash(&tmp.path().join("nope")).is_err());
    }

    /// Moves a temporary folder to the real Trash and puts nothing back, so
    /// ignored: `cargo test --manifest-path src-tauri/Cargo.toml real_trash -- --ignored`.
    #[test]
    #[ignore]
    fn real_trash() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("devspace-trash-test");
        std::fs::create_dir_all(dir.join("out")).unwrap();
        std::fs::write(dir.join("agent.json"), "{}").unwrap();
        let to = move_to_trash(&dir).unwrap();
        assert!(!dir.exists());
        assert!(to.join("agent.json").is_file(), "{}", to.display());
        std::fs::remove_dir_all(&to).unwrap();
    }
}
