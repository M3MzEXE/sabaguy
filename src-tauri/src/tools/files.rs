//! File browsing and editing for the agent and the Files page.
//!
//! Paths are checked against `files.allowed_roots` when that list is non-empty.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::FilesConfig;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<String>,
}

/// Each conversation gets its own project folder under the app data dir.
pub fn workspace_root(data_dir: &Path, conversation: &str) -> PathBuf {
    let safe: String = conversation
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let id = if safe.is_empty() { "default".to_string() } else { safe };
    data_dir.join("projects").join(id)
}

/// Relative paths resolve inside the thread workspace; absolute paths pass through.
pub fn resolve_in_workspace(root: &Path, input: &str) -> PathBuf {
    let p = Path::new(input.trim());
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}
pub fn check_allowed(cfg: &FilesConfig, path: &Path) -> anyhow::Result<PathBuf> {
    let canonical = if path.exists() {
        path.canonicalize()?
    } else {
        let parent = path.parent().unwrap_or(Path::new("."));
        parent.canonicalize()?.join(path.file_name().unwrap_or_default())
    };
    if cfg.allowed_roots.is_empty() {
        return Ok(canonical);
    }
    for root in &cfg.allowed_roots {
        let root_path = Path::new(root);
        if let Ok(root_canon) = root_path.canonicalize() {
            if canonical.starts_with(&root_canon) {
                return Ok(canonical);
            }
        }
    }
    anyhow::bail!(
        "path '{}' is outside the allowed roots configured in files.allowed_roots",
        canonical.display()
    )
}

pub fn list_dir(cfg: &FilesConfig, dir: &str) -> anyhow::Result<Vec<DirEntry>> {
    let target = if dir.trim().is_empty() {
        dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
    } else {
        PathBuf::from(dir)
    };
    let target = check_allowed(cfg, &target)?;
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(&target)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        entries.push(DirEntry {
            name: entry.file_name().to_string_lossy().to_string(),
            path: entry.path().display().to_string(),
            is_dir: meta.is_dir(),
            size: meta.len(),
            modified: meta
                .modified()
                .ok()
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()),
        });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(entries)
}

const MAX_READ: u64 = 1_000_000;

pub fn read_file(cfg: &FilesConfig, path: &str) -> anyhow::Result<String> {
    let target = check_allowed(cfg, Path::new(path))?;
    let meta = std::fs::metadata(&target)?;
    if meta.len() > MAX_READ {
        anyhow::bail!("file is larger than 1 MB; refusing to read it whole");
    }
    Ok(std::fs::read_to_string(&target)?)
}

pub fn write_file(cfg: &FilesConfig, path: &str, content: &str) -> anyhow::Result<u64> {
    let target = check_allowed(cfg, Path::new(path))?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&target, content.as_bytes())?;
    Ok(content.len() as u64)
}

/// Replace `find` with `replace` in a file. `all = false` replaces the first
/// occurrence only; ambiguous multi-matches error so the model must be precise.
pub fn edit_file(
    cfg: &FilesConfig,
    path: &str,
    find: &str,
    replace: &str,
    all: bool,
) -> anyhow::Result<usize> {
    let target = check_allowed(cfg, Path::new(path))?;
    let content = std::fs::read_to_string(&target)?;
    let occurrences = content.matches(find).count();
    if occurrences == 0 {
        anyhow::bail!("the text to replace was not found in {path}");
    }
    if occurrences > 1 && !all {
        anyhow::bail!(
            "the text matches {occurrences} places in {path}; provide more context or set all=true"
        );
    }
    let updated = if all {
        content.replace(find, replace)
    } else {
        content.replacen(find, replace, 1)
    };
    std::fs::write(&target, updated)?;
    Ok(if all { occurrences } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_read_write_edit() {
        let dir = std::env::temp_dir().join(format!("sabaguy-fs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = FilesConfig { allowed_roots: vec![dir.display().to_string()] };
        let file = dir.join("note.txt");
        let path = file.display().to_string();

        write_file(&cfg, &path, "hello world\nhello again\n").unwrap();
        assert_eq!(read_file(&cfg, &path).unwrap(), "hello world\nhello again\n");

        assert!(edit_file(&cfg, &path, "hello", "x", false).is_err());
        assert_eq!(edit_file(&cfg, &path, "hello", "x", true).unwrap(), 2);
        assert_eq!(read_file(&cfg, &path).unwrap(), "x world\nx again\n");

        let n = edit_file(&cfg, &path, "x again", "goodbye", false).unwrap();
        assert_eq!(n, 1);
        assert_eq!(read_file(&cfg, &path).unwrap(), "x world\ngoodbye\n");

        let listed = list_dir(&cfg, &dir.display().to_string()).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].is_dir);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn blocks_paths_outside_roots() {
        let cfg = FilesConfig { allowed_roots: vec![std::env::temp_dir().display().to_string()] };
        let outside = dirs::home_dir().unwrap().join("sabaguy-outside-check.txt");
        let err = check_allowed(&cfg, &outside).unwrap_err().to_string();
        assert!(err.contains("outside the allowed roots"));
    }
}
