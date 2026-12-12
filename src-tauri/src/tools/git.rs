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
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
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
