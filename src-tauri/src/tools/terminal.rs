//! Terminal access for the agent, gated by the same permission policy as
//! computer input (kind: "terminal").

use std::path::Path;
use std::process::Stdio;

use serde_json::{json, Value};

const MAX_OUTPUT: usize = 60_000;

pub async fn run(command: &str, cwd: &Path, timeout_secs: u64) -> Value {
    let mut cmd = tokio::process::Command::new("cmd");
    cmd.arg("/C")
        .arg(command)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let child = cmd.spawn();
    let child = match child {
        Ok(c) => c,
        Err(e) => return json!({ "ok": false, "error": format!("could not start terminal: {e}") }),
    };

    match tokio::time::timeout(
        std::time::Duration::from_secs(timeout_secs.clamp(5, 600)),
        child.wait_with_output(),
    )
    .await
    {
        Ok(Ok(out)) => {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            json!({
                "ok": out.status.success(),
                "code": out.status.code(),
                "stdout": truncate(&stdout),
                "stderr": truncate(&stderr),
                "cwd": cwd.display().to_string(),
            })
        }
        Ok(Err(e)) => json!({ "ok": false, "error": format!("terminal failed: {e}") }),
        Err(_) => json!({
            "ok": false,
            "error": format!("command timed out after {timeout_secs}s and was killed")
        }),
    }
}

fn truncate(s: &str) -> String {
    if s.chars().count() <= MAX_OUTPUT {
        s.to_string()
    } else {
        s.chars().take(MAX_OUTPUT).collect::<String>() + "\n…(output truncated)"
    }
}

/// One-line summary for the Computer status panel.
pub fn summary_line(result: &Value) -> String {
    let text = result["stdout"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| result["stderr"].as_str())
        .or_else(|| result["error"].as_str())
        .unwrap_or("");
    let line = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("(no output)")
        .trim()
        .to_string();
    if line.chars().count() > 120 {
        line.chars().take(120).collect::<String>() + "…"
    } else {
        line
    }
}
