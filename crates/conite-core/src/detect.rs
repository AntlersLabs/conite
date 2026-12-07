//! Finding executables: an explicit path, Conite's managed folder, then the system PATH.

use std::path::{Path, PathBuf};

use crate::config::ServiceSettings;
use crate::paths::Paths;
use crate::service::ServiceKind;

fn candidate_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let phar = dir.join(format!("{name}.phar"));
    if phar.is_file() {
        return Some(phar);
    }
    #[cfg(windows)]
    {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_owned());
        for ext in pathext.split(';').filter(|ext| !ext.is_empty()) {
            let path = dir.join(format!("{name}{}", ext.to_lowercase()));
            if path.is_file() {
                return Some(path);
            }
            let path = dir.join(format!("{name}{ext}"));
            if path.is_file() {
                return Some(path);
            }
        }
        let bat = dir.join(format!("{name}.bat"));
        if bat.is_file() {
            return Some(bat);
        }
    }
    None
}

/// Self-contained Composer phars already on this machine, in preference order: PATH entries,
/// Composer-Setup, Herd, Laragon, Scoop or a manual install. Downloading is the fallback.
pub fn find_composer_phars() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    // Scan every PATH entry. Stopping at the first `composer` would let a Unix launcher in
    // Git Bash shadow a real Composer later in PATH.
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    dirs.extend(common_bin_dirs().iter().map(PathBuf::from));
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("WinGet")
                .join("Links"),
        );
    }
    for dir in dirs {
        // A Windows launcher is usually composer.bat next to composer.phar.
        candidates.push(dir.join("composer.phar"));
        if let Some(found) = candidate_file(&dir, "composer") {
            candidates.push(found);
        }
    }

    if let Some(home) = dirs::home_dir() {
        for relative in [
            ".config/herd/bin/composer.phar",
            ".config/herd/bin/composer",
            "Herd/bin/composer.phar",
            "composer.phar",
            "scoop/apps/composer/current/composer.phar",
            "scoop/shims/composer.phar",
        ] {
            candidates.push(home.join(relative));
        }
    }

    if let Some(composer_home) = std::env::var_os("COMPOSER_HOME") {
        candidates.push(PathBuf::from(composer_home).join("vendor/bin/composer.phar"));
    }

    #[cfg(windows)]
    {
        for env in ["ProgramData", "LOCALAPPDATA", "APPDATA"] {
            if let Some(root) = std::env::var_os(env) {
                let root = PathBuf::from(root);
                candidates.push(root.join("ComposerSetup/bin/composer.phar"));
                candidates.push(root.join("Composer/vendor/bin/composer.phar"));
                candidates.push(root.join("Herd/bin/composer.phar"));
            }
        }
        candidates.push(PathBuf::from(r"C:\laragon\bin\composer\composer.phar"));
        candidates.push(PathBuf::from(r"C:\tools\composer\composer.phar"));
    }

    let mut found = Vec::new();
    for candidate in candidates {
        if is_composer_phar(&candidate) && !found.contains(&candidate) {
            found.push(candidate);
        }
    }
    found
}

/// A usable Composer is a PHP phar: it starts with PHP and carries an embedded archive. A
/// launcher script or a truncated download must not be mistaken for one.
pub fn is_composer_phar(path: &Path) -> bool {
    use std::io::Read as _;

    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() < 64 * 1024 {
        return false;
    }
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = Vec::new();
    if file.take(64 * 1024).read_to_end(&mut head).is_err() {
        return false;
    }
    let head = String::from_utf8_lossy(&head);
    head.contains("<?php") && head.contains("__HALT_COMPILER")
}

pub fn find_on_path(name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            if let Some(found) = candidate(&dir, name) {
                return Some(found);
            }
        }
    }
    // A desktop-launched app often misses the sbin/Homebrew entries a login shell adds.
    for dir in common_bin_dirs() {
        if let Some(found) = candidate(Path::new(dir), name) {
            return Some(found);
        }
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let links = PathBuf::from(local)
            .join("Microsoft")
            .join("WinGet")
            .join("Links");
        if let Some(found) = candidate(&links, name) {
            return Some(found);
        }
    }
    None
}

fn common_bin_dirs() -> &'static [&'static str] {
    #[cfg(target_os = "linux")]
    {
        &[
            "/usr/local/bin",
            "/usr/local/sbin",
            "/usr/bin",
            "/usr/sbin",
            "/sbin",
            "/bin",
        ]
    }
    #[cfg(target_os = "macos")]
    {
        &[
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/usr/local/sbin",
            "/usr/bin",
            "/usr/sbin",
            "/sbin",
            "/bin",
        ]
    }
    #[cfg(target_os = "windows")]
    {
        &[]
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        &[]
    }
}

pub fn find_near(binary: &Path, name: &str) -> Option<PathBuf> {
    binary
        .parent()
        .and_then(|dir| candidate(dir, name))
        .or_else(|| find_on_path(name))
}

fn candidate(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if is_executable(&direct) {
        return Some(direct);
    }
    #[cfg(windows)]
    {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_owned());
        for ext in pathext.split(';').filter(|e| !e.is_empty()) {
            let p = dir.join(format!("{name}{}", ext.to_lowercase()));
            if is_executable(&p) {
                return Some(p);
            }
            let p = dir.join(format!("{name}{ext}"));
            if is_executable(&p) {
                return Some(p);
            }
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        path.is_file()
            && path
                .metadata()
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        use std::io::Read as _;

        if !path.is_file() {
            return false;
        }
        // CreateProcess can only launch PE images. A Unix script named "nginx" (common on a
        // PATH that includes Git Bash/WSL) or a quarantined zero-byte .exe otherwise produces
        // the opaque "%1 is not a valid Win32 application" error.
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if extension == "bat" || extension == "cmd" {
            return false;
        }
        let mut header = [0u8; 2];
        std::fs::File::open(path)
            .and_then(|mut file| file.read_exact(&mut header))
            .map(|_| &header == b"MZ")
            .unwrap_or(false)
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.is_file()
    }
}

/// The resolver order Conite documents: a path the user set, a managed binary under
/// ~/.conite/bin, then whatever the system has on PATH.
pub fn resolve_service_binary(paths: &Paths, settings: &ServiceSettings) -> Option<PathBuf> {
    if let Some(custom) = settings
        .binary
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let path = PathBuf::from(custom);
        if is_executable(&path) {
            return Some(path);
        }
        if custom.contains(std::path::MAIN_SEPARATOR) {
            // An explicit path is authoritative: a typo or moved install must not silently
            // run a different system copy of the service.
            return None;
        }
        return find_on_path(custom);
    }
    if let Some(found) = find_managed(paths, settings.kind.binaries()) {
        return Some(found);
    }
    if let Some(found) = settings
        .kind
        .binaries()
        .iter()
        .find_map(|name| find_on_path(name))
    {
        return Some(found);
    }
    #[cfg(target_os = "macos")]
    if let Some(found) = find_homebrew_binary(settings.kind.binaries()) {
        return Some(found);
    }
    #[cfg(windows)]
    if let Some(found) = find_windows_install(settings.kind, settings.kind.binaries()) {
        return Some(found);
    }
    if settings.kind == ServiceKind::Postgres {
        return find_postgres_binary();
    }
    None
}

/// Winget installers often put a binary under Program Files without adding it to PATH.
#[cfg(windows)]
fn find_windows_install(kind: ServiceKind, names: &[&str]) -> Option<PathBuf> {
    let needles: &[&str] = match kind {
        ServiceKind::Mysql => &["mariadb", "mysql"],
        ServiceKind::Postgres => &["postgres"],
        ServiceKind::Redis => &["redis"],
        ServiceKind::Nginx => &["nginx"],
        ServiceKind::Apache => &["apache"],
    };
    for env in ["ProgramFiles", "ProgramFiles(x86)"] {
        let Some(root) = std::env::var_os(env) else {
            continue;
        };
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            let lower = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !dir.is_dir() || !needles.iter().any(|needle| lower.contains(needle)) {
                continue;
            }
            for name in names {
                if let Some(found) = walk(&dir, name, 0, 4) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Homebrew often installs up-to-date formulae keg-only (MySQL, PostgreSQL), so the binary is
/// in /opt/homebrew/opt/<formula>/bin rather than a linked bin directory.
#[cfg(target_os = "macos")]
fn find_homebrew_binary(names: &[&str]) -> Option<PathBuf> {
    for root in ["/opt/homebrew/opt", "/usr/local/opt"] {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            for name in names {
                if let Some(found) = candidate(&dir.join("bin"), name) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Distro packages put PostgreSQL in a versioned directory instead of on PATH:
/// /usr/lib/postgresql/17/bin/postgres, /usr/pgsql-17/bin/postgres, or Homebrew's opt prefix.
pub fn find_postgres_binary() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        if let Some(found) = scan_versioned(Path::new("/usr/lib/postgresql")) {
            return Some(found);
        }
        if let Ok(entries) = std::fs::read_dir("/usr") {
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("pgsql-"))
                })
                .collect();
            dirs.sort_by_key(|path| std::cmp::Reverse(version_key(path)));
            for dir in dirs {
                if let Some(found) = candidate(&dir.join("bin"), "postgres") {
                    return Some(found);
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        for root in ["/opt/homebrew/opt", "/usr/local/opt"] {
            if let Some(found) = scan_versioned(Path::new(root)) {
                return Some(found);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(program_files) = std::env::var_os("ProgramFiles") {
            if let Some(found) = scan_versioned(&PathBuf::from(program_files).join("PostgreSQL")) {
                return Some(found);
            }
        }
    }
    None
}

fn scan_versioned(root: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort_by_key(|path| std::cmp::Reverse(version_key(path)));
    for dir in dirs {
        if let Some(found) = candidate(&dir.join("bin"), "postgres") {
            return Some(found);
        }
    }
    None
}

fn version_key(path: &Path) -> Vec<u32> {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|name| {
            name.split(|c: char| !c.is_ascii_digit())
                .filter(|part| !part.is_empty())
                .filter_map(|part| part.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Managed binaries are laid out like the upstream archive: bin/mysql/bin/mysqld,
/// bin/postgres/bin/postgres, bin/redis/redis-server, and so on. Search a few levels deep so a
/// versioned folder still resolves.
/// Find a service executable anywhere under a freshly extracted archive, before it is moved
/// into the managed folder.
pub fn find_binary_in(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names
        .iter()
        .find_map(|name| candidate(dir, name).or_else(|| walk(dir, name, 0, 8)))
}

pub fn find_managed(paths: &Paths, names: &[&str]) -> Option<PathBuf> {
    for name in names {
        if let Some(flat) = candidate(&paths.bin_dir, name) {
            return Some(flat);
        }
        if let Some(found) = walk(&paths.bin_dir, name, 0, 5) {
            return Some(found);
        }
    }
    None
}

/// Whether a file is the named executable, allowing the platform's suffixes (nginx.exe).
fn is_named(path: &Path, name: &str) -> bool {
    let Some(file) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    #[cfg(windows)]
    {
        let stem = path.file_stem().and_then(|n| n.to_str()).unwrap_or(file);
        stem.eq_ignore_ascii_case(name)
    }
    #[cfg(not(windows))]
    {
        file == name
    }
}

fn walk(dir: &Path, name: &str, depth: usize, max: usize) -> Option<PathBuf> {
    if depth > max {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = walk(&path, name, depth + 1, max) {
                return Some(found);
            }
        } else if is_named(&path, name) && is_executable(&path) {
            return Some(path);
        }
    }
    None
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_executables_need_a_pe_header() {
        let root = std::env::temp_dir().join(format!("conite-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("test dir");

        let script = root.join("nginx");
        std::fs::write(&script, "#!/bin/sh\nexit 0\n").expect("script");
        assert!(
            !is_executable(&script),
            "a Unix script is not a Windows exe"
        );

        let batch = root.join("nginx.bat");
        std::fs::write(&batch, "@echo off\r\n").expect("batch");
        assert!(
            !is_executable(&batch),
            "a batch file cannot be spawned directly"
        );

        let empty = root.join("nginx.exe");
        std::fs::write(&empty, b"").expect("empty exe");
        assert!(
            !is_executable(&empty),
            "a quarantined zero-byte exe is rejected"
        );

        std::fs::write(&empty, b"MZ\0\0").expect("pe header");
        assert!(is_executable(&empty), "a PE image is accepted");

        let _ = std::fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod composer_tests {
    use super::*;

    #[test]
    fn only_self_contained_composer_phars_are_accepted() {
        let root = std::env::temp_dir().join(format!("conite-composer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("test dir");

        let launcher = root.join("composer");
        std::fs::write(&launcher, "@echo off\r\nphp composer.phar %*\r\n").expect("launcher");
        assert!(!is_composer_phar(&launcher), "a launcher is not a phar");

        let tiny = root.join("tiny.phar");
        std::fs::write(&tiny, "<?php __HALT_COMPILER();").expect("tiny phar");
        assert!(!is_composer_phar(&tiny), "a truncated download is rejected");

        let phar = root.join("composer.phar");
        let mut bytes =
            b"#!/usr/bin/env php\n<?php\nPhar::mapPhar('composer.phar');\n__HALT_COMPILER(); ?>\n"
                .to_vec();
        bytes.resize(64 * 1024, 0);
        std::fs::write(&phar, bytes).expect("phar");
        assert!(is_composer_phar(&phar), "a self-contained phar is accepted");

        let _ = std::fs::remove_dir_all(root);
    }
}
