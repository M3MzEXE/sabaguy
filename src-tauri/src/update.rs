//! Update checking against the project's GitHub releases.
//!
//! Queries the latest release, compares versions and can download + launch the
//! Windows installer. Nothing is installed without the user pressing Install.

use serde::Serialize;
use serde_json::Value;

pub const REPO: &str = "M3MzEXE/sabaguy";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub notes: String,
    pub published_at: String,
    pub installer_url: Option<String>,
    pub installer_name: Option<String>,
    pub release_url: String,
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split('.')
            .map(|part| {
                part.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    };
    let a = parse(latest);
    let b = parse(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

pub async fn check(http: &reqwest::Client) -> Result<UpdateInfo, String> {
    match check_nsis_folder(http).await {
        Ok(info) => Ok(info),
        Err(folder_error) => check_releases(http)
            .await
            .map_err(|release_error| format!("{folder_error} ({release_error})")),
    }
}

/// The landing page links the installer inside the repo, so updates are read
/// from the same place: the nsis bundle folder, version parsed from the filename.
async fn check_nsis_folder(http: &reqwest::Client) -> Result<UpdateInfo, String> {
    let url = format!(
        "https://api.github.com/repos/{REPO}/contents/src-tauri/target/release/bundle/nsis"
    );
    let resp = http
        .get(&url)
        .header("User-Agent", "sabaguy-updater")
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("could not reach GitHub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("nsis folder returned HTTP {}", resp.status()));
    }
    let entries: Vec<Value> = resp
        .json()
        .await
        .map_err(|e| format!("could not decode folder listing: {e}"))?;

    let mut best: Option<(String, String, String)> = None; // version, name, url
    for entry in entries {
        let name = entry["name"].as_str().unwrap_or("");
        let Some(version) = parse_installer_version(name) else { continue };
        let url = entry["download_url"].as_str().unwrap_or("").to_string();
        let better = match &best {
            Some((v, _, _)) => is_newer(&version, v),
            None => true,
        };
        if better {
            best = Some((version, name.to_string(), url));
        }
    }
    let (latest, name, url) = best.ok_or("no installer found in the nsis folder")?;
    Ok(UpdateInfo {
        current: CURRENT_VERSION.to_string(),
        available: is_newer(&latest, CURRENT_VERSION),
        latest,
        notes: String::new(),
        published_at: String::new(),
        installer_url: if url.is_empty() { None } else { Some(url) },
        installer_name: Some(name),
        release_url: format!("https://github.com/{REPO}"),
    })
}

/// `Sabaguy_1.2.0_x64-setup.exe` -> `1.2.0`
pub fn parse_installer_version(name: &str) -> Option<String> {
    let rest = name.strip_prefix("Sabaguy_")?;
    let version = rest.split('_').next()?;
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() < 2 || !parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty()) {
        return None;
    }
    Some(version.to_string())
}

async fn check_releases(http: &reqwest::Client) -> Result<UpdateInfo, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let resp = http
        .get(&url)
        .header("User-Agent", "sabaguy-updater")
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("could not reach GitHub: {e}"))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("no published release found for this repository yet".into());
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {}", resp.status()));
    }
    let release: Value = resp
        .json()
        .await
        .map_err(|e| format!("could not decode release: {e}"))?;

    let tag = release["tag_name"].as_str().unwrap_or("0.0.0");
    let latest = tag.trim_start_matches('v').to_string();
    let notes = release["body"].as_str().unwrap_or("").to_string();
    let published_at = release["published_at"].as_str().unwrap_or("").to_string();
    let release_url = release["html_url"].as_str().unwrap_or("").to_string();

    let mut installer_url = None;
    let mut installer_name = None;
    if let Some(assets) = release["assets"].as_array() {
        for asset in assets {
            let name = asset["name"].as_str().unwrap_or("");
            let lower = name.to_lowercase();
            if lower.ends_with("-setup.exe") || lower.ends_with(".msi") {
                installer_url = asset["browser_download_url"].as_str().map(str::to_string);
                installer_name = Some(name.to_string());
                if lower.ends_with("-setup.exe") {
                    break; // prefer the NSIS setup exe
                }
            }
        }
    }

    Ok(UpdateInfo {
        current: CURRENT_VERSION.to_string(),
        available: is_newer(&latest, CURRENT_VERSION),
        latest,
        notes,
        published_at,
        installer_url,
        installer_name,
        release_url,
    })
}

/// Download the installer to the temp directory. Returns its path.
pub async fn download_installer(
    http: &reqwest::Client,
    url: &str,
    name: &str,
) -> Result<std::path::PathBuf, String> {
    let resp = http
        .get(url)
        .header("User-Agent", "sabaguy-updater")
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("download returned HTTP {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, &bytes).map_err(|e| format!("could not save installer: {e}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_installer_versions() {
        assert_eq!(parse_installer_version("Sabaguy_1.2.0_x64-setup.exe").as_deref(), Some("1.2.0"));
        assert_eq!(parse_installer_version("Sabaguy_2.0.1_x64-setup.exe").as_deref(), Some("2.0.1"));
        assert!(parse_installer_version("README.md").is_none());
        assert!(parse_installer_version("Sabaguy_dev_x64-setup.exe").is_none());
    }

    #[test]
    fn version_comparison() {
        assert!(is_newer("1.1.0", "1.0.0"));
        assert!(is_newer("v1.1.0", "1.0.9"));
        assert!(is_newer("1.2", "1.1.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.1.0"));
        assert!(!is_newer("1.0.0-beta", "1.0.0"));
    }
}
