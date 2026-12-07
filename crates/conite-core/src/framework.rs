//! Recognising the project in a folder and the framework version it pins.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Framework {
    Laravel,
    Rails,
    Phoenix,
    Django,
    Php,
    Rust,
    Node,
    Ruby,
    Elixir,
    Python,
    Static,
    #[default]
    Unknown,
}

impl Framework {
    pub fn name(self) -> &'static str {
        match self {
            Framework::Laravel => "Laravel",
            Framework::Rails => "Rails",
            Framework::Phoenix => "Phoenix",
            Framework::Django => "Django",
            Framework::Php => "PHP",
            Framework::Rust => "Rust",
            Framework::Node => "Node.js",
            Framework::Ruby => "Ruby",
            Framework::Elixir => "Elixir",
            Framework::Python => "Python",
            Framework::Static => "Static",
            Framework::Unknown => "Project",
        }
    }

    pub fn language(self) -> &'static str {
        match self {
            Framework::Laravel | Framework::Php => "PHP",
            Framework::Rust => "Rust",
            Framework::Rails | Framework::Ruby => "Ruby",
            Framework::Phoenix | Framework::Elixir => "Elixir",
            Framework::Django | Framework::Python => "Python",
            Framework::Node => "JavaScript",
            Framework::Static => "HTML",
            Framework::Unknown => "",
        }
    }

    pub fn is_framework(self) -> bool {
        matches!(
            self,
            Framework::Laravel | Framework::Rails | Framework::Phoenix | Framework::Django
        )
    }

    /// The framework's brand icon key in conite-ui.
    pub fn brand(self) -> Option<&'static str> {
        match self {
            Framework::Laravel => Some("laravel"),
            Framework::Rails => Some("rails"),
            Framework::Phoenix => Some("phoenix"),
            Framework::Django => Some("django"),
            Framework::Rust => Some("rust"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Detection {
    pub framework: Framework,
    pub version: Option<String>,
}

impl Detection {
    pub fn label(&self) -> String {
        match &self.version {
            Some(v) if self.framework.is_framework() => format!("{} {}", self.framework.name(), v),
            _ => self.framework.name().to_owned(),
        }
    }
}

/// Reads the marker files a project already has. Fast enough to run while adding a site.
pub fn detect(path: &Path) -> Detection {
    let read = |name: &str| std::fs::read_to_string(path.join(name)).ok();

    let composer = read("composer.json");
    let cargo = read("Cargo.toml");
    let artisan = path.join("artisan").is_file();
    let gemfile = read("Gemfile");
    let mix = read("mix.exs");
    let manage = path.join("manage.py").is_file();
    let requirements = read("requirements.txt").unwrap_or_default();
    let pyproject = read("pyproject.toml").unwrap_or_default();

    if composer
        .as_deref()
        .is_some_and(|c| c.contains("laravel/framework"))
        || (artisan && composer.is_some())
    {
        return Detection {
            framework: Framework::Laravel,
            version: composer_version(composer.as_deref(), "laravel/framework"),
        };
    }
    if gemfile
        .as_deref()
        .is_some_and(|g| g.contains("gem \"rails\"") || g.contains("gem 'rails'"))
    {
        return Detection {
            framework: Framework::Rails,
            version: gem_version(gemfile.as_deref(), "rails"),
        };
    }
    if mix.as_deref().is_some_and(|m| m.contains(":phoenix")) {
        return Detection {
            framework: Framework::Phoenix,
            version: mix_version(mix.as_deref(), "phoenix"),
        };
    }
    if manage
        && (requirements.to_lowercase().contains("django")
            || pyproject.to_lowercase().contains("django"))
    {
        return Detection {
            framework: Framework::Django,
            version: python_version(&requirements, &pyproject),
        };
    }
    if cargo.is_some() {
        return Detection {
            framework: Framework::Rust,
            version: cargo.as_deref().and_then(|manifest| {
                manifest.lines().find_map(|line| {
                    line.trim()
                        .strip_prefix("rust-version")
                        .and_then(|rest| rest.split('=').nth(1))
                        .map(|value| value.trim().trim_matches('"').to_owned())
                })
            }),
        };
    }
    if composer.is_some() || artisan {
        return Detection {
            framework: Framework::Php,
            version: None,
        };
    }
    if gemfile.is_some() {
        return Detection {
            framework: Framework::Ruby,
            version: None,
        };
    }
    if mix.is_some() {
        return Detection {
            framework: Framework::Elixir,
            version: None,
        };
    }
    if manage || path.join("pyproject.toml").is_file() {
        return Detection {
            framework: Framework::Python,
            version: None,
        };
    }
    if path.join("package.json").is_file() {
        return Detection {
            framework: Framework::Node,
            version: None,
        };
    }
    if path.join("index.html").is_file() || path.join("public/index.html").is_file() {
        return Detection {
            framework: Framework::Static,
            version: None,
        };
    }
    Detection {
        framework: Framework::Unknown,
        version: None,
    }
}

/// The first major.minor after a package name in a manifest.
fn composer_version(json: Option<&str>, name: &str) -> Option<String> {
    let json = json?;
    let at = json.find(name)?;
    let rest = &json[at + name.len()..];
    let rest = rest.split('"').nth(2)?;
    major_minor(rest)
}

fn gem_version(gemfile: Option<&str>, name: &str) -> Option<String> {
    let gemfile = gemfile?;
    for line in gemfile.lines() {
        let line = line.trim();
        if line.starts_with(&format!("gem \"{name}\""))
            || line.starts_with(&format!("gem '{name}'"))
        {
            let at = line.find(|c: char| c.is_ascii_digit())?;
            return major_minor(&line[at..]);
        }
    }
    None
}

fn mix_version(mix: Option<&str>, name: &str) -> Option<String> {
    let mix = mix?;
    let at = mix.find(&format!(":{name},"))?;
    let rest = &mix[at..];
    let at = rest.find(|c: char| c.is_ascii_digit())?;
    major_minor(&rest[at..])
}

fn python_version(requirements: &str, pyproject: &str) -> Option<String> {
    for text in [requirements, pyproject] {
        for line in text.lines() {
            let low = line.to_lowercase();
            if low.trim_start().starts_with("django")
                && let Some(at) = line.find(|c: char| c.is_ascii_digit())
            {
                return major_minor(&line[at..]);
            }
        }
    }
    None
}

fn major_minor(text: &str) -> Option<String> {
    let digits: String = text
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let mut parts = digits.split('.').filter(|p| !p.is_empty());
    let major = parts.next()?;
    match parts.next() {
        Some(minor) => Some(format!("{major}.{minor}")),
        None => Some(major.to_owned()),
    }
}
