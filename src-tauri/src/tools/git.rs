//! Built-in git support by driving the standard `git` executable.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitOutput {
    pub ok: bool,
    pub code: Option<i32>,
    pub command: String,
    pub stdout: String,
    pub stderr: String,
}

/// Keep tool output inside a sane context budget.
fn cap(s: String) -> String {
    const MAX: usize = 20_000;
    if s.chars().count() <= MAX {
        s
    } else {
        let mut out: String = s.chars().take(MAX).collect();
        out.push_str("\\n…(truncated)");
        out
    }
}

pub async fn run_git(repo: &str, args: &[&str]) -> GitOutput {
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("-C").arg(repo).args(args);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    match cmd.output().await {
        Ok(output) => GitOutput {
            ok: output.status.success(),
            code: output.status.code(),
            command: format!("git -C {repo} {}", args.join(" ")),
            stdout: cap(String::from_utf8_lossy(&output.stdout).to_string()),
            stderr: cap(String::from_utf8_lossy(&output.stderr).to_string()),
        },
        Err(e) => GitOutput {
            ok: false,
            code: None,
            command: format!("git -C {repo} {}", args.join(" ")),
            stdout: String::new(),
            stderr: format!("could not run git: {e}. Install Git for Windows and put it on PATH."),
        },
    }
}

pub async fn status(repo: &str) -> GitOutput {
    run_git(repo, &["status", "--porcelain=v1", "-b"]).await
}

pub async fn diff(repo: &str, file: Option<&str>, staged: bool) -> GitOutput {
    let mut args = vec!["diff"];
    if staged {
        args.push("--cached");
    }
    if let Some(f) = file {
        args.push("--");
        args.push(f);
    }
    run_git(repo, &args).await
}

pub async fn log(repo: &str, limit: usize) -> GitOutput {
    let n = format!("-{limit}");
    run_git(repo, &["log", &n, "--oneline", "--decorate"]).await
}

pub async fn commit(repo: &str, message: &str, stage_all: bool) -> GitOutput {
    if stage_all {
        let add = run_git(repo, &["add", "-A"]).await;
        if !add.ok {
            return add;
        }
    }
    run_git(repo, &["commit", "-m", message]).await
}

pub async fn branch_list(repo: &str) -> GitOutput {
    run_git(repo, &["branch", "--no-color"]).await
}

async fn git_in(repo: &std::path::Path, args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut cmd = tokio::process::Command::new("git");
    cmd.arg("-C").arg(repo).args(args);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.output().await
}

/// Commit the workspace state before a turn so changes are recoverable.
/// Returns the commit label when something was committed.
pub async fn checkpoint(repo: &std::path::Path) -> Option<String> {
    if !repo.exists() {
        return None;
    }
    if !repo.join(".git").exists() {
        let out = git_in(repo, &["init"]).await.ok()?;
        if !out.status.success() {
            return None;
        }
    }
    let status = git_in(repo, &["status", "--porcelain"]).await.ok()?;
    if status.stdout.is_empty() {
        return None;
    }
    git_in(repo, &["add", "-A"]).await.ok()?;
    let label = format!("checkpoint {}", chrono::Utc::now().format("%Y-%m-%d %H:%M:%S"));
    let out = git_in(
        repo,
        &[
            "-c", "user.name=Sabaguy",
            "-c", "user.email=checkpoint@local",
            "commit", "-m", &label,
        ],
    )
    .await
    .ok()?;
    if out.status.success() {
        Some(label)
    } else {
        None
    }
}