//! GitHub Releases update checks.
//!
//! The repository is stamped into the binary by CI (CONITE_GITHUB_REPO) so a distributed build
//! knows where its releases live. Local development builds without it simply skip the check.

use std::time::Duration;

use semver::Version;
use serde::Deserialize;
use ureq::tls::{TlsConfig, TlsProvider};

/// The project's release repository. CI stamps a fork's own repository into the build;
/// a local build falls back here unless CONITE_GITHUB_REPO overrides it at run time.
const DEFAULT_REPO: &str = "AntlersLabs/conite";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag: String,
    pub title: String,
    pub notes: String,
    pub page_url: String,
    pub download_url: String,
    pub asset: Option<String>,
    pub published_at: Option<String>,
}

/// The GitHub repository to ask. Released binaries carry it from the CI build; a local run can
/// set CONITE_GITHUB_REPO in its environment instead of rebuilding.
pub fn repo() -> Option<String> {
    let valid = |repo: &str| repo.split('/').count() == 2 && !repo.trim().is_empty();
    std::env::var("CONITE_GITHUB_REPO")
        .ok()
        .map(|repo| repo.trim().to_owned())
        .filter(|repo| valid(repo))
        .or_else(|| {
            option_env!("CONITE_GITHUB_REPO")
                .map(str::trim)
                .filter(|repo| valid(repo))
                .map(str::to_owned)
        })
        .or_else(|| Some(DEFAULT_REPO.to_owned()))
}

pub fn configured() -> bool {
    repo().is_some()
}

/// Ask GitHub for the newest published release. Ok(None) means this build is current (or the
/// repository has no releases yet); Err is reserved for a network/API failure the UI can show.
pub fn check(current: &str) -> Result<Option<UpdateInfo>, String> {
    let repo = repo()
        .ok_or_else(|| "This build wasn't configured with a GitHub repository.".to_owned())?;
    check_repo(&repo, current)
}

fn check_repo(repo: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .tls_config(tls)
        .build()
        .into();
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let response = agent
        .get(&url)
        .header("User-Agent", &format!("conite/{current}"))
        .header("Accept", "application/vnd.github+json")
        .call();
    let mut response = match response {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(error) => return Err(describe(error)),
    };
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| format!("GitHub's reply couldn't be read: {error}"))?;
    parse_release(&body, current)
}

fn describe(error: ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(403) | ureq::Error::StatusCode(429) => {
            "GitHub's API rate limit was reached. Try again later.".to_owned()
        }
        ureq::Error::StatusCode(code) => format!("GitHub returned HTTP {code}."),
        ureq::Error::Timeout(_) => "GitHub didn't answer in time.".to_owned(),
        other => format!("Couldn't reach GitHub: {other}"),
    }
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

fn parse_release(body: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    let release: Release = serde_json::from_str(body)
        .map_err(|error| format!("GitHub's release JSON was unexpected: {error}"))?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let tag = release.tag_name.trim_start_matches('v');
    let latest = Version::parse(tag).map_err(|_| {
        format!(
            "The latest release tag ({}) isn't a version.",
            release.tag_name
        )
    })?;
    let current = Version::parse(current)
        .map_err(|_| format!("This build's version ({current}) isn't a version."))?;
    if latest <= current {
        return Ok(None);
    }

    let asset = choose_asset(&release.assets);
    let download_url = asset
        .as_ref()
        .map(|asset| asset.browser_download_url.clone())
        .unwrap_or_else(|| release.html_url.clone());
    let notes = release.body.unwrap_or_default();
    let notes = notes.chars().take(2000).collect();
    let title = release.name.unwrap_or_else(|| format!("Conite {latest}"));
    Ok(Some(UpdateInfo {
        version: latest.to_string(),
        tag: release.tag_name,
        title,
        notes,
        page_url: release.html_url,
        download_url,
        asset: asset.map(|asset| asset.name),
        published_at: release.published_at,
    }))
}

/// Lower wins. Installers and native bundles come before portable archives.
fn preference(name: &str) -> u8 {
    let name = name.to_lowercase();
    if cfg!(windows) {
        if name.ends_with("-setup.exe") || (name.contains("setup") && name.ends_with(".exe")) {
            0
        } else if name.ends_with(".msi") {
            1
        } else if name.ends_with(".exe") {
            2
        } else if name.ends_with(".zip") {
            3
        } else {
            9
        }
    } else if cfg!(target_os = "macos") {
        if name.ends_with(".dmg") {
            0
        } else if name.ends_with(".tar.gz") {
            1
        } else {
            9
        }
    } else if name.ends_with(".appimage") {
        0
    } else if name.ends_with(".tar.gz") {
        1
    } else {
        9
    }
}

fn choose_asset(assets: &[Asset]) -> Option<Asset> {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else {
        ""
    };
    let downloadable = |name: &str| {
        [
            ".tar.gz",
            ".tgz",
            ".zip",
            ".appimage",
            ".dmg",
            ".exe",
            ".msi",
        ]
        .iter()
        .any(|extension| name.ends_with(extension))
    };
    let mut platform: Vec<&Asset> = assets
        .iter()
        .filter(|asset| {
            let name = asset.name.to_lowercase();
            name.contains(os) && downloadable(&name)
        })
        .collect();
    platform.sort_by_key(|asset| preference(&asset.name));
    let exact = platform.iter().find(|asset| {
        if arch.is_empty() {
            return true;
        }
        let name = asset.name.to_lowercase();
        name.contains(arch)
            || (arch == "x86_64" && (name.contains("x64") || name.contains("amd64")))
    });
    if arch.is_empty() {
        platform.first().map(|asset| (*asset).clone())
    } else {
        exact.map(|asset| (*asset).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "tag_name": "v0.2.0",
        "name": "Conite 0.2.0",
        "html_url": "https://github.com/acme/conite/releases/tag/v0.2.0",
        "body": "Faster service startup.\n\nFixes the updater.",
        "published_at": "2026-12-07T10:00:00Z",
        "draft": false,
        "prerelease": false,
        "assets": [
            {"name":"conite-0.2.0-linux-x86_64.tar.gz","browser_download_url":"https://example.test/linux.tar.gz"},
            {"name":"conite-0.2.0-linux-x86_64.AppImage","browser_download_url":"https://example.test/linux.AppImage"},
            {"name":"conite-0.2.0-windows-x86_64.exe","browser_download_url":"https://example.test/windows.exe"},
            {"name":"conite-0.2.0-windows-x86_64-setup.exe","browser_download_url":"https://example.test/windows-setup.exe"},
            {"name":"conite-0.2.0-macos-aarch64.dmg","browser_download_url":"https://example.test/macos.dmg"}
        ]
    }"#;

    #[test]
    fn a_newer_release_is_an_update() {
        let info = parse_release(SAMPLE, "0.1.0")
            .expect("parse")
            .expect("newer");
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.title, "Conite 0.2.0");
        assert_eq!(
            info.page_url,
            "https://github.com/acme/conite/releases/tag/v0.2.0"
        );
        assert!(info.download_url.starts_with("https://example.test/"));
        assert!(info.notes.contains("Faster service startup"));
    }

    #[test]
    fn the_same_or_older_release_is_not_an_update() {
        assert!(parse_release(SAMPLE, "0.2.0").expect("parse").is_none());
        assert!(parse_release(SAMPLE, "0.3.0").expect("parse").is_none());
    }

    #[test]
    fn a_bad_tag_is_an_error() {
        let body = SAMPLE.replace("v0.2.0", "nightly");
        assert!(parse_release(&body, "0.1.0").is_err());
    }

    #[test]
    #[ignore = "network: checks the live GitHub API"]
    fn a_live_github_check_parses_a_real_release() {
        let info = check_repo("BurntSushi/ripgrep", "0.1.0").expect("live check");
        assert!(
            info.is_some(),
            "a repository with releases returns an update"
        );
    }

    #[test]
    fn the_current_platform_gets_its_asset() {
        let release: Release = serde_json::from_str(SAMPLE).expect("release");
        let asset = choose_asset(&release.assets).expect("asset");
        let name = asset.name.to_lowercase();
        if cfg!(windows) {
            assert!(name.contains("windows"));
            assert!(
                name.contains("setup"),
                "the installer wins on Windows: {name}"
            );
        } else if cfg!(target_os = "macos") {
            assert!(name.contains("macos"));
            assert!(name.ends_with(".dmg"), "the dmg wins on macOS: {name}");
        } else {
            assert!(name.contains("linux"));
            assert!(
                name.ends_with(".appimage"),
                "the AppImage wins on Linux: {name}"
            );
        }
    }
}
