//! Finding sites parked or linked by Laravel Herd so they can be registered in Conite without
//! moving any project files.
//!
//! Herd on Windows keeps its config under %USERPROFILE%\.config\herd; macOS uses
//! ~/Library/Application Support/Herd. The Valet-style config.json has a "paths" array, and
//! linked sites live as symlinks under the valet/Sites directory.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::paths::expand_home;

/// Every Herd project that can be found on this machine.
pub fn project_paths() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".config/herd"));
        roots.push(home.join("Library/Application Support/Herd"));
        roots.push(home.join("Herd"));
    }
    if let Some(config) = dirs::config_dir() {
        roots.push(config.join("Herd"));
    }
    project_paths_in(&roots)
}

/// The scanner behind [`project_paths`], separated so tests (and embedders) can point it at a
/// fixture tree instead of the real home directory.
pub fn project_paths_in(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut candidates = BTreeSet::new();
    for root in roots {
        collect_root(root, &mut candidates);
    }
    candidates
        .into_iter()
        .filter(|candidate| is_project(candidate))
        .collect()
}

fn collect_root(root: &Path, candidates: &mut BTreeSet<PathBuf>) {
    if !root.is_dir() {
        return;
    }
    for config in [
        root.join("config.json"),
        root.join("config/valet/config.json"),
        root.join("valet/config.json"),
    ] {
        collect_config(&config, candidates);
    }
    for workspaces in [
        root.join("config/valet/workspaces.json"),
        root.join("valet/workspaces.json"),
    ] {
        collect_workspaces(&workspaces, candidates);
    }
    for sites in [
        root.join("valet/Sites"),
        root.join("config/valet/Sites"),
        root.join("Sites"),
    ] {
        collect_linked(&sites, candidates);
    }
    collect_parked(root, candidates);
}

fn collect_config(path: &Path, candidates: &mut BTreeSet<PathBuf>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let Some(paths) = value.get("paths").and_then(|paths| paths.as_array()) else {
        return;
    };
    for parked in paths {
        let Some(parked) = parked.as_str() else {
            continue;
        };
        let parked = expand_home(parked);
        let resolved = std::fs::canonicalize(&parked).unwrap_or(parked);
        if is_project(&resolved) {
            candidates.insert(resolved);
        } else {
            collect_parked(&resolved, candidates);
        }
    }
}

fn collect_workspaces(path: &Path, candidates: &mut BTreeSet<PathBuf>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    collect_workspace_value(&value, candidates, 0);
}

fn collect_workspace_value(
    value: &serde_json::Value,
    candidates: &mut BTreeSet<PathBuf>,
    depth: usize,
) {
    if depth > 8 {
        return;
    }
    match value {
        serde_json::Value::String(text) => {
            let path = expand_home(text);
            if path.is_dir() {
                let resolved = std::fs::canonicalize(&path).unwrap_or(path);
                if is_project(&resolved) {
                    candidates.insert(resolved);
                } else {
                    collect_parked(&resolved, candidates);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_workspace_value(item, candidates, depth + 1);
            }
        }
        serde_json::Value::Object(map) => {
            for item in map.values() {
                collect_workspace_value(item, candidates, depth + 1);
            }
        }
        _ => {}
    }
}

fn collect_linked(dir: &Path, candidates: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(resolved) = std::fs::canonicalize(&path)
            && is_project(&resolved)
        {
            candidates.insert(resolved);
        }
    }
}

fn collect_parked(dir: &Path, candidates: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let resolved = std::fs::canonicalize(&path).unwrap_or(path);
        if is_project(&resolved) {
            candidates.insert(resolved);
        }
    }
}

fn is_project(dir: &Path) -> bool {
    [
        "artisan",
        "composer.json",
        "wp-config.php",
        "index.php",
        "public/index.php",
    ]
    .iter()
    .any(|marker| dir.join(marker).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn finds_parked_and_linked_herd_sites() {
        let root = std::env::temp_dir().join(format!("conite-herd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let parked = root.join("config/valet");
        std::fs::create_dir_all(&parked).expect("config dir");
        let app_a = root.join("parked/app-a");
        let app_b = root.join("parked/app-b");
        let app_c = root.join("linked/app-c");
        for app in [&app_a, &app_b, &app_c] {
            std::fs::create_dir_all(app).expect("app dir");
            std::fs::write(app.join("artisan"), "<?php").expect("marker");
        }
        std::fs::write(
            parked.join("config.json"),
            format!(
                r#"{{"tld":"test","paths":["{}"]}}"#,
                root.join("parked").display()
            ),
        )
        .expect("config");
        let links = parked.join("Sites");
        std::fs::create_dir_all(&links).expect("sites dir");
        std::os::unix::fs::symlink(&app_c, links.join("app-c")).expect("symlink");

        let found = project_paths_in(std::slice::from_ref(&root));
        let mut names: Vec<String> = found
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["app-a", "app-b", "app-c"]);
        let _ = std::fs::remove_dir_all(root);
    }
}
