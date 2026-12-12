//! The JSON file Conite reads at launch: services, sites and preferences.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::framework::{Detection, Framework, detect};
use crate::paths::Paths;
use crate::service::ServiceKind;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub services: BTreeMap<ServiceKind, ServiceSettings>,
    #[serde(default)]
    pub sites: Vec<Site>,
}

fn version() -> u32 {
    1
}

impl Default for Config {
    fn default() -> Config {
        let services = ServiceKind::ALL
            .into_iter()
            .map(|kind| (kind, ServiceSettings::new(kind)))
            .collect();
        Config {
            version: version(),
            settings: Settings::default(),
            services,
            sites: Vec::new(),
        }
    }
}

impl Config {
    pub fn load(paths: &Paths) -> Config {
        let Ok(text) = std::fs::read_to_string(&paths.config_file) else {
            let config = Config::default();
            let _ = config.save(paths);
            return config;
        };
        match serde_json::from_str::<Config>(&text) {
            Ok(mut config) => {
                for kind in ServiceKind::ALL {
                    config
                        .services
                        .entry(kind)
                        .or_insert_with(|| ServiceSettings::new(kind));
                }
                config
            }
            Err(err) => {
                eprintln!(
                    "conite: {} is unreadable ({err}); starting with defaults",
                    paths.config_file.display()
                );
                let broken = paths
                    .config_dir
                    .join(format!("conite.broken-{}.json", now_secs()));
                let _ = std::fs::rename(&paths.config_file, broken);
                let config = Config::default();
                let _ = config.save(paths);
                config
            }
        }
    }

    pub fn save(&self, paths: &Paths) -> std::io::Result<()> {
        std::fs::create_dir_all(&paths.config_dir)?;
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = paths.config_file.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, &paths.config_file)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub appearance: Appearance,
    /// One of the Desktop theme ids in assets/themes.json (oc-2 is the default).
    #[serde(default = "default_theme")]
    pub theme: String,
    /// Start services whose binaries are installed when Conite opens.
    #[serde(default = "yes")]
    pub start_services: bool,
    /// Start Conite in the tray instead of opening the dashboard.
    #[serde(default)]
    pub start_minimized: bool,
    /// Check GitHub Releases on launch and periodically while the app stays open.
    #[serde(default = "yes")]
    pub check_updates: bool,
}

fn default_theme() -> String {
    "oc-2".to_owned()
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            appearance: Appearance::System,
            theme: default_theme(),
            start_services: true,
            start_minimized: false,
            check_updates: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServiceSettings {
    pub kind: ServiceKind,
    /// Start this service when Conite launches.
    #[serde(default = "yes")]
    pub autostart: bool,
    pub port: u16,
    /// An explicit executable, or a name to resolve on PATH. None: managed folder, then PATH.
    #[serde(default)]
    pub binary: Option<String>,
    #[serde(default)]
    pub extra_args: Vec<String>,
}

impl ServiceSettings {
    pub fn new(kind: ServiceKind) -> ServiceSettings {
        ServiceSettings {
            kind,
            autostart: true,
            port: kind.default_port(),
            binary: None,
            extra_args: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebServer {
    #[default]
    Nginx,
    Apache,
}

impl WebServer {
    pub fn label(self) -> &'static str {
        match self {
            WebServer::Nginx => "Nginx",
            WebServer::Apache => "Apache",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DomainMode {
    #[default]
    Localhost,
    Test,
}

impl DomainMode {
    pub fn suffix(self) -> &'static str {
        match self {
            DomainMode::Localhost => "localhost",
            DomainMode::Test => "test",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Site {
    pub id: u64,
    pub name: String,
    pub path: PathBuf,
    pub framework: Framework,
    #[serde(default)]
    pub version: Option<String>,
    pub domain: String,
    /// Which alias Conite serves. Only one is live at a time.
    #[serde(default)]
    pub domain_mode: DomainMode,
    /// The local port nginx serves this project on. Assigned when the site is registered.
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub server: WebServer,
    #[serde(default)]
    pub created_at: i64,
}

impl Site {
    pub fn new(
        path: PathBuf,
        name: String,
        domain: String,
        detection: &Detection,
        id: u64,
    ) -> Site {
        Site {
            id,
            name,
            path,
            framework: detection.framework,
            version: detection.version.clone(),
            domain,
            domain_mode: DomainMode::Localhost,
            port: 0,
            server: WebServer::Nginx,
            created_at: now_secs() as i64,
        }
    }

    /// The per-site fallback URL, useful when a browser does not resolve *.localhost.
    pub fn url(&self) -> String {
        format!("http://localhost:{}", self.port)
    }

    /// The no-hosts-entry domain. Existing .test domains migrate to the same name under
    /// .localhost; modern browsers resolve wildcard localhost to loopback themselves.
    pub fn domain_base(&self) -> String {
        self.domain
            .trim_end_matches(".test")
            .trim_end_matches(".localhost")
            .to_owned()
    }

    pub fn local_domain(&self) -> String {
        format!("{}.localhost", self.domain_base())
    }

    /// The Herd-style alias. It only resolves when the machine already has a .test DNS/hosts
    /// layer, so Conite advertises .localhost and keeps .test as an alias for migrations.
    pub fn test_domain(&self) -> String {
        format!("{}.test", self.domain_base())
    }

    pub fn serve_domain(&self) -> String {
        match self.domain_mode {
            DomainMode::Localhost => self.local_domain(),
            DomainMode::Test => self.test_domain(),
        }
    }

    pub fn serve_url(&self, port: u16) -> String {
        if port == 80 {
            format!("http://{}", self.serve_domain())
        } else {
            format!("http://{}:{}", self.serve_domain(), port)
        }
    }

    pub fn local_url(&self, port: u16) -> String {
        if port == 80 {
            format!("http://{}", self.local_domain())
        } else {
            format!("http://{}:{}", self.local_domain(), port)
        }
    }

    pub fn label(&self) -> String {
        match &self.version {
            Some(v) if self.framework.is_framework() => format!("{} {}", self.framework.name(), v),
            _ => self.framework.name().to_owned(),
        }
    }

    /// Where a web server should point: Laravel and most PHP apps serve public/, Rails and
    /// Phoenix serve public/, Django's wsgi server handles its own root.
    pub fn document_root(&self) -> PathBuf {
        let public = self.path.join("public");
        if matches!(
            self.framework,
            Framework::Laravel
                | Framework::Rails
                | Framework::Phoenix
                | Framework::Rust
                | Framework::Static
        ) && public.is_dir()
        {
            public
        } else {
            self.path.clone()
        }
    }

    pub fn detect_framework(&self) -> Detection {
        detect(&self.path)
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_service_keys() {
        let config = Config::default();
        let json = serde_json::to_string(&config).expect("serialize");
        assert!(
            json.contains("\"mysql\""),
            "service keys serialize as names: {json}"
        );
        assert!(json.contains("\"postgres\""));
        let back: Config = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.services.len(), ServiceKind::ALL.len());
        assert_eq!(back.services[&ServiceKind::Nginx].port, 80);
    }

    #[test]
    fn defaults_cover_every_service() {
        let config = Config::default();
        for kind in ServiceKind::ALL {
            let settings = config.services.get(&kind).expect("service present");
            assert_eq!(settings.port, kind.default_port());
        }
    }
}
