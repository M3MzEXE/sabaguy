//! On-disk store for speech model files.
//!
//! Everything lives under `<data dir>/models` and is served to the WebView
//! through the `model://` URI scheme (http://model.localhost on Windows), so
//! engines can load weights with plain fetches and the user can add, swap or
//! delete them at any time.

use std::path::{Path, PathBuf};

pub const PROTOCOL: &str = "model";

pub fn models_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("models")
}

/// Join a relative path safely under the store root.
pub fn safe_join(root: &Path, relative: &str) -> Option<PathBuf> {
    let rel = Path::new(relative.trim_start_matches('/'));
    if rel.as_os_str().is_empty()
        || rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    Some(root.join(rel))
}

/// Recursively list files under `root/prefix` as (relative path, size).
pub fn list_files(root: &Path, prefix: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let base = if prefix.trim().is_empty() {
        root.to_path_buf()
    } else {
        match safe_join(root, prefix) {
            Some(path) => path,
            None => return out,
        }
    };
    walk(root, &base, &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, out);
        } else if let Ok(meta) = entry.metadata() {
            if let Ok(rel) = path.strip_prefix(root) {
                out.push((rel.to_string_lossy().replace('\\', "/"), meta.len()));
            }
        }
    }
}

pub fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "html" => "text/html; charset=utf-8",
        "wav" => "audio/wav",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_escaping_paths() {
        let root = Path::new("C:\\data\\models");
        assert!(safe_join(root, "../secrets.txt").is_none());
        assert!(safe_join(root, "a/../../b").is_none());
        assert!(safe_join(root, "C:\\windows\\x").is_none());
        assert!(safe_join(root, "").is_none());
        assert!(safe_join(root, "whisper-base/model.safetensors").is_some());
    }

    #[test]
    fn lists_nested_files() {
        let dir = std::env::temp_dir().join(format!("sabaguy-models-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/b/x.bin"), b"12345").unwrap();
        std::fs::write(dir.join("a/y.json"), b"{}").unwrap();
        let files = list_files(&dir, "");
        assert_eq!(files.len(), 2);
        assert!(files.iter().any(|(p, size)| p == "a/b/x.bin" && *size == 5));
        assert!(files.iter().any(|(p, _)| p == "a/y.json"));
        let only_a = list_files(&dir, "a/b");
        assert_eq!(only_a.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
