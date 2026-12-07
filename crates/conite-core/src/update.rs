//! GitHub Releases update checks and in-place updates.
//!
//! The repository is stamped into the binary by CI (CONITE_GITHUB_REPO) so a distributed build
//! knows where its releases live. Local development builds without it simply skip the check.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use semver::Version;
use serde::Deserialize;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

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

/// How this copy of Conite can replace itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallKind {
    /// The AppImage is one file, so it can be swapped atomically while running.
    AppImage,
    /// A plain Linux executable, updated from the release's tar.gz.
    LinuxBinary,
    /// The per-user Inno Setup installer handles the upgrade.
    WindowsInstaller,
    /// A portable Windows exe; a helper waits for exit, swaps it, and relaunches.
    WindowsPortable,
    /// A macOS bundle. Releases don't publish one yet.
    MacApp,
    /// No safe in-place path; the release page is the answer.
    Manual,
}

/// What happened after an update was applied. The app decides whether to quit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallOutcome {
    /// The program on disk was replaced. Start this path, then quit so it becomes the app.
    Relaunch(PathBuf),
    /// A helper process takes over once this process exits and restarts Conite.
    Handoff,
    /// Conite can't replace this installation; open the release page instead.
    Manual(String),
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

fn tls() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        // Trust what the operating system trusts. The bundled Mozilla roots alone reject
        // valid chains from corporate proxies and antivirus HTTPS inspection.
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

fn checking_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .tls_config(tls())
        .build()
        .into()
}

/// Downloads can take minutes; only the connection and each read are bounded.
fn download_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        // Large service archives are hundreds of megabytes; bound each read, not the total.
        .timeout_per_read(Some(Duration::from_secs(30)))
        .tls_config(tls())
        .build()
        .into()
}

/// Ask GitHub for the newest published release. Ok(None) means this build is current (or the
/// repository has no releases yet); Err is reserved for a network/API failure the UI can show.
pub fn check(current: &str) -> Result<Option<UpdateInfo>, String> {
    let repo = repo()
        .ok_or_else(|| "This build wasn't configured with a GitHub repository.".to_owned())?;
    check_repo(&repo, current)
}

fn check_repo(repo: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    // GitHub Enterprise and local integration tests can point the check at another API root.
    let api = std::env::var("CONITE_GITHUB_API")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://api.github.com".to_owned());
    let url = format!("{api}/repos/{repo}/releases/latest");
    let response = checking_agent()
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
            "The server's rate limit was reached. Try again later.".to_owned()
        }
        ureq::Error::StatusCode(code) => format!("The server returned HTTP {code}."),
        ureq::Error::Timeout(_) => "The server didn't answer in time.".to_owned(),
        other => {
            let text = other.to_string();
            if text.contains("certificate") || text.contains("user-specified roots") {
                "The server's TLS certificate couldn't be verified. A proxy, antivirus or corporate network may be intercepting HTTPS.".to_owned()
            } else {
                format!("Couldn't reach the server: {text}")
            }
        }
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

/// How this build was installed, which decides the asset it can actually apply.
pub fn install_kind() -> InstallKind {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("APPIMAGE").is_some_and(|value| !value.is_empty()) {
            InstallKind::AppImage
        } else {
            InstallKind::LinuxBinary
        }
    }
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().unwrap_or_default();
        let installed = exe
            .parent()
            .map(|dir| dir.join("unins000.exe").is_file())
            .unwrap_or(false);
        // Inno leaves its uninstaller beside the exe it installed.
        if installed {
            InstallKind::WindowsInstaller
        } else {
            InstallKind::WindowsPortable
        }
    }
    #[cfg(target_os = "macos")]
    {
        InstallKind::MacApp
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        InstallKind::Manual
    }
}

fn os_tag() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

fn arch_tag() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else {
        ""
    }
}

/// Lower wins. Each installation kind only accepts an asset it can actually apply.
fn preference(name: &str, kind: InstallKind) -> Option<u8> {
    let name = name.to_lowercase();
    match kind {
        InstallKind::AppImage => name.ends_with(".appimage").then_some(0),
        InstallKind::LinuxBinary => {
            (name.ends_with(".tar.gz") || name.ends_with(".tgz")).then_some(0)
        }
        InstallKind::WindowsInstaller => {
            (name.contains("setup") && name.ends_with(".exe")).then_some(0)
        }
        InstallKind::WindowsPortable => {
            (name.ends_with(".exe") && !name.contains("setup")).then_some(0)
        }
        InstallKind::MacApp => name.ends_with(".dmg").then_some(0),
        InstallKind::Manual => None,
    }
}

fn choose_asset(assets: &[Asset]) -> Option<Asset> {
    choose_asset_for(assets, install_kind(), os_tag(), arch_tag())
}

fn choose_asset_for(assets: &[Asset], kind: InstallKind, os: &str, arch: &str) -> Option<Asset> {
    let mut platform: Vec<&Asset> = assets
        .iter()
        .filter(|asset| {
            let name = asset.name.to_lowercase();
            name.contains(os) && preference(&name, kind).is_some()
        })
        .collect();
    platform.sort_by_key(|asset| preference(&asset.name, kind).unwrap_or(u8::MAX));
    if arch.is_empty() {
        return platform.first().map(|asset| (*asset).clone());
    }
    platform
        .iter()
        .find(|asset| {
            let name = asset.name.to_lowercase();
            name.contains(arch)
                || (arch == "x86_64" && (name.contains("x64") || name.contains("amd64")))
        })
        .map(|asset| (*asset).clone())
}

/// Download a release asset, reporting bytes written and the server's total when it sends one.
pub(crate) fn download(
    url: &str,
    dest: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let mut response = download_agent()
        .get(url)
        .header("User-Agent", "conite-updater")
        .header("Accept", "application/octet-stream")
        .call()
        .map_err(describe)?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let mut reader = response.body_mut().as_reader();
    let mut file = fs::File::create(dest)
        .map_err(|error| format!("Couldn't create {}: {error}", dest.display()))?;
    let mut buffer = [0u8; 64 * 1024];
    let mut written = 0u64;
    let mut reported = 0u64;
    progress(0, total);
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|error| format!("The update download stopped: {error}"))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|error| format!("Couldn't write the update: {error}"))?;
        written += read as u64;
        if written - reported >= 256 * 1024 {
            reported = written;
            progress(written, total);
        }
    }
    file.flush()
        .map_err(|error| format!("Couldn't finish writing the update: {error}"))?;
    if let Some(total) = total
        && written != total
    {
        let _ = fs::remove_file(dest);
        return Err(format!(
            "The update download was incomplete ({written} of {total} bytes)."
        ));
    }
    progress(written, total);
    Ok(())
}

/// Check, download and apply an update. Network failures are `Err`; an installation Conite
/// cannot safely replace is `Ok(InstallOutcome::Manual)` so the UI can offer the release page.
pub fn install(
    info: &UpdateInfo,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<InstallOutcome, String> {
    if info.asset.is_none() {
        return Ok(InstallOutcome::Manual(
            "This release has no package Conite can install automatically. Open the release page to update.".to_owned(),
        ));
    }
    match install_kind() {
        #[cfg(target_os = "linux")]
        InstallKind::AppImage => install_appimage(info, progress),
        #[cfg(target_os = "linux")]
        InstallKind::LinuxBinary => install_linux_archive(info, progress),
        #[cfg(windows)]
        InstallKind::WindowsInstaller => handoff_windows_installer(info, progress),
        #[cfg(windows)]
        InstallKind::WindowsPortable => handoff_windows_portable(info, progress),
        #[cfg(target_os = "macos")]
        InstallKind::MacApp => Ok(InstallOutcome::Manual(
            "Automatic updates aren't available for this macOS build yet. Open the release page to download it.".to_owned(),
        )),
        _ => Ok(InstallOutcome::Manual(
            "Automatic updates aren't available for this installation. Open the release page to update.".to_owned(),
        )),
    }
}

#[cfg(target_os = "linux")]
fn install_appimage(
    info: &UpdateInfo,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<InstallOutcome, String> {
    let raw = std::env::var_os("APPIMAGE")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Conite isn't running from an AppImage.".to_owned())?;
    let raw = PathBuf::from(raw);
    replace_appimage(&raw, info, progress)
}

#[cfg(target_os = "linux")]
fn replace_appimage(
    raw: &Path,
    info: &UpdateInfo,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<InstallOutcome, String> {
    use std::os::unix::fs::PermissionsExt as _;

    let target = fs::canonicalize(raw).unwrap_or_else(|_| raw.to_path_buf());
    if !target.is_file() {
        return Err(format!(
            "The running AppImage ({}) no longer exists.",
            target.display()
        ));
    }
    let parent = target
        .parent()
        .ok_or_else(|| "The AppImage has no folder to write to.".to_owned())?;
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("conite.AppImage");

    let temp = std::env::temp_dir().join(format!("conite-{}-download.AppImage", info.version));
    download(&info.download_url, &temp, progress)?;

    let staged = parent.join(format!(".{name}.{}.new", info.version));
    let staged_result = fs::copy(&temp, &staged)
        .and_then(|_| fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)));
    let _ = fs::remove_file(&temp);
    if let Err(error) = staged_result {
        let _ = fs::remove_file(&staged);
        return Ok(InstallOutcome::Manual(format!(
            "Conite can't replace the AppImage in {} ({error}). Download the new AppImage from the release page.",
            parent.display()
        )));
    }
    if let Err(error) = fs::rename(&staged, &target) {
        let _ = fs::remove_file(&staged);
        return Err(format!(
            "Couldn't replace {}: {error}. Download the new AppImage from the release page.",
            target.display()
        ));
    }
    Ok(InstallOutcome::Relaunch(target))
}

#[cfg(target_os = "linux")]
fn install_linux_archive(
    info: &UpdateInfo,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<InstallOutcome, String> {
    let current = std::env::current_exe()
        .map_err(|error| format!("Couldn't find the running executable: {error}"))?;
    install_linux_archive_at(&current, info, progress)
}

#[cfg(target_os = "linux")]
fn install_linux_archive_at(
    current: &Path,
    info: &UpdateInfo,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<InstallOutcome, String> {
    use std::os::unix::fs::PermissionsExt as _;

    let archive = std::env::temp_dir().join(format!("conite-{}.tar.gz", info.version));
    download(&info.download_url, &archive, progress)?;
    let scratch = std::env::temp_dir().join(format!(
        "conite-update-{}-{}",
        info.version,
        std::process::id()
    ));
    let extracted = match extract_conite(&archive, &scratch) {
        Ok(path) => path,
        Err(error) => {
            let _ = fs::remove_file(&archive);
            let _ = fs::remove_dir_all(&scratch);
            return Err(error);
        }
    };

    let target = fs::canonicalize(current).unwrap_or_else(|_| current.to_path_buf());
    let parent = target
        .parent()
        .ok_or_else(|| "The executable has no folder to write to.".to_owned())?;
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("conite");
    let staged = parent.join(format!(".{name}.{}.new", info.version));
    let staged_result = fs::copy(&extracted, &staged)
        .and_then(|_| fs::set_permissions(&staged, fs::Permissions::from_mode(0o755)));
    let _ = fs::remove_file(&archive);
    let _ = fs::remove_dir_all(&scratch);
    if let Err(error) = staged_result {
        let _ = fs::remove_file(&staged);
        return Ok(InstallOutcome::Manual(format!(
            "Conite can't replace itself in {} ({error}). If your package manager installed it, update through the package manager; otherwise download the release.",
            parent.display()
        )));
    }
    if let Err(error) = fs::rename(&staged, &target) {
        let _ = fs::remove_file(&staged);
        return Err(format!("Couldn't replace {}: {error}", target.display()));
    }
    Ok(InstallOutcome::Relaunch(target))
}

/// Pull just the conite binary out of the release archive.
#[cfg(target_os = "linux")]
fn extract_conite(archive: &Path, scratch: &Path) -> Result<PathBuf, String> {
    let file = fs::File::open(archive)
        .map_err(|error| format!("Couldn't open the update archive: {error}"))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    fs::create_dir_all(scratch).map_err(|error| format!("Couldn't unpack the update: {error}"))?;
    let entries = archive
        .entries()
        .map_err(|error| format!("The update archive couldn't be read: {error}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|error| format!("The update archive is damaged: {error}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry
            .path()
            .map_err(|error| format!("The update archive has a bad path: {error}"))?;
        if path.file_name().and_then(|name| name.to_str()) != Some("conite") {
            continue;
        }
        let destination = scratch.join("conite");
        let mut output = fs::File::create(&destination)
            .map_err(|error| format!("Couldn't unpack the new binary: {error}"))?;
        std::io::copy(&mut entry, &mut output)
            .map_err(|error| format!("Couldn't unpack the new binary: {error}"))?;
        return Ok(destination);
    }
    Err("The update archive didn't contain the conite binary.".to_owned())
}

#[cfg(windows)]
fn handoff_windows_installer(
    info: &UpdateInfo,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<InstallOutcome, String> {
    let setup = std::env::temp_dir().join(format!(
        "conite-{}-setup-{}.exe",
        info.version,
        std::process::id()
    ));
    download(&info.download_url, &setup, progress)?;
    let script = r#"$ErrorActionPreference = 'Stop'
$pidToWait = __PID__
while (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 400 }
Start-Process -FilePath __SETUP__ -ArgumentList '/SILENT','/SUPPRESSMSGBOXES','/NORESTART','/CLOSEAPPLICATIONS' -Wait
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{A591070A-560C-4CBF-84DE-18525FBA11EF}_is1'
$location = (Get-ItemProperty -Path $key -ErrorAction SilentlyContinue).InstallLocation
if (-not $location) { $location = Join-Path $env:LOCALAPPDATA 'Programs\Conite' }
$exe = Join-Path $location 'conite.exe'
if (Test-Path -LiteralPath $exe) { Start-Process -FilePath $exe }
Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue
"#
    .replace("__PID__", &std::process::id().to_string())
    .replace("__SETUP__", &ps_quote(&setup));
    let helper = write_windows_helper("installer", &script)?;
    spawn_windows_helper(&helper)?;
    Ok(InstallOutcome::Handoff)
}

#[cfg(windows)]
fn handoff_windows_portable(
    info: &UpdateInfo,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<InstallOutcome, String> {
    let current = std::env::current_exe()
        .map_err(|error| format!("Couldn't find the running executable: {error}"))?;
    let target = crate::paths::simplify_path(fs::canonicalize(&current).unwrap_or(current));
    let staged = std::env::temp_dir().join(format!(
        "conite-{}-{}.new.exe",
        info.version,
        std::process::id()
    ));
    download(&info.download_url, &staged, progress)?;
    let script = r#"$ErrorActionPreference = 'Stop'
$pidToWait = __PID__
while (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 400 }
$moved = $false
for ($i = 0; $i -lt 20; $i++) {
  try { Move-Item -LiteralPath __STAGED__ -Destination __TARGET__ -Force; $moved = $true; break } catch { Start-Sleep -Milliseconds 500 }
}
if ($moved) { Start-Process -FilePath __TARGET__ } else { Start-Process -FilePath __STAGED__ }
Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue
"#
    .replace("__PID__", &std::process::id().to_string())
    .replace("__STAGED__", &ps_quote(&staged))
    .replace("__TARGET__", &ps_quote(&target));
    let helper = write_windows_helper("portable", &script)?;
    spawn_windows_helper(&helper)?;
    Ok(InstallOutcome::Handoff)
}

#[cfg(windows)]
fn ps_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "''"))
}

#[cfg(windows)]
fn write_windows_helper(name: &str, script: &str) -> Result<PathBuf, String> {
    let path =
        std::env::temp_dir().join(format!("conite-update-{}-{name}.ps1", std::process::id()));
    fs::write(&path, script)
        .map_err(|error| format!("Couldn't prepare the update helper: {error}"))?;
    Ok(path)
}

#[cfg(windows)]
fn spawn_windows_helper(script: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt as _;
    use std::process::{Command, Stdio};

    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Couldn't start the update helper: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "tag_name": "v0.2.0",
        "name": "Conite 0.2.0",
        "html_url": "https://github.com/acme/conite/releases/tag/v0.2.0",
        "body": "Faster service startup. Fixes the updater.",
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
    fn each_installation_gets_the_asset_it_can_apply() {
        let release: Release = serde_json::from_str(SAMPLE).expect("release");
        let appimage = choose_asset_for(&release.assets, InstallKind::AppImage, "linux", "x86_64")
            .expect("AppImage asset");
        assert_eq!(appimage.name, "conite-0.2.0-linux-x86_64.AppImage");

        let archive =
            choose_asset_for(&release.assets, InstallKind::LinuxBinary, "linux", "x86_64")
                .expect("tar.gz asset");
        assert_eq!(archive.name, "conite-0.2.0-linux-x86_64.tar.gz");

        let setup = choose_asset_for(
            &release.assets,
            InstallKind::WindowsInstaller,
            "windows",
            "x86_64",
        )
        .expect("installer asset");
        assert_eq!(setup.name, "conite-0.2.0-windows-x86_64-setup.exe");

        let portable = choose_asset_for(
            &release.assets,
            InstallKind::WindowsPortable,
            "windows",
            "x86_64",
        )
        .expect("portable asset");
        assert_eq!(portable.name, "conite-0.2.0-windows-x86_64.exe");

        let dmg = choose_asset_for(&release.assets, InstallKind::MacApp, "macos", "aarch64")
            .expect("dmg asset");
        assert_eq!(dmg.name, "conite-0.2.0-macos-aarch64.dmg");
    }

    #[test]
    fn an_installer_never_picks_a_portable_exe_by_mistake() {
        let release: Release = serde_json::from_str(SAMPLE).expect("release");
        let only_portable: Vec<Asset> = release
            .assets
            .into_iter()
            .filter(|asset| !asset.name.contains("setup"))
            .collect();
        assert!(
            choose_asset_for(
                &only_portable,
                InstallKind::WindowsInstaller,
                "windows",
                "x86_64"
            )
            .is_none()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn extracts_the_binary_from_a_release_archive() {
        use std::io::Write as _;

        let root = std::env::temp_dir().join(format!("conite-extract-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("test dir");
        let archive_path = root.join("release.tar.gz");
        let archive = fs::File::create(&archive_path).expect("archive");
        let encoder = flate2::write::GzEncoder::new(archive, flate2::Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(11);
        header.set_mode(0o755);
        header.set_cksum();
        builder
            .append_data(
                &mut header,
                "conite-0.2.0-linux-x86_64/conite",
                &b"fake-binary"[..],
            )
            .expect("append");
        builder
            .into_inner()
            .expect("finish tar")
            .finish()
            .expect("finish gzip")
            .flush()
            .expect("flush");

        let scratch = root.join("scratch");
        let extracted = extract_conite(&archive_path, &scratch).expect("extract");
        assert_eq!(fs::read(&extracted).expect("read"), b"fake-binary");
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(target_os = "linux")]
    fn serve(body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read as _, Write as _};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request);
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).expect("header");
            stream.write_all(&body).expect("body");
        });
        (format!("http://{address}/asset"), handle)
    }

    #[cfg(target_os = "linux")]
    fn test_info(version: &str, url: String) -> UpdateInfo {
        UpdateInfo {
            version: version.to_owned(),
            tag: format!("v{version}"),
            title: String::new(),
            notes: String::new(),
            page_url: "https://example.test/releases".to_owned(),
            download_url: url,
            asset: Some("test-asset".to_owned()),
            published_at: None,
        }
    }

    #[cfg(target_os = "linux")]
    fn tar_gz(name: &str, body: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        {
            let mut builder = tar::Builder::new(&mut encoder);
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, name, body)
                .expect("append");
            builder.finish().expect("finish tar");
        }
        encoder.finish().expect("finish gzip")
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_appimage_update_replaces_the_running_file() {
        use std::os::unix::fs::PermissionsExt as _;

        let root =
            std::env::temp_dir().join(format!("conite-appimage-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("test dir");
        let target = root.join("Conite.AppImage");
        fs::write(&target, b"old-appimage").expect("old appimage");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).expect("chmod");

        let version = format!("9.9.9-appimage-{}", std::process::id());
        let (url, server) = serve(b"new-appimage".to_vec());
        let info = test_info(&version, url);
        let outcome = replace_appimage(&target, &info, &mut |_, _| {}).expect("install");
        server.join().expect("server");

        assert_eq!(outcome, InstallOutcome::Relaunch(target.clone()));
        assert_eq!(fs::read(&target).expect("new appimage"), b"new-appimage");
        let mode = fs::metadata(&target).expect("mode").permissions().mode();
        assert_ne!(mode & 0o111, 0, "the AppImage stays executable");
        let leftovers: Vec<_> = fs::read_dir(&root)
            .expect("list")
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(
            leftovers.len(),
            1,
            "no staging file is left behind: {leftovers:?}"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_tar_update_replaces_the_running_binary() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = std::env::temp_dir().join(format!("conite-tar-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("test dir");
        let current = root.join("conite");
        fs::write(&current, b"old-binary").expect("old binary");
        fs::set_permissions(&current, fs::Permissions::from_mode(0o755)).expect("chmod");

        let version = format!("9.9.9-tar-{}", std::process::id());
        let archive = tar_gz("conite-9.9.9-linux-x86_64/conite", b"new-linux-binary");
        let (url, server) = serve(archive);
        let info = test_info(&version, url);
        let outcome = install_linux_archive_at(&current, &info, &mut |_, _| {}).expect("install");
        server.join().expect("server");

        assert_eq!(outcome, InstallOutcome::Relaunch(current.clone()));
        assert_eq!(fs::read(&current).expect("new binary"), b"new-linux-binary");
        let mode = fs::metadata(&current).expect("mode").permissions().mode();
        assert_ne!(mode & 0o111, 0, "the binary stays executable");
        let _ = fs::remove_dir_all(root);
    }
}
