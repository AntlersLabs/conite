//! Automatic service installation through the platform's package manager.
//!
//! On Linux this runs pacman/apt/dnf/zypper under pkexec when a polkit agent is present, and
//! otherwise opens a terminal where sudo (or pkexec) can ask for the administrator password.
//! macOS uses Homebrew; Windows uses winget. The plan is always shown before it runs.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use crate::catalog;
use crate::detect::find_on_path;
use crate::service::ServiceKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallMethod {
    /// Run the command directly and capture its output.
    Direct,
    /// Open a terminal for the administrator password; the app watches for the binary.
    Terminal,
    /// Download an official portable archive and extract it into Conite's managed folder.
    Download,
}

/// A vendor-published archive Conite installs without a package manager.
#[derive(Clone, Debug)]
pub struct DownloadSpec {
    pub url: String,
    pub version: String,
    pub file: String,
}

#[derive(Clone, Debug)]
pub struct InstallPlan {
    /// The tool that performs the install, for display: "pacman", "Homebrew", "winget".
    pub manager: String,
    pub packages: Vec<String>,
    /// The exact argv to spawn.
    pub command: Vec<String>,
    /// What the user sees, e.g. "sudo pacman -S --needed --noconfirm mariadb".
    pub display: String,
    pub method: InstallMethod,
    pub admin: bool,
    pub note: String,
    /// Present when Conite downloads and extracts the service itself.
    pub download: Option<DownloadSpec>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallState {
    Idle,
    Running,
    Done,
    Failed { message: String },
}

impl InstallState {
    pub fn running(&self) -> bool {
        matches!(self, InstallState::Running)
    }

    pub fn done(&self) -> bool {
        matches!(self, InstallState::Done)
    }

    pub fn failed(&self) -> bool {
        matches!(self, InstallState::Failed { .. })
    }
}

#[cfg(target_os = "linux")]
pub fn plan(kind: ServiceKind) -> Result<InstallPlan, String> {
    linux_plan(kind)
}

#[cfg(target_os = "macos")]
pub fn plan(kind: ServiceKind) -> Result<InstallPlan, String> {
    mac_plan(kind)
}

#[cfg(target_os = "windows")]
pub fn plan(kind: ServiceKind) -> Result<InstallPlan, String> {
    windows_plan(kind)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub fn plan(kind: ServiceKind) -> Result<InstallPlan, String> {
    Err(format!(
        "Automatic installation isn't available on this platform. Install {} with your package manager, then point Conite at the binary.",
        kind.name()
    ))
}

// ---------------------------------------------------------------------------
// Linux
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Arch,
    Debian,
    Fedora,
    Suse,
}

#[cfg(target_os = "linux")]
impl Family {
    fn manager(self) -> &'static str {
        match self {
            Family::Arch => "pacman",
            Family::Debian => "apt",
            Family::Fedora => "dnf",
            Family::Suse => "zypper",
        }
    }

    fn binary(self) -> &'static str {
        match self {
            Family::Arch => "pacman",
            Family::Debian => "apt-get",
            Family::Fedora => "dnf",
            Family::Suse => "zypper",
        }
    }

    fn package(self, kind: ServiceKind) -> &'static str {
        match (self, kind) {
            (Family::Arch, ServiceKind::Mysql) => "mariadb",
            (Family::Arch, ServiceKind::Postgres) => "postgresql",
            (Family::Arch, ServiceKind::Redis) => "redis",
            (Family::Arch, ServiceKind::Nginx) => "nginx",
            (Family::Arch, ServiceKind::Apache) => "apache",

            (Family::Debian, ServiceKind::Mysql) => "mariadb-server",
            (Family::Debian, ServiceKind::Postgres) => "postgresql",
            (Family::Debian, ServiceKind::Redis) => "redis-server",
            (Family::Debian, ServiceKind::Nginx) => "nginx",
            (Family::Debian, ServiceKind::Apache) => "apache2",

            (Family::Fedora, ServiceKind::Mysql) => "mariadb-server",
            (Family::Fedora, ServiceKind::Postgres) => "postgresql-server",
            (Family::Fedora, ServiceKind::Redis) => "redis",
            (Family::Fedora, ServiceKind::Nginx) => "nginx",
            (Family::Fedora, ServiceKind::Apache) => "httpd",

            (Family::Suse, ServiceKind::Mysql) => "mariadb",
            (Family::Suse, ServiceKind::Postgres) => "postgresql-server",
            (Family::Suse, ServiceKind::Redis) => "redis",
            (Family::Suse, ServiceKind::Nginx) => "nginx",
            (Family::Suse, ServiceKind::Apache) => "apache2",
        }
    }

    fn command(self, package: &str) -> Vec<String> {
        match self {
            Family::Arch => ["pacman", "-S", "--needed", "--noconfirm", package]
                .map(str::to_owned)
                .to_vec(),
            Family::Debian => [
                "env",
                "DEBIAN_FRONTEND=noninteractive",
                "apt-get",
                "install",
                "-y",
                package,
            ]
            .map(str::to_owned)
            .to_vec(),
            Family::Fedora => ["dnf", "install", "-y", package]
                .map(str::to_owned)
                .to_vec(),
            Family::Suse => ["zypper", "--non-interactive", "install", package]
                .map(str::to_owned)
                .to_vec(),
        }
    }
}

#[cfg(target_os = "linux")]
fn linux_plan(kind: ServiceKind) -> Result<InstallPlan, String> {
    let (id, like) = os_release();
    let family = family_from(&id, &like).ok_or_else(|| {
        format!(
            "Conite doesn't recognise this Linux distribution (ID={id}, ID_LIKE={like}). Use the commands below, then point Conite at the binary."
        )
    })?;

    let manager_bin = find_on_path(family.binary()).ok_or_else(|| {
        format!(
            "{} isn't available, so Conite cannot install {} automatically. Use the commands below.",
            family.binary(),
            kind.name()
        )
    })?;
    let package = family.package(kind).to_owned();
    let manager_args = family.command(&package);
    let manager_display = manager_args.join(" ");

    let pkexec = find_on_path("pkexec");
    let sudo = find_on_path("sudo");
    let agent = polkit_agent_running();

    if let Some(pkexec) = pkexec.as_ref().filter(|_| agent) {
        let mut command = vec![pkexec.to_string_lossy().into_owned()];
        command.extend(manager_args);
        return Ok(InstallPlan {
            manager: family.manager().to_owned(),
            packages: vec![package],
            command,
            display: format!("pkexec {manager_display}"),
            method: InstallMethod::Direct,
            admin: true,
            note: "Your desktop will ask for administrator authentication, then Conite streams the package manager's output here.".to_owned(),
            download: None,
        });
    }

    if let Some(command) =
        terminal_command(kind, &manager_args, sudo.as_deref().or(pkexec.as_deref()))
    {
        let privilege = if sudo.is_some() { "sudo" } else { "pkexec" };
        return Ok(InstallPlan {
            manager: family.manager().to_owned(),
            packages: vec![package],
            command,
            display: format!("{privilege} {manager_display}"),
            method: InstallMethod::Terminal,
            admin: true,
            note: "A terminal opens so you can enter your administrator password. Conite watches for the new binary and updates this window when it appears.".to_owned(),
            download: None,
        });
    }

    // No terminal and no polkit agent: pkexec may still prompt when Conite itself was started
    // from a terminal, so try it rather than refusing.
    if let Some(pkexec) = pkexec {
        let mut command = vec![pkexec.to_string_lossy().into_owned()];
        command.extend(manager_args);
        return Ok(InstallPlan {
            manager: family.manager().to_owned(),
            packages: vec![package],
            command,
            display: format!("pkexec {manager_display}"),
            method: InstallMethod::Direct,
            admin: true,
            note: "pkexec will ask for authentication; if no window appears, run the command below in a terminal.".to_owned(),
            download: None,
        });
    }

    let _ = manager_bin;
    Err(format!(
        "Automatic installation needs pkexec (polkit) or a terminal with sudo, and neither was found. Install {} with the command below.",
        kind.name()
    ))
}

#[cfg(target_os = "linux")]
fn os_release() -> (String, String) {
    let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let mut id = String::new();
    let mut like = String::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("ID=") {
            id = value.trim_matches('"').to_lowercase();
        } else if let Some(value) = line.strip_prefix("ID_LIKE=") {
            like = value.trim_matches('"').to_lowercase();
        }
    }
    (id, like)
}

#[cfg(target_os = "linux")]
fn family_from(id: &str, like: &str) -> Option<Family> {
    let has = |name: &str| {
        id == name
            || id.starts_with(name)
            || like
                .split_whitespace()
                .any(|word| word == name || word.starts_with(name))
    };
    if has("arch") || has("omarchy") || has("manjaro") || has("endeavouros") {
        Some(Family::Arch)
    } else if has("debian") || has("ubuntu") || has("linuxmint") || has("pop") {
        Some(Family::Debian)
    } else if has("fedora") || has("rhel") || has("centos") || has("rocky") || has("almalinux") {
        Some(Family::Fedora)
    } else if has("suse") || has("opensuse") {
        Some(Family::Suse)
    } else {
        None
    }
}

/// Is a polkit authentication agent registered on this desktop? We look for its process name;
/// without one, pkexec has no window to show and a terminal is the reliable route.
#[cfg(target_os = "linux")]
fn polkit_agent_running() -> bool {
    let matches = |name: &str| {
        let name = name.to_lowercase();
        name.contains("polkit")
            && (name.contains("agent")
                || name.contains("authentication")
                || name == "lxpolkit"
                || name == "mate-polkit"
                || name == "xfce-polkit")
    };
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let proc_dir = entry.path();
        // comm is truncated to 15 bytes, so also look at the full executable and argv.
        if let Ok(comm) = std::fs::read_to_string(proc_dir.join("comm"))
            && matches(comm.trim())
        {
            return true;
        }
        if let Ok(exe) = std::fs::read_link(proc_dir.join("exe"))
            && exe
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(matches)
        {
            return true;
        }
        if let Ok(cmdline) = std::fs::read(proc_dir.join("cmdline")) {
            let cmdline = String::from_utf8_lossy(&cmdline);
            if cmdline.split('\0').any(matches) {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn terminal_command(
    kind: ServiceKind,
    manager_args: &[String],
    privilege: Option<&Path>,
) -> Option<Vec<String>> {
    let privilege = privilege?;
    let script = terminal_script(privilege, manager_args);
    let title = format!("Install {} - Conite", kind.name());
    let sh = find_on_path("sh").unwrap_or_else(|| PathBuf::from("/bin/sh"));
    let sh = sh.to_string_lossy().into_owned();

    let launched = |terminal: PathBuf, mut prefix: Vec<String>| {
        prefix.insert(0, terminal.to_string_lossy().into_owned());
        prefix.extend([sh.clone(), "-c".to_owned(), script.clone()]);
        Some(prefix)
    };

    if let Some(terminal) = find_on_path("foot") {
        return launched(terminal, vec!["-T".to_owned(), title]);
    }
    if let Some(terminal) = find_on_path("alacritty") {
        return launched(terminal, vec!["-t".to_owned(), title, "-e".to_owned()]);
    }
    if let Some(terminal) = find_on_path("kitty") {
        return launched(terminal, vec!["--title".to_owned(), title]);
    }
    if let Some(terminal) = find_on_path("ghostty") {
        return launched(terminal, vec![format!("--title={title}"), "-e".to_owned()]);
    }
    if let Some(terminal) = find_on_path("xterm") {
        return launched(terminal, vec!["-T".to_owned(), title, "-e".to_owned()]);
    }
    if let Some(terminal) = find_on_path("konsole") {
        return launched(terminal, vec!["--title".to_owned(), title, "-e".to_owned()]);
    }
    if let Some(terminal) = find_on_path("gnome-terminal") {
        return launched(
            terminal,
            vec![
                "--title".to_owned(),
                title,
                "--wait".to_owned(),
                "--".to_owned(),
            ],
        );
    }
    None
}

#[cfg(target_os = "linux")]
fn terminal_script(privilege: &Path, manager_args: &[String]) -> String {
    let priv_name = privilege.to_string_lossy();
    let args: Vec<String> = manager_args.iter().map(|arg| shell_quote(arg)).collect();
    format!(
        r##"{} {}
status=$?
printf '\nConite: installation finished (exit %s). You can close this window.\n' "$status"
read -r _
exit "$status"
"##,
        shell_quote(&priv_name),
        args.join(" ")
    )
}

#[cfg(target_os = "linux")]
fn shell_quote(value: &str) -> String {
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_/.:=@+".contains(c))
    {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

// ---------------------------------------------------------------------------
// macOS
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
fn mac_plan(kind: ServiceKind) -> Result<InstallPlan, String> {
    let brew = find_brew().ok_or_else(|| {
        "Homebrew isn't installed. Install it from https://brew.sh, then use the commands below.".to_owned()
    })?;
    let package = match kind {
        ServiceKind::Mysql => "mysql",
        ServiceKind::Postgres => "postgresql",
        ServiceKind::Redis => "redis",
        ServiceKind::Nginx => "nginx",
        ServiceKind::Apache => "httpd",
    };
    Ok(InstallPlan {
        manager: "Homebrew".to_owned(),
        packages: vec![package.to_owned()],
        command: vec![
            brew.to_string_lossy().into_owned(),
            "install".to_owned(),
            package.to_owned(),
        ],
        display: format!("brew install {package}"),
        method: InstallMethod::Direct,
        admin: false,
        note: "Homebrew installs into your user prefix; no administrator password is needed."
            .to_owned(),
        download: None,
    })
}

#[cfg(target_os = "macos")]
fn find_brew() -> Option<PathBuf> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
        .or_else(|| find_on_path("brew"))
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn windows_plan(kind: ServiceKind) -> Result<InstallPlan, String> {
    if let Some(release) = catalog::portable(kind) {
        return Ok(InstallPlan {
            manager: "Official build".to_owned(),
            packages: vec![format!("v{}", release.version)],
            command: Vec::new(),
            display: release.url.to_owned(),
            method: InstallMethod::Download,
            admin: false,
            note: format!(
                "Conite downloads {} {} straight from the vendor's official archive, verifies the ZIP and extracts it into its managed folder. No administrator password is needed.",
                kind.name(),
                release.version
            ),
            download: Some(DownloadSpec {
                url: release.url.to_owned(),
                version: release.version.to_owned(),
                file: release.file.to_owned(),
            }),
        });
    }

    let winget = find_on_path("winget").ok_or_else(|| {
        "winget isn't available. Install App Installer from the Microsoft Store, then retry."
            .to_owned()
    })?;
    let id = match kind {
        ServiceKind::Mysql => "MariaDB.Server",
        ServiceKind::Postgres => "PostgreSQL.PostgreSQL.17",
        ServiceKind::Redis => "Redis.Redis",
        ServiceKind::Nginx => "nginxinc.nginx",
        ServiceKind::Apache => "ApacheLounge.httpd",
    };
    let mut command = vec![winget.to_string_lossy().into_owned()];
    command.extend(
        [
            "install",
            "--id",
            id,
            "-e",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ]
        .map(str::to_owned)
        .to_vec(),
    );
    Ok(InstallPlan {
        manager: "winget".to_owned(),
        packages: vec![id.to_owned()],
        display: format!(
            "winget install --id {id} -e --accept-package-agreements --accept-source-agreements"
        ),
        command,
        method: InstallMethod::Direct,
        admin: false,
        note: "Windows may ask for administrator approval while the package installs.".to_owned(),
        download: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn recognises_linux_families() {
        assert_eq!(family_from("omarchy", "arch"), Some(Family::Arch));
        assert_eq!(family_from("manjaro", ""), Some(Family::Arch));
        assert_eq!(family_from("ubuntu", "debian"), Some(Family::Debian));
        assert_eq!(family_from("debian", ""), Some(Family::Debian));
        assert_eq!(family_from("fedora", ""), Some(Family::Fedora));
        assert_eq!(
            family_from("rocky", "rhel centos fedora"),
            Some(Family::Fedora)
        );
        assert_eq!(
            family_from("opensuse-tumbleweed", "opensuse suse"),
            Some(Family::Suse)
        );
        assert_eq!(family_from("gentoo", ""), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn package_names_match_each_family() {
        assert_eq!(Family::Arch.package(ServiceKind::Mysql), "mariadb");
        assert_eq!(Family::Debian.package(ServiceKind::Mysql), "mariadb-server");
        assert_eq!(Family::Fedora.package(ServiceKind::Mysql), "mariadb-server");
        assert_eq!(Family::Suse.package(ServiceKind::Mysql), "mariadb");
        assert_eq!(Family::Debian.package(ServiceKind::Postgres), "postgresql");
        assert_eq!(Family::Arch.package(ServiceKind::Apache), "apache");
        assert_eq!(Family::Debian.package(ServiceKind::Apache), "apache2");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn every_windows_service_downloads_an_official_build() {
        for kind in ServiceKind::ALL {
            let plan = plan(kind).expect("a Windows install plan");
            assert_eq!(plan.method, InstallMethod::Download);
            assert!(!plan.admin, "a portable archive needs no elevation");
            let download = plan.download.expect("a download");
            assert!(download.url.starts_with("https://"));
            assert!(download.url.ends_with(&download.file));
            assert!(!download.version.is_empty());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_live_plan_is_actionable() {
        // On a supported desktop a plan is available; on a bare CI image it may not be.
        if let Ok(plan) = plan(ServiceKind::Mysql) {
            assert!(!plan.packages.is_empty());
            assert!(!plan.command.is_empty());
            assert!(
                plan.display.contains(&plan.packages[0]),
                "display names the package: {}",
                plan.display
            );
            if plan.method == InstallMethod::Terminal {
                assert!(
                    plan.command
                        .iter()
                        .any(|arg| arg == "sh" || arg.ends_with("/sh"))
                );
                assert!(
                    plan.command
                        .iter()
                        .any(|arg| arg.contains(" -c") || arg == "-c")
                );
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn quotes_a_terminal_command_safely() {
        assert_eq!(shell_quote("mariadb"), "mariadb");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
