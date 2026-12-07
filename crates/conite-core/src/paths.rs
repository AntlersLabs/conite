//! Where Conite keeps its configuration, managed binaries, service data and logs.

use std::path::{Path, PathBuf};

use crate::service::ServiceKind;

/// Every directory Conite owns, resolved once at start.
#[derive(Clone, Debug)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
    /// Conite-managed service binaries (portable downloads) live here.
    pub bin_dir: PathBuf,
    /// Runtime files: pid files, unix sockets, temp config.
    pub run_dir: PathBuf,
    pub config_file: PathBuf,
}

/// Windows canonicalization returns `\\?\D:\...` verbatim paths. PHP, nginx and several
/// other tools cannot open those, so store and launch the ordinary drive path instead.
pub fn simplify_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

/// Expand a leading `~` or `~/` in a path typed into a form.
pub fn expand_home(path: &str) -> PathBuf {
    let path = path.trim();
    if path == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    }
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(path)
}

/// Where a new project is created when the user does not choose another folder.
pub fn suggested_project_root() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let code = home.join("Code");
    if code.is_dir() {
        code
    } else {
        home.join("Conite")
    }
}

impl Paths {
    pub fn discover() -> Paths {
        let config_root = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".config"));
        let data_root = dirs::data_dir().unwrap_or_else(|| PathBuf::from(".local/share"));
        let config_dir = config_root.join("conite");
        let data_dir = data_root.join("conite");
        Paths {
            config_file: config_dir.join("conite.json"),
            logs_dir: data_dir.join("logs"),
            bin_dir: data_dir.join("bin"),
            run_dir: data_dir.join("run"),
            config_dir,
            data_dir,
        }
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.logs_dir,
            &self.bin_dir,
            &self.run_dir,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn service_data(&self, kind: ServiceKind) -> PathBuf {
        self.data_dir.join("services").join(kind.slug())
    }

    pub fn service_log(&self, kind: ServiceKind) -> PathBuf {
        self.logs_dir.join(format!("{}.log", kind.slug()))
    }

    pub fn service_run(&self, kind: ServiceKind) -> PathBuf {
        self.run_dir.join(kind.slug())
    }

    /// A directory-safe slug: "My Site" becomes "my-site".
    pub fn slug(text: &str) -> String {
        let mut out = String::new();
        for ch in text.chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch.to_ascii_lowercase());
            } else if !out.ends_with('-') {
                out.push('-');
            }
        }
        let trimmed = out.trim_matches('-').to_owned();
        if trimmed.is_empty() {
            "site".to_owned()
        } else {
            trimmed
        }
    }

    /// A path as a config file (nginx, apache) wants it: forward slashes.
    pub fn unix_style(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "/")
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn strips_the_windows_verbatim_prefix() {
        assert_eq!(
            simplify_path(PathBuf::from(r"\\?\D:\Codes\grandline")),
            PathBuf::from(r"D:\Codes\grandline")
        );
        assert_eq!(
            simplify_path(PathBuf::from(r"\\?\UNC\server\share\app")),
            PathBuf::from(r"\\server\share\app")
        );
    }
}
