//! Local workspace state for the editor: recent graph list and crash recovery.
//!
//! The files live next to the settings file by default (`GLAZE_STATE_DIR` overrides
//! the folder), so a crash or forced close leaves one recovery file that the next
//! launch offers to open.

use glaze_core::error::Result;
use glaze_core::graph::{load_project, save_project, Project};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of recent graph entries kept in the list.
pub const MAX_RECENT: usize = 12;

/// One entry in the Recent graphs list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentEntry {
    pub path: String,
    pub name: String,
    pub opened_at: u64,
}

/// Crash recovery metadata written next to `recovery.glaze`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryMeta {
    pub original_path: Option<String>,
    pub name: String,
    pub saved_at: u64,
}

/// Folder for settings, recent graphs and the recovery file.
pub fn default_state_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("GLAZE_STATE_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    crate::primer::settings_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("glaze"))
}

pub fn recent_path(dir: &Path) -> PathBuf {
    dir.join("recent.json")
}

pub fn recovery_project_path(dir: &Path) -> PathBuf {
    dir.join("recovery.glaze")
}

pub fn recovery_meta_path(dir: &Path) -> PathBuf {
    dir.join("recovery.json")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Read the recent graph list. Missing or corrupt files give an empty list.
pub fn load_recent(dir: &Path) -> Vec<RecentEntry> {
    let Ok(text) = std::fs::read_to_string(recent_path(dir)) else {
        return Vec::new();
    };
    let Ok(mut entries) = serde_json::from_str::<Vec<RecentEntry>>(&text) else {
        return Vec::new();
    };
    entries.retain(|e| !e.path.trim().is_empty());
    entries.truncate(MAX_RECENT);
    entries
}

/// Add a graph to the front of the recent list, remove duplicates by path and
/// write the list atomically. Returns the saved list.
pub fn remember_recent(dir: &Path, path: &Path, name: &str) -> Vec<RecentEntry> {
    let mut entries = load_recent(dir);
    let text = path.to_string_lossy().to_string();
    entries.retain(|e| e.path != text);
    entries.insert(
        0,
        RecentEntry {
            path: text,
            name: name.to_string(),
            opened_at: now_secs(),
        },
    );
    entries.truncate(MAX_RECENT);
    let _ = write_json_atomic(&recent_path(dir), &entries);
    entries
}

/// Remove one entry from the recent list by path.
pub fn forget_recent(dir: &Path, path: &str) -> Vec<RecentEntry> {
    let mut entries = load_recent(dir);
    entries.retain(|e| e.path != path);
    let _ = write_json_atomic(&recent_path(dir), &entries);
    entries
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| glaze_core::error::GlazeError::io(format!("create state folder: {e}")))?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| glaze_core::error::GlazeError::io(format!("serialise state: {e}")))?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)
        .map_err(|e| glaze_core::error::GlazeError::io(format!("write state file: {e}")))?;
    replace_file(&tmp, path)
        .map_err(|e| glaze_core::error::GlazeError::io(format!("replace state file: {e}")))?;
    Ok(())
}

/// Rename a temp file over its destination. Windows cannot rename onto an
/// existing file, so remove the destination first there.
fn replace_file(tmp: &Path, path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(tmp, path)
}

/// Write the crash recovery project and its metadata atomically.
pub fn write_recovery(
    dir: &Path,
    project: &Project,
    original_path: Option<&Path>,
) -> Result<RecoveryMeta> {
    std::fs::create_dir_all(dir)
        .map_err(|e| glaze_core::error::GlazeError::io(format!("create state folder: {e}")))?;
    let project_path = recovery_project_path(dir);
    let tmp = dir.join(format!("recovery.{}.glaze.tmp", std::process::id()));
    save_project(&tmp, project)?;
    replace_file(&tmp, &project_path)
        .map_err(|e| glaze_core::error::GlazeError::io(format!("replace recovery file: {e}")))?;
    let meta = RecoveryMeta {
        original_path: original_path.map(|p| p.to_string_lossy().to_string()),
        name: project.name.clone(),
        saved_at: now_secs(),
    };
    write_json_atomic(&recovery_meta_path(dir), &meta)?;
    Ok(meta)
}

/// Read recovery metadata when a recovery project file exists.
pub fn recovery_info(dir: &Path) -> Option<RecoveryMeta> {
    if !recovery_project_path(dir).exists() {
        return None;
    }
    let text = std::fs::read_to_string(recovery_meta_path(dir)).ok()?;
    serde_json::from_str::<RecoveryMeta>(&text).ok()
}

/// Load the recovery project and metadata after a crash.
pub fn load_recovery(dir: &Path) -> Option<(RecoveryMeta, Project)> {
    let meta = recovery_info(dir)?;
    let project = load_project(recovery_project_path(dir)).ok()?;
    Some((meta, project))
}

/// Remove the recovery files after a successful save or an explicit discard.
pub fn clear_recovery(dir: &Path) {
    let _ = std::fs::remove_file(recovery_project_path(dir));
    let _ = std::fs::remove_file(recovery_meta_path(dir));
}

#[cfg(test)]
mod tests {
    use super::*;
    use glaze_core::graph::Node;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glaze-workspace-{tag}-{}-{}",
            std::process::id(),
            now_secs()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn recent_list_deduplicates_and_keeps_newest_first() {
        let dir = temp_dir("recent");
        let a = dir.join("a.glaze");
        let b = dir.join("b.glaze");
        remember_recent(&dir, &a, "A");
        remember_recent(&dir, &b, "B");
        let list = remember_recent(&dir, &a, "A again");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].path, a.to_string_lossy());
        assert_eq!(list[0].name, "A again");
        assert_eq!(list[1].path, b.to_string_lossy());
        let listed = forget_recent(&dir, &b.to_string_lossy());
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].path, a.to_string_lossy());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_round_trip_survives_reload() {
        let dir = temp_dir("recovery");
        let mut project = Project::empty("Recovery Test");
        project.add_node(Node::new("u", "uniform"));
        let original = dir.join("work.glaze");
        let meta = write_recovery(&dir, &project, Some(&original)).unwrap();
        assert_eq!(meta.name, "Recovery Test");
        assert_eq!(
            meta.original_path.as_deref(),
            Some(original.to_string_lossy().as_ref())
        );
        assert!(recovery_info(&dir).is_some());
        let (loaded_meta, loaded) = load_recovery(&dir).expect("recovery available");
        assert_eq!(loaded_meta, meta);
        assert_eq!(loaded.name, "Recovery Test");
        assert_eq!(loaded.nodes.len(), 1);
        clear_recovery(&dir);
        assert!(recovery_info(&dir).is_none());
        assert!(load_recovery(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
