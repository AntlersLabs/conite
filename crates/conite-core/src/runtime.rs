//! The language runtimes Conite looks for on the machine.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::detect::{find_managed, find_on_path};
use crate::paths::Paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeKind {
    Php,
    Node,
    Rust,
    Ruby,
    Elixir,
    Python,
}

impl RuntimeKind {
    pub const ALL: [RuntimeKind; 6] = [
        RuntimeKind::Php,
        RuntimeKind::Node,
        RuntimeKind::Rust,
        RuntimeKind::Ruby,
        RuntimeKind::Elixir,
        RuntimeKind::Python,
    ];

    pub fn name(self) -> &'static str {
        match self {
            RuntimeKind::Php => "PHP",
            RuntimeKind::Node => "Node.js",
            RuntimeKind::Rust => "Rust",
            RuntimeKind::Ruby => "Ruby",
            RuntimeKind::Elixir => "Elixir",
            RuntimeKind::Python => "Python",
        }
    }

    pub fn binaries(self) -> &'static [&'static str] {
        match self {
            RuntimeKind::Php => &["php"],
            RuntimeKind::Node => &["node"],
            RuntimeKind::Rust => &["cargo"],
            RuntimeKind::Ruby => &["ruby"],
            RuntimeKind::Elixir => &["elixir"],
            RuntimeKind::Python => &["python3", "python"],
        }
    }

    pub fn serves(self) -> &'static str {
        match self {
            RuntimeKind::Php => "Laravel, Symfony, WordPress",
            RuntimeKind::Node => "Vite, Inertia, front-end tooling",
            RuntimeKind::Rust => "Axum, Actix Web, Rust services",
            RuntimeKind::Ruby => "Rails, Ruby projects",
            RuntimeKind::Elixir => "Phoenix, Mix tasks",
            RuntimeKind::Python => "Django, FastAPI, scripts",
        }
    }
}

#[derive(Clone, Debug)]
pub struct RuntimeInfo {
    pub kind: RuntimeKind,
    pub name: &'static str,
    pub serves: &'static str,
    pub version: Option<String>,
    pub path: Option<PathBuf>,
}

impl RuntimeInfo {
    pub fn available(&self) -> bool {
        self.path.is_some()
    }
}

pub fn probe_runtimes() -> Vec<RuntimeInfo> {
    RuntimeKind::ALL.into_iter().map(probe).collect()
}

/// Probe the machine plus Conite's managed folder, so provisioned PHP appears in Runtimes.
pub fn probe_runtimes_at(paths: &Paths) -> Vec<RuntimeInfo> {
    RuntimeKind::ALL
        .into_iter()
        .map(|kind| probe_at(kind, paths))
        .collect()
}

fn probe(kind: RuntimeKind) -> RuntimeInfo {
    let path = kind.binaries().iter().find_map(|name| find_on_path(name));
    let version = path.as_ref().and_then(|path| version(kind, path));
    RuntimeInfo {
        kind,
        name: kind.name(),
        serves: kind.serves(),
        version,
        path,
    }
}

fn probe_at(kind: RuntimeKind, paths: &Paths) -> RuntimeInfo {
    if kind == RuntimeKind::Rust
        && let Some(rust) = crate::provision::installed_rust(paths)
    {
        return RuntimeInfo {
            kind,
            name: kind.name(),
            serves: kind.serves(),
            version: Some(rust.version),
            path: Some(rust.cargo),
        };
    }
    let path = kind
        .binaries()
        .iter()
        .find_map(|name| find_on_path(name))
        .or_else(|| find_managed(paths, kind.binaries()));
    let version = path.as_ref().and_then(|path| version(kind, path));
    RuntimeInfo {
        kind,
        name: kind.name(),
        serves: kind.serves(),
        version,
        path,
    }
}

fn version(kind: RuntimeKind, path: &Path) -> Option<String> {
    let args: &[&str] = match kind {
        RuntimeKind::Php => &["-r", "echo PHP_VERSION;"],
        RuntimeKind::Node => &["--version"],
        RuntimeKind::Rust => &["--version"],
        RuntimeKind::Ruby => &["--version"],
        RuntimeKind::Elixir => &["--version"],
        RuntimeKind::Python => &["--version"],
    };
    let mut command = Command::new(path);
    command.args(args);
    crate::process::hide_console(&mut command);
    let output = command.output().ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    parse_version(kind, &text)
}

fn parse_version(kind: RuntimeKind, text: &str) -> Option<String> {
    if kind == RuntimeKind::Elixir {
        for line in text.lines() {
            if let Some(at) = line.find("Elixir")
                && let Some(v) = first_version(&line[at..])
            {
                return Some(v);
            }
        }
    }
    first_version(text)
}

fn first_version(text: &str) -> Option<String> {
    for word in text.split_whitespace() {
        let word = word.trim_start_matches('v');
        let core: String = word
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if core.matches('.').count() >= 1 && core.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return Some(core.trim_end_matches('.').to_owned());
        }
    }
    None
}
