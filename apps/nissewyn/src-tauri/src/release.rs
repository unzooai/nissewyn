//! Whether a newer Nissewyn has been released.
//!
//! Asks GitHub for the latest release and compares versions. That is all:
//! nothing about the person or their work is sent, and nothing is downloaded
//! or installed. The person gets the installer from the release page.

use std::time::Duration;

use serde::Serialize;

use crate::service::{is_older, parse_version};

const LATEST: &str = "https://api.github.com/repos/unzooai/nissewyn/releases/latest";
const RELEASES: &str = "https://github.com/unzooai/nissewyn/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Serialize)]
pub struct Release {
    current: &'static str,
    /// Without the leading `v`.
    latest: String,
    newer: bool,
}

fn compare(tag: &str) -> Option<Release> {
    parse_version(tag)?;
    let latest = tag.strip_prefix('v').unwrap_or(tag).to_string();
    Some(Release { current: CURRENT, newer: is_older(CURRENT, &latest), latest })
}

#[tauri::command]
pub fn app_version() -> &'static str {
    CURRENT
}

#[tauri::command]
pub async fn release_check() -> Result<Release, String> {
    let ask = async {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .user_agent("Nissewyn")
            .build()?;
        http.get(LATEST).send().await?.error_for_status()?.json::<serde_json::Value>().await
    };
    let release = ask.await.map_err(|e: reqwest::Error| e.without_url().to_string())?;
    release["tag_name"].as_str().and_then(compare).ok_or_else(|| "GitHub named no version".into())
}

/// Open a release's page in the system browser. The address is made here
/// from a checked version, so the page cannot have anything else opened.
#[tauri::command]
pub fn release_open(version: String) -> Result<(), String> {
    let [major, minor, patch] = parse_version(&version).ok_or("not a version")?;
    open::that_detached(format!("{RELEASES}/tag/v{major}.{minor}.{patch}")).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_later_release_is_news() {
        assert!(compare("v999.0.0").unwrap().newer);
        assert_eq!(compare("v999.0.0").unwrap().latest, "999.0.0");
        assert!(!compare(&format!("v{CURRENT}")).unwrap().newer);
        assert!(!compare("v0.0.1").unwrap().newer);
        assert!(compare("nightly").is_none());
    }

    /// Needs the network: `cargo test -- --ignored github`.
    #[tokio::test]
    #[ignore]
    async fn github_names_the_latest_release() {
        let found = release_check().await.unwrap();
        println!("{found:?}");
        assert!(parse_version(&found.latest).is_some());
    }

    #[test]
    fn only_a_version_is_opened() {
        assert!(release_open("1.2.3/../../../evil".into()).is_err());
        assert!(release_open("https://example.com".into()).is_err());
    }
}
