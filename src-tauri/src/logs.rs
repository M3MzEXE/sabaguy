//! A small append-only log file under the data directory. Errors that happen
//! in background turns, the scheduler or MCP connections would otherwise be
//! invisible in a GUI app with no console.

use std::io::Write;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;

static LOG_FILE: std::sync::OnceLock<Mutex<std::fs::File>> = std::sync::OnceLock::new();
static LOG_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn init(data_dir: &Path) {
    let path = data_dir.join("sabaguy.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = LOG_FILE.set(Mutex::new(file));
        let _ = LOG_PATH.set(path);
    }
}

pub fn log(message: impl AsRef<str>) {
    if let Some(file) = LOG_FILE.get() {
        let mut file = file.lock();
        let _ = writeln!(
            file,
            "[{}] {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            message.as_ref()
        );
    }
}

pub fn log_path() -> Option<PathBuf> {
    LOG_PATH.get().cloned()
}
