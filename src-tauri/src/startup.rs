//! Start on boot and tray behavior.
//!
//! Autostart is a per-user registry Run entry. When the user chooses "tray"
//! mode the entry launches the app with `--tray` so it comes up hidden.

use serde::Serialize;

use crate::config::StartupMode;

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "Sabaguy";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupState {
    pub autostart: bool,
    pub mode: StartupMode,
}

fn reg(args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut cmd = std::process::Command::new("reg");
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output()
}

pub fn is_enabled() -> bool {
    matches!(
        reg(&["query", RUN_KEY, "/v", VALUE_NAME]),
        Ok(out) if out.status.success()
    )
}

pub fn enable(mode: StartupMode) -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let value = match mode {
        StartupMode::Tray => format!("\"{}\" --tray", exe.display()),
        StartupMode::Window => format!("\"{}\"", exe.display()),
    };
    let out = reg(&["add", RUN_KEY, "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &value, "/f"])?;
    if !out.status.success() {
        anyhow::bail!(
            "reg add failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

pub fn disable() -> anyhow::Result<()> {
    let out = reg(&["delete", RUN_KEY, "/v", VALUE_NAME, "/f"])?;
    // Deleting a missing value exits non-zero; that is fine.
    let _ = out;
    Ok(())
}

pub fn apply(autostart: bool, mode: StartupMode) -> anyhow::Result<StartupState> {
    if autostart {
        enable(mode)?;
    } else {
        disable()?;
    }
    Ok(StartupState { autostart: is_enabled(), mode })
}

pub fn state(mode: StartupMode) -> StartupState {
    StartupState {
        autostart: is_enabled(),
        mode,
    }
}

/// True when this process was started by the boot entry in tray mode.
pub fn launched_for_tray() -> bool {
    std::env::args().any(|a| a == "--tray")
}
