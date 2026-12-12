//! Conite's engine: configuration, site registry, service processes and their output.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::Local;

use crate::config::{Appearance, Config, DomainMode, ServiceSettings, Site};
use crate::detect::{find_binary_in, find_near, resolve_service_binary};
use crate::framework::{Detection, Framework, detect};
use crate::install::{
    DownloadSpec, InstallMethod, InstallPlan, InstallState, plan as install_plan,
};
use crate::logs::{LogLine, Stream};
use crate::paths::Paths;
use crate::process::hide_console;
use crate::provision::{self, ProjectEvent, ProjectOutcome, ProjectRequest};
use crate::resources::{self, ResourceSnapshot};
use crate::runtime::{RuntimeInfo, probe_runtimes_at};
use crate::service::{Category, ServiceKind, install_commands};
use crate::update::{self, UpdateInfo};

/// What wakes Rune's app thread when background work lands.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug)]
pub enum CoreEvent {
    Service(ServiceKind),
    Log(LogLine),
    LogsCleared(Option<ServiceKind>),
    Sites,
    Settings,
    Runtimes(Vec<RuntimeInfo>),
    /// Installer output or state changed; the dialog re-reads the state and log.
    Install(ServiceKind),
    InstallLine(ServiceKind),
    Update(Result<Option<UpdateInfo>, String>),
    UpdateProgress {
        downloaded: u64,
        total: Option<u64>,
    },
    UpdateInstalled(Result<update::InstallOutcome, String>),
    Resources(ResourceSnapshot),
    Project(ProjectEvent),
    SiteOpened {
        id: u64,
        result: Result<String, String>,
    },
    Toast {
        message: String,
        error: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceStatus {
    Stopped,
    Starting,
    Running { pid: u32 },
    Stopping,
    Failed { message: String },
}

impl ServiceStatus {
    pub fn label(&self) -> &'static str {
        match self {
            ServiceStatus::Stopped => "Stopped",
            ServiceStatus::Starting => "Starting",
            ServiceStatus::Running { .. } => "Running",
            ServiceStatus::Stopping => "Stopping",
            ServiceStatus::Failed { .. } => "Failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ServiceSnapshot {
    pub kind: ServiceKind,
    pub name: &'static str,
    pub tagline: &'static str,
    pub description: &'static str,
    pub category: Category,
    pub port: u16,
    pub autostart: bool,
    pub status: ServiceStatus,
    pub binary: Option<PathBuf>,
    pub data_dir: PathBuf,
    pub data_ready: bool,
    pub running_since: Option<u64>,
    pub install_state: InstallState,
    pub install: Vec<(&'static str, &'static str)>,
}

impl ServiceSnapshot {
    pub fn installed(&self) -> bool {
        self.binary.is_some()
    }

    pub fn running(&self) -> bool {
        matches!(self.status, ServiceStatus::Running { .. })
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.status,
            ServiceStatus::Starting | ServiceStatus::Stopping
        )
    }

    pub fn failed(&self) -> bool {
        matches!(self.status, ServiceStatus::Failed { .. })
    }

    pub fn stopped(&self) -> bool {
        matches!(self.status, ServiceStatus::Stopped)
    }

    pub fn installing(&self) -> bool {
        self.install_state.running()
    }
}

struct Runtime {
    status: ServiceStatus,
    child: Option<Child>,
    pid: Option<u32>,
    started: Option<Instant>,
    stopping: bool,
}

impl Runtime {
    fn new() -> Runtime {
        Runtime {
            status: ServiceStatus::Stopped,
            child: None,
            pid: None,
            started: None,
            stopping: false,
        }
    }
}

struct InstallRuntime {
    state: InstallState,
    lines: VecDeque<String>,
}

impl InstallRuntime {
    fn new() -> InstallRuntime {
        InstallRuntime {
            state: InstallState::Idle,
            lines: VecDeque::new(),
        }
    }
}

struct SiteRuntime {
    child: Child,
    pid: u32,
    php_port: u16,
}

struct Inner {
    config: Config,
    runtimes: BTreeMap<ServiceKind, Runtime>,
    /// One development-server process per running PHP site.
    site_runtimes: BTreeMap<u64, SiteRuntime>,
    logs: BTreeMap<ServiceKind, VecDeque<LogLine>>,
    installs: BTreeMap<ServiceKind, InstallRuntime>,
    waker: Option<Wake>,
}

/// The app's one handle on configuration, sites and processes. All mutation is synchronized;
/// background threads only hold the inner state and an event sender.
#[derive(Clone)]
pub struct Conite {
    paths: Paths,
    inner: Arc<Mutex<Inner>>,
    tx: Sender<CoreEvent>,
    started: Instant,
}

impl Conite {
    pub fn open() -> (Conite, Receiver<CoreEvent>) {
        Conite::open_at(Paths::discover())
    }

    /// Open against explicit directories, for tests and embedders that manage their own paths.
    pub fn open_at(paths: Paths) -> (Conite, Receiver<CoreEvent>) {
        let _ = paths.ensure();
        let mut config = Config::load(&paths);
        let mut changed = assign_site_ids(&mut config.sites);
        changed |= assign_site_ports(&mut config.sites);
        for site in &mut config.sites {
            let simplified = crate::paths::simplify_path(site.path.clone());
            if simplified != site.path {
                site.path = simplified;
                changed = true;
            }
        }
        if changed {
            let _ = config.save(&paths);
        }
        let (tx, rx) = mpsc::channel();
        let inner = Arc::new(Mutex::new(Inner {
            config,
            runtimes: ServiceKind::ALL
                .into_iter()
                .map(|kind| (kind, Runtime::new()))
                .collect(),
            site_runtimes: BTreeMap::new(),
            logs: ServiceKind::ALL
                .into_iter()
                .map(|kind| (kind, VecDeque::new()))
                .collect(),
            installs: ServiceKind::ALL
                .into_iter()
                .map(|kind| (kind, InstallRuntime::new()))
                .collect(),
            waker: None,
        }));
        let conite = Conite {
            paths,
            inner: Arc::clone(&inner),
            tx: tx.clone(),
            started: Instant::now(),
        };
        spawn_monitor(inner, tx);
        (conite, rx)
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn set_waker(&self, wake: Wake) {
        lock(&self.inner).waker = Some(wake);
    }

    pub fn uptime(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    pub fn snapshot(&self) -> Vec<ServiceSnapshot> {
        let inner = lock(&self.inner);
        ServiceKind::ALL
            .iter()
            .map(|kind| {
                let settings = inner
                    .config
                    .services
                    .get(kind)
                    .cloned()
                    .unwrap_or_else(|| ServiceSettings::new(*kind));
                let runtime = inner.runtimes.get(kind);
                let binary = resolve_service_binary(&self.paths, &settings);
                let data_dir = self.paths.service_data(*kind);
                let meta = kind.meta();
                ServiceSnapshot {
                    kind: *kind,
                    name: meta.name,
                    tagline: meta.tagline,
                    description: meta.description,
                    category: meta.category,
                    port: settings.port,
                    autostart: settings.autostart,
                    status: runtime
                        .map(|r| r.status.clone())
                        .unwrap_or(ServiceStatus::Stopped),
                    binary,
                    data_ready: data_ready(*kind, &data_dir),
                    data_dir,
                    running_since: runtime
                        .and_then(|r| r.started)
                        .map(|t| t.elapsed().as_secs()),
                    install_state: inner
                        .installs
                        .get(kind)
                        .map(|i| i.state.clone())
                        .unwrap_or(InstallState::Idle),
                    install: install_commands(*kind),
                }
            })
            .collect()
    }

    pub fn settings(&self) -> crate::config::Settings {
        lock(&self.inner).config.settings.clone()
    }

    pub fn sites(&self) -> Vec<Site> {
        lock(&self.inner).config.sites.clone()
    }

    pub fn site_running(&self, id: u64) -> bool {
        let mut inner = lock(&self.inner);
        inner
            .site_runtimes
            .get_mut(&id)
            .is_some_and(|runtime| matches!(runtime.child.try_wait(), Ok(None)))
    }

    pub fn service_settings(&self, kind: ServiceKind) -> ServiceSettings {
        let inner = lock(&self.inner);
        inner
            .config
            .services
            .get(&kind)
            .cloned()
            .unwrap_or_else(|| ServiceSettings::new(kind))
    }

    pub fn logs(&self, kind: ServiceKind, limit: usize) -> Vec<LogLine> {
        let inner = lock(&self.inner);
        inner
            .logs
            .get(&kind)
            .map(|l| l.iter().rev().take(limit).rev().cloned().collect())
            .unwrap_or_default()
    }

    pub fn log_file(&self, kind: ServiceKind) -> PathBuf {
        self.paths.service_log(kind)
    }

    pub fn install_state(&self, kind: ServiceKind) -> InstallState {
        lock(&self.inner)
            .installs
            .get(&kind)
            .map(|i| i.state.clone())
            .unwrap_or(InstallState::Idle)
    }

    pub fn install_log(&self, kind: ServiceKind, limit: usize) -> Vec<String> {
        lock(&self.inner)
            .installs
            .get(&kind)
            .map(|i| i.lines.iter().rev().take(limit).rev().cloned().collect())
            .unwrap_or_default()
    }

    /// Run the platform package manager for this service. The plan is shown in the Install
    /// dialog before this is called; nothing here runs without that explicit confirmation.
    pub fn install(&self, kind: ServiceKind) -> Result<(), String> {
        let plan = install_plan(kind)?;
        // A package-manager install has nothing to do when a binary already exists. A managed
        // download is also the explicit "replace this executable with the official build" path,
        // so allow it to run again (the Retry action in the install dialog).
        if plan.download.is_none()
            && resolve_service_binary(&self.paths, &self.service_settings(kind)).is_some()
        {
            return Err(format!("{} is already installed.", kind.name()));
        }
        self.run_install(kind, plan)
    }

    /// Install the vendor's portable build even when a system copy was detected. This is the
    /// recovery path for a distro or package-manager binary that cannot initialize its data
    /// directory; it replaces the executable setting with the managed copy.
    pub fn install_managed(&self, kind: ServiceKind) -> Result<(), String> {
        if self
            .snapshot()
            .iter()
            .any(|service| service.kind == kind && service.running())
        {
            return Err(format!(
                "Stop {} before installing the official build.",
                kind.name()
            ));
        }
        let plan = install_plan(kind)?;
        if plan.download.is_none() {
            return Err(format!(
                "An official portable build isn't available for {} on this platform.",
                kind.name()
            ));
        }
        self.run_install(kind, plan)
    }

    /// Run an installer plan directly. Used by tests and by embedders that resolve their own
    /// packages; the app always goes through Conite::install and its platform plan.
    #[doc(hidden)]
    pub fn install_with_plan(&self, kind: ServiceKind, plan: InstallPlan) -> Result<(), String> {
        self.run_install(kind, plan)
    }

    fn run_install(&self, kind: ServiceKind, plan: InstallPlan) -> Result<(), String> {
        {
            let inner = lock(&self.inner);
            if inner.installs.values().any(|i| i.state.running()) {
                return Err(
                    "Another installation is already running. Let it finish first.".to_owned(),
                );
            }
        }
        {
            let mut inner = lock(&self.inner);
            let runtime = inner
                .installs
                .entry(kind)
                .or_insert_with(InstallRuntime::new);
            runtime.state = InstallState::Running;
            runtime.lines.clear();
            runtime.lines.push_back(format!("$ {}", plan.display));
            runtime.lines.push_back(plan.note.clone());
        }
        self.notify(CoreEvent::Install(kind));

        if let Some(spec) = plan.download.clone() {
            return self.run_download_install(kind, spec);
        }

        let mut command = Command::new(&plan.command[0]);
        command.args(&plan.command[1..]);
        command.stdin(Stdio::null());
        if plan.method == InstallMethod::Direct {
            command.stdout(Stdio::piped()).stderr(Stdio::piped());
        } else {
            command.stdout(Stdio::null()).stderr(Stdio::null());
        }
        hide_console(&mut command);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                let message = format!("Could not start the installer: {err}");
                fail_install(&self.inner, &self.tx, kind, message.clone());
                return Err(message);
            }
        };

        let paths = self.paths.clone();
        let settings = self.service_settings(kind);
        let inner = Arc::clone(&self.inner);
        let tx = self.tx.clone();
        let thread = std::thread::Builder::new().name(format!("conite-install-{}", kind.slug()));

        match plan.method {
            InstallMethod::Direct => {
                let mut readers = Vec::new();
                if let Some(stdout) = child.stdout.take() {
                    readers.push(spawn_install_reader(
                        Arc::clone(&inner),
                        tx.clone(),
                        kind,
                        stdout,
                    ));
                }
                if let Some(stderr) = child.stderr.take() {
                    readers.push(spawn_install_reader(
                        Arc::clone(&inner),
                        tx.clone(),
                        kind,
                        stderr,
                    ));
                }
                let _ = thread.spawn(move || {
                    let status = child.wait();
                    for reader in readers {
                        let _ = reader.join();
                    }
                    let (ok, message) = match status {
                        Ok(status) if status.success() => (true, None),
                        Ok(status) => (
                            false,
                            Some(format!(
                                "The package manager exited with {}.",
                                exit_label(status)
                            )),
                        ),
                        Err(err) => (
                            false,
                            Some(format!("Could not wait for the installer: {err}")),
                        ),
                    };
                    finish_install(&inner, &tx, &paths, &settings, kind, ok, message);
                });
            }
            InstallMethod::Download => unreachable!(
                "a download plan returns from run_download_install before a command is spawned"
            ),
            InstallMethod::Terminal => {
                let _ = thread.spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(20 * 60);
                    loop {
                        if resolve_service_binary(&paths, &settings).is_some() {
                            finish_install(&inner, &tx, &paths, &settings, kind, true, None);
                            return;
                        }
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                let found = resolve_service_binary(&paths, &settings).is_some();
                                let message = if found {
                                    None
                                } else if status.success() {
                                    Some(format!(
                                        "The installer finished, but {} still wasn't found. It may be installed off PATH; set it in service settings.",
                                        kind.name()
                                    ))
                                } else {
                                    Some(format!("The installer exited with {}.", exit_label(status)))
                                };
                                finish_install(&inner, &tx, &paths, &settings, kind, found, message);
                                return;
                            }
                            Ok(None) => {}
                            Err(err) => {
                                finish_install(
                                    &inner,
                                    &tx,
                                    &paths,
                                    &settings,
                                    kind,
                                    false,
                                    Some(format!("Could not wait for the terminal: {err}")),
                                );
                                return;
                            }
                        }
                        if Instant::now() >= deadline {
                            finish_install(
                                &inner,
                                &tx,
                                &paths,
                                &settings,
                                kind,
                                false,
                                Some("The installer didn't finish within 20 minutes.".to_owned()),
                            );
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(500));
                    }
                });
            }
        }
        Ok(())
    }

    /// Download an official portable archive, extract it and point the service at the result.
    /// The archive stays out of the service start path; only the extracted folder is executed.
    fn run_download_install(&self, kind: ServiceKind, spec: DownloadSpec) -> Result<(), String> {
        let paths = self.paths.clone();
        let settings = self.service_settings(kind);
        let inner = Arc::clone(&self.inner);
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("conite-download-{}", kind.slug()))
            .spawn(
                move || match fetch_service(kind, &paths, &spec, &inner, &tx) {
                    Ok(binary) => {
                        let binary = binary.to_string_lossy().into_owned();
                        {
                            let mut guard = lock(&inner);
                            guard
                                .config
                                .services
                                .entry(kind)
                                .or_insert_with(|| ServiceSettings::new(kind))
                                .binary = Some(binary.clone());
                            let _ = guard.config.save(&paths);
                        }
                        record_install_line(&inner, &tx, kind, format!("Installed at {binary}"));
                        let mut settings = settings;
                        settings.binary = Some(binary);
                        finish_install(&inner, &tx, &paths, &settings, kind, true, None);
                    }
                    Err(message) => {
                        finish_install(&inner, &tx, &paths, &settings, kind, false, Some(message));
                    }
                },
            );
        if let Err(error) = spawned {
            let message = format!("Could not start the download: {error}");
            fail_install(&self.inner, &self.tx, kind, message.clone());
            return Err(message);
        }
        Ok(())
    }

    pub fn set_appearance(&self, appearance: Appearance) {
        self.edit(|c| c.settings.appearance = appearance, CoreEvent::Settings);
    }

    pub fn set_theme(&self, theme: &str) {
        let theme = theme.to_owned();
        self.edit(move |c| c.settings.theme = theme, CoreEvent::Settings);
    }

    pub fn set_start_services(&self, on: bool) {
        self.edit(move |c| c.settings.start_services = on, CoreEvent::Settings);
    }

    pub fn set_check_updates(&self, on: bool) {
        self.edit(move |c| c.settings.check_updates = on, CoreEvent::Settings);
    }

    pub fn set_autostart(&self, kind: ServiceKind, on: bool) {
        self.edit(
            move |c| {
                if let Some(s) = c.services.get_mut(&kind) {
                    s.autostart = on;
                }
            },
            CoreEvent::Service(kind),
        );
    }

    pub fn set_port(&self, kind: ServiceKind, port: u16) -> Result<(), String> {
        if port == 0 {
            return Err("A port has to be between 1 and 65535.".to_owned());
        }
        {
            let inner = lock(&self.inner);
            if inner.runtimes.get(&kind).is_some_and(|r| r.pid.is_some()) {
                return Err("Stop the service before changing its port.".to_owned());
            }
        }
        self.edit(
            move |c| {
                if let Some(s) = c.services.get_mut(&kind) {
                    s.port = port;
                }
            },
            CoreEvent::Service(kind),
        );
        Ok(())
    }

    pub fn set_binary(&self, kind: ServiceKind, binary: Option<String>) {
        let binary = binary
            .map(|b| b.trim().to_owned())
            .filter(|b| !b.is_empty());
        self.edit(
            move |c| {
                if let Some(s) = c.services.get_mut(&kind) {
                    s.binary = binary;
                }
            },
            CoreEvent::Service(kind),
        );
    }

    pub fn add_site(&self, path: &Path) -> Result<Site, String> {
        self.register_site(path, None)
    }

    /// Register a folder on a specific local port. Project creation reserves the port before
    /// writing APP_URL, so the site and the application agree.
    pub fn add_site_with_port(&self, path: &Path, port: u16) -> Result<Site, String> {
        self.register_site(path, Some(port))
    }

    /// Create a Laravel project, provision PHP/Composer/nginx as needed, register it, and start
    /// its local server. Progress is reported as [`CoreEvent::Project`].
    pub fn create_project(&self, request: ProjectRequest) -> Result<(), String> {
        let name = request.name.trim().to_owned();
        if name.is_empty() {
            return Err("Give the project a name.".to_owned());
        }
        let slug = Paths::slug(&name);
        let target = request.parent.join(&slug);
        if target.exists() {
            return Err(format!("{} already exists.", target.display()));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Couldn't create {}: {error}", parent.display()))?;
        }
        let port = {
            let inner = lock(&self.inner);
            next_site_port(&inner.config.sites)
        };
        let kind = request.kind;
        let template = request.template;
        let test_framework = request.test_framework;
        let core = self.clone();
        let inner = Arc::clone(&self.inner);
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new()
            .name(format!("conite-create-{slug}"))
            .spawn(move || {
                let mut stage = |label: &str, percent: Option<f32>| {
                    notify(
                        &inner,
                        &tx,
                        CoreEvent::Project(ProjectEvent::Stage {
                            label: label.to_owned(),
                            progress: percent,
                        }),
                    );
                };
                let outcome = (|| -> Result<ProjectOutcome, String> {
                    let web_port;
                    if kind.is_rust() {
                        stage("Preparing Rust", Some(0.02));
                        let rust = {
                            let mut scaled = |label: &str, percent: Option<f32>| {
                                stage(label, percent.map(|percent| 0.02 + percent * 0.20));
                            };
                            provision::ensure_rust(&core.paths, &mut scaled)?
                        };
                        stage("Preparing nginx", Some(0.24));
                        core.ensure_service_installed(ServiceKind::Nginx, &mut stage)?;
                        core.ensure_nginx_running()?;
                        web_port = core.service_settings(ServiceKind::Nginx).port;
                        stage("Creating the Rust project", Some(0.30));
                        {
                            let mut scaled = |label: &str, percent: Option<f32>| {
                                stage(label, percent.map(|percent| 0.30 + percent * 0.60));
                            };
                            provision::create_rust_project(
                                &core.paths,
                                &rust,
                                &target,
                                &name,
                                kind,
                                &mut scaled,
                            )?;
                        }
                    } else {
                        stage("Preparing PHP", Some(0.02));
                        let php = {
                            let mut scaled = |label: &str, percent: Option<f32>| {
                                stage(label, percent.map(|percent| 0.02 + percent * 0.14));
                            };
                            provision::ensure_php(&core.paths, &mut scaled)?
                        };
                        stage("Preparing Composer", Some(0.17));
                        let composer = {
                            let mut scaled = |label: &str, percent: Option<f32>| {
                                stage(label, percent.map(|percent| 0.17 + percent * 0.07));
                            };
                            provision::ensure_composer(&core.paths, &php, &mut scaled)?
                        };
                        stage("Preparing nginx", Some(0.25));
                        core.ensure_service_installed(ServiceKind::Nginx, &mut stage)?;
                        core.ensure_nginx_running()?;
                        web_port = core.service_settings(ServiceKind::Nginx).port;
                        let provisional_url = format!("http://localhost:{port}");
                        let node = if template.needs_node() {
                            stage("Preparing Node.js", Some(0.27));
                            let mut scaled = |label: &str, percent: Option<f32>| {
                                stage(label, percent.map(|percent| 0.27 + percent * 0.05));
                            };
                            Some(provision::ensure_node(&core.paths, &mut scaled)?)
                        } else {
                            None
                        };
                        stage("Creating the Laravel project", Some(0.32));
                        {
                            let mut scaled = |label: &str, percent: Option<f32>| {
                                stage(label, percent.map(|percent| 0.32 + percent * 0.58));
                            };
                            provision::create_laravel(
                                &core.paths,
                                &php,
                                &composer,
                                &target,
                                &name,
                                &provisional_url,
                                template,
                                test_framework,
                                node.as_ref(),
                                &mut scaled,
                            )?;
                        }
                    }
                    stage("Registering the site", Some(0.94));
                    let site = core.add_site_with_port(&target, port)?;
                    if kind == provision::ProjectKind::Laravel {
                        provision::set_app_url(&target, &site.serve_url(web_port))?;
                    }
                    stage("Starting the local server", Some(0.97));
                    let (served, warning) = match core.serve_site_blocking(site.id) {
                        Ok(url) => (Some(url), None),
                        Err(error) => (None, Some(error)),
                    };
                    Ok(ProjectOutcome {
                        site,
                        url: served,
                        warning,
                    })
                })();
                match outcome {
                    Ok(outcome) => {
                        notify(&inner, &tx, CoreEvent::Project(ProjectEvent::Done(outcome)))
                    }
                    Err(error) => {
                        notify(&inner, &tx, CoreEvent::Project(ProjectEvent::Failed(error)))
                    }
                }
            });
        Ok(())
    }

    fn register_site(&self, path: &Path, requested_port: Option<u16>) -> Result<Site, String> {
        let path = crate::paths::simplify_path(
            std::fs::canonicalize(path).map_err(|e| format!("That folder can't be opened: {e}"))?,
        );
        if !path.is_dir() {
            return Err("Choose a project folder, not a file.".to_owned());
        }
        let mut inner = lock(&self.inner);
        if inner.config.sites.iter().any(|s| s.path == path) {
            return Err("That folder is already in Conite.".to_owned());
        }
        let base = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("site")
            .to_owned();
        let mut name = base.clone();
        let mut n = 2;
        while inner
            .config
            .sites
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&name))
        {
            name = format!("{base} {n}");
            n += 1;
        }
        let mut domain = format!("{}.localhost", Paths::slug(&name));
        let mut suffix = 2;
        while inner
            .config
            .sites
            .iter()
            .any(|s| s.local_domain() == domain)
        {
            domain = format!("{}.localhost", Paths::slug(&format!("{name}-{suffix}")));
            suffix += 1;
        }
        let detection = detect(&path);
        let id = next_site_id(&inner.config.sites);
        let mut site = Site::new(path, name, domain, &detection, id);
        site.port = requested_port.unwrap_or_else(|| next_site_port(&inner.config.sites));
        inner.config.sites.push(site.clone());
        let _ = inner.config.save(&self.paths);
        drop(inner);
        self.notify(CoreEvent::Sites);
        Ok(site)
    }

    pub fn remove_site(&self, id: u64) {
        self.stop_site(id);
        self.edit(move |c| c.sites.retain(|s| s.id != id), CoreEvent::Sites);
        let _ = self.write_site_configs();
        if self.is_running(ServiceKind::Nginx) {
            let _ = self.reload_nginx();
        }
    }

    /// Register every site Herd knows about without touching the project folders. Herd's
    /// .test domains remain available through the .test alias when its DNS layer is still
    /// running; Conite serves the same projects at .localhost.
    pub fn import_herd_sites(&self) -> Result<Vec<Site>, String> {
        let paths = crate::herd::project_paths();
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let existing: BTreeSet<PathBuf> = {
            let inner = lock(&self.inner);
            inner
                .config
                .sites
                .iter()
                .map(|site| site.path.clone())
                .collect()
        };
        let mut imported = Vec::new();
        for path in paths {
            if existing.contains(&path) {
                continue;
            }
            if let Ok(site) = self.add_site(&path) {
                imported.push(site);
            }
        }
        Ok(imported)
    }

    pub fn site_url(&self, site: &Site) -> String {
        site.serve_url(self.service_settings(ServiceKind::Nginx).port)
    }

    /// Switch a site between its .localhost and .test names. The old vhost is replaced, so
    /// the two are never served at the same time.
    pub fn set_site_domain(&self, id: u64, mode: DomainMode) -> Result<(), String> {
        let site = {
            let mut inner = lock(&self.inner);
            let site = inner
                .config
                .sites
                .iter_mut()
                .find(|site| site.id == id)
                .ok_or_else(|| "That project is no longer registered.".to_owned())?;
            if site.domain_mode == mode {
                return Ok(());
            }
            site.domain_mode = mode;
            let site = site.clone();
            let _ = inner.config.save(&self.paths);
            site
        };
        self.write_site_configs()?;
        if self.is_running(ServiceKind::Nginx) {
            self.reload_nginx()?;
        }
        if site.framework == Framework::Laravel {
            let public_url = self.site_url(&site);
            let _ = provision::update_local_app_url(&site.path, &public_url);
        }
        self.notify(CoreEvent::Sites);
        Ok(())
    }

    /// Start a site's PHP server and nginx vhost in the background, then hand the URL back to
    /// the UI. First use may download PHP, so this never blocks the window thread.
    pub fn open_site(&self, id: u64) {
        let core = self.clone();
        let inner = Arc::clone(&self.inner);
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new()
            .name(format!("conite-site-{id}"))
            .spawn(move || {
                let result = core.serve_site_blocking(id);
                notify(&inner, &tx, CoreEvent::SiteOpened { id, result });
            });
    }

    /// The synchronous half of [`Conite::open_site`]. It is also used by project creation.
    pub fn serve_site_blocking(&self, id: u64) -> Result<String, String> {
        let site = {
            let inner = lock(&self.inner);
            inner
                .config
                .sites
                .iter()
                .find(|site| site.id == id)
                .cloned()
                .ok_or_else(|| "That project is no longer registered.".to_owned())?
        };
        if site.port == 0 {
            return Err("That project has no local port yet.".to_owned());
        }
        let php_site = matches!(site.framework, Framework::Laravel | Framework::Php);
        let rust_site = site.framework == Framework::Rust;
        if !php_site && !rust_site && site.framework != Framework::Static {
            return Err(format!(
                "Serving {} projects isn't available yet. Conite can create and serve Laravel, Rust and static projects today.",
                site.framework.name()
            ));
        }

        if rust_site {
            let rust = provision::ensure_rust(&self.paths, &mut |_, _| {})?;
            let existing = {
                let mut inner = lock(&self.inner);
                if let Some(runtime) = inner.site_runtimes.get_mut(&id) {
                    match runtime.child.try_wait() {
                        Ok(Some(_)) => {
                            inner.site_runtimes.remove(&id);
                            None
                        }
                        _ => Some(runtime.php_port),
                    }
                } else {
                    None
                }
            };
            if let Some(port) =
                existing.filter(|port| TcpStream::connect(("127.0.0.1", *port)).is_ok())
            {
                let _ = port;
            } else {
                if let Some(runtime) = lock(&self.inner).site_runtimes.remove(&id) {
                    signal(runtime.pid, true);
                }
                let binary = provision::build_rust(&rust, &site.path, &mut |_, _| {})?;
                let port = free_tcp_port(9100)?;
                let log_path = self.paths.logs_dir.join(format!("site-{id}.log"));
                let log = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&log_path)
                    .map_err(|error| format!("Couldn't open {}: {error}", log_path.display()))?;
                let stderr = log
                    .try_clone()
                    .map_err(|error| format!("Couldn't open the site log: {error}"))?;
                let mut command = Command::new(&binary);
                command
                    .current_dir(&site.path)
                    .env("PORT", port.to_string())
                    .stdin(Stdio::null())
                    .stdout(Stdio::from(log))
                    .stderr(Stdio::from(stderr));
                hide_console(&mut command);
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt as _;
                    command.process_group(0);
                }
                let mut child = command
                    .spawn()
                    .map_err(|error| format!("Couldn't start the Rust server: {error}"))?;
                let pid = child.id();
                if let Err(error) = wait_for_port(port, &mut child) {
                    let _ = child.kill();
                    let tail = log_tail(&log_path, 24);
                    return Err(if tail.is_empty() {
                        error
                    } else {
                        format!("{error}\n{tail}")
                    });
                }
                {
                    let mut inner = lock(&self.inner);
                    inner.site_runtimes.insert(
                        id,
                        SiteRuntime {
                            child,
                            pid,
                            php_port: port,
                        },
                    );
                }
            }
        }

        if php_site {
            let php = provision::ensure_php(&self.paths, &mut |_, _| {})?;
            let existing = {
                let mut inner = lock(&self.inner);
                if let Some(runtime) = inner.site_runtimes.get_mut(&id) {
                    match runtime.child.try_wait() {
                        Ok(Some(_)) => {
                            inner.site_runtimes.remove(&id);
                            None
                        }
                        _ => Some(runtime.php_port),
                    }
                } else {
                    None
                }
            };
            let php_port = match existing {
                Some(port) if TcpStream::connect(("127.0.0.1", port)).is_ok() => port,
                other => {
                    if let Some(runtime) = lock(&self.inner).site_runtimes.remove(&id) {
                        signal(runtime.pid, true);
                    }
                    let _ = other;
                    let port = free_tcp_port(9100)?;
                    let log_path = self.paths.logs_dir.join(format!("site-{id}.log"));
                    let log = fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&log_path)
                        .map_err(|error| {
                            format!("Couldn't open {}: {error}", log_path.display())
                        })?;
                    let stderr = log
                        .try_clone()
                        .map_err(|error| format!("Couldn't open the site log: {error}"))?;
                    let router = site.path.join(
                        "vendor/laravel/framework/src/Illuminate/Foundation/resources/server.php",
                    );
                    let mut command = Command::new(&php.cli);
                    command.arg("-c").arg(&php.ini);
                    let working_dir = if site.framework == Framework::Laravel && router.is_file() {
                        // The same router artisan serve uses, but as a direct child so Windows
                        // never gets a second console window from Symfony Process. Laravel's
                        // router reads getcwd(), so run from public/.
                        command
                            .arg("-S")
                            .arg(format!("127.0.0.1:{port}"))
                            .arg("-t")
                            .arg(site.path.join("public"))
                            .arg(router);
                        site.path.join("public")
                    } else if site.framework == Framework::Laravel {
                        command
                            .arg("artisan")
                            .arg("serve")
                            .arg("--host=127.0.0.1")
                            .arg(format!("--port={port}"));
                        site.path.clone()
                    } else {
                        command
                            .arg("-S")
                            .arg(format!("127.0.0.1:{port}"))
                            .arg("-t")
                            .arg(site_root(&site));
                        site.path.clone()
                    };
                    command
                        .current_dir(working_dir)
                        .env("PHPRC", &php.ini)
                        .stdin(Stdio::null())
                        .stdout(Stdio::from(log))
                        .stderr(Stdio::from(stderr));
                    hide_console(&mut command);
                    #[cfg(unix)]
                    {
                        use std::os::unix::process::CommandExt as _;
                        command.process_group(0);
                    }
                    let mut child = command
                        .spawn()
                        .map_err(|error| format!("Couldn't start PHP: {error}"))?;
                    let pid = child.id();
                    if let Err(error) = wait_for_port(port, &mut child) {
                        let _ = child.kill();
                        let tail = log_tail(&log_path, 24);
                        return Err(if tail.is_empty() {
                            error
                        } else {
                            format!("{error}\n{tail}")
                        });
                    }
                    {
                        let mut inner = lock(&self.inner);
                        inner.site_runtimes.insert(
                            id,
                            SiteRuntime {
                                child,
                                pid,
                                php_port: port,
                            },
                        );
                    }
                    port
                }
            };
            let _ = php_port;
        }

        self.write_site_configs()?;
        self.ensure_nginx_running()?;
        if site.framework == Framework::Laravel {
            let public_url = self.site_url(&site);
            let _ = provision::update_local_app_url(&site.path, &public_url);
        }
        self.notify(CoreEvent::Sites);
        Ok(self.site_url(&site))
    }

    pub fn stop_site(&self, id: u64) {
        let runtime = lock(&self.inner).site_runtimes.remove(&id);
        if let Some(runtime) = runtime {
            signal(runtime.pid, false);
            std::thread::sleep(Duration::from_millis(250));
            signal(runtime.pid, true);
        }
        let _ = self.write_site_configs();
        if self.is_running(ServiceKind::Nginx) {
            let _ = self.reload_nginx();
        }
        self.notify(CoreEvent::Sites);
    }

    fn is_running(&self, kind: ServiceKind) -> bool {
        lock(&self.inner)
            .runtimes
            .get(&kind)
            .is_some_and(|runtime| runtime.pid.is_some())
    }

    /// Write one nginx server block for every project that has a live PHP server (or is static).
    fn write_site_configs(&self) -> Result<(), String> {
        let root = self.paths.service_data(ServiceKind::Nginx).join("nginx");
        let sites_dir = root.join("sites");
        fs::create_dir_all(&sites_dir)
            .map_err(|error| format!("Couldn't create {}: {error}", sites_dir.display()))?;
        if let Ok(entries) = fs::read_dir(&sites_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("site-") && name.ends_with(".conf") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }

        let (sites, runtimes) = {
            let inner = lock(&self.inner);
            (
                inner.config.sites.clone(),
                inner.site_runtimes.keys().copied().collect::<BTreeSet<_>>(),
            )
        };
        for site in &sites {
            let php_port = if site.framework == Framework::Static {
                None
            } else if runtimes.contains(&site.id) {
                lock(&self.inner)
                    .site_runtimes
                    .get(&site.id)
                    .map(|runtime| runtime.php_port)
            } else {
                continue;
            };
            if site.port == 0 {
                continue;
            }
            let config = nginx_site_config(
                site,
                php_port,
                &self.paths.logs_dir,
                self.service_settings(ServiceKind::Nginx).port,
            );
            fs::write(sites_dir.join(format!("site-{}.conf", site.id)), config)
                .map_err(|error| format!("Couldn't write the nginx site: {error}"))?;
        }
        Ok(())
    }

    fn ensure_nginx_running(&self) -> Result<(), String> {
        if resolve_service_binary(&self.paths, &self.service_settings(ServiceKind::Nginx)).is_none()
        {
            self.ensure_service_installed(ServiceKind::Nginx, &mut |_, _| {})?;
        }
        if self.is_running(ServiceKind::Nginx) {
            return self.reload_nginx();
        }
        let port = self.service_settings(ServiceKind::Nginx).port;
        match self.start(ServiceKind::Nginx) {
            Ok(()) => Ok(()),
            Err(error)
                if port != 8080
                    && (error.contains("Port")
                        || error.contains("privileges")
                        || error.contains("administrator")) =>
            {
                self.set_port(ServiceKind::Nginx, 8080)?;
                self.start(ServiceKind::Nginx)
            }
            Err(error) => Err(error),
        }
    }

    fn reload_nginx(&self) -> Result<(), String> {
        let settings = self.service_settings(ServiceKind::Nginx);
        let binary = resolve_service_binary(&self.paths, &settings)
            .ok_or_else(|| "nginx isn't installed.".to_owned())?;
        let root = self.paths.service_data(ServiceKind::Nginx).join("nginx");
        let _ = prepare_nginx(&root, settings.port)?;
        let mut command = Command::new(binary);
        command
            .arg("-p")
            .arg(&root)
            .arg("-c")
            .arg(root.join("nginx.conf"))
            .arg("-s")
            .arg("reload");
        hide_console(&mut command);
        let output = command
            .output()
            .map_err(|error| format!("Couldn't reload nginx: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "nginx couldn't reload its project configs.\n{}",
                String::from_utf8_lossy(&output.stderr)
            ))
        }
    }

    /// Install a service through the same plan the Install dialog uses, then wait for its
    /// executable to appear. Used when creating a project needs nginx without a second click.
    fn ensure_service_installed(
        &self,
        kind: ServiceKind,
        progress: &mut dyn FnMut(&str, Option<f32>),
    ) -> Result<(), String> {
        if resolve_service_binary(&self.paths, &self.service_settings(kind)).is_some() {
            return Ok(());
        }
        progress(&format!("Installing {}", kind.name()), None);
        self.install(kind)?;
        let deadline = Instant::now() + Duration::from_secs(20 * 60);
        loop {
            if resolve_service_binary(&self.paths, &self.service_settings(kind)).is_some() {
                return Ok(());
            }
            if let InstallState::Failed { message } = self.install_state(kind) {
                return Err(message);
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "{} installation didn't finish in time.",
                    kind.name()
                ));
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    pub fn rediscover_sites(&self) {
        let sites = {
            let mut inner = lock(&self.inner);
            for site in &mut inner.config.sites {
                let detection: Detection = detect(&site.path);
                site.framework = detection.framework;
                site.version = detection.version;
            }
            let _ = inner.config.save(&self.paths);
            inner.config.sites.clone()
        };
        let _ = sites;
        self.notify(CoreEvent::Sites);
    }

    pub fn start(&self, kind: ServiceKind) -> Result<(), String> {
        {
            let inner = lock(&self.inner);
            if inner.runtimes.get(&kind).is_some_and(|rt| {
                rt.pid.is_some()
                    || matches!(rt.status, ServiceStatus::Starting | ServiceStatus::Stopping)
            }) {
                return Err(format!("{} is already running.", kind.name()));
            }
        }
        let settings = self.service_settings(kind);
        // Resolve the binary and prepare its config before the port check, so "not installed"
        // keeps its actionable error instead of being masked by a privileged-port failure.
        let (mut command, line, binary) = self.build_command(kind, &settings)?;
        if let Some(problem) = port_problem(settings.port) {
            self.push_log(kind, Stream::Stderr, problem.clone());
            return Err(problem);
        }
        self.push_log(kind, Stream::System, format!("$ {line}"));
        rotate_log(&self.paths.service_log(kind));
        match command.spawn() {
            Ok(mut child) => {
                let pid = child.id();
                if let Some(stdout) = child.stdout.take() {
                    self.attach_reader(kind, Stream::Stdout, stdout);
                }
                if let Some(stderr) = child.stderr.take() {
                    self.attach_reader(kind, Stream::Stderr, stderr);
                }
                {
                    let mut inner = lock(&self.inner);
                    let rt = inner.runtimes.entry(kind).or_insert_with(Runtime::new);
                    rt.child = Some(child);
                    rt.pid = Some(pid);
                    rt.started = Some(Instant::now());
                    rt.stopping = false;
                    rt.status = ServiceStatus::Running { pid };
                }
                self.notify(CoreEvent::Service(kind));
                Ok(())
            }
            Err(err) => {
                let message = format!(
                    "Could not start {} from {}: {err}",
                    kind.name(),
                    binary.display()
                );
                self.push_log(kind, Stream::Stderr, message.clone());
                {
                    let mut inner = lock(&self.inner);
                    let rt = inner.runtimes.entry(kind).or_insert_with(Runtime::new);
                    rt.status = ServiceStatus::Failed {
                        message: message.clone(),
                    };
                    rt.pid = None;
                    rt.child = None;
                }
                self.notify(CoreEvent::Service(kind));
                Err(message)
            }
        }
    }

    pub fn stop(&self, kind: ServiceKind) {
        let pid = {
            let mut inner = lock(&self.inner);
            let Some(rt) = inner.runtimes.get_mut(&kind) else {
                return;
            };
            let Some(pid) = rt.pid else { return };
            rt.stopping = true;
            rt.status = ServiceStatus::Stopping;
            pid
        };
        self.push_log(
            kind,
            Stream::System,
            format!("Stopping {} (pid {pid})", kind.name()),
        );
        self.notify(CoreEvent::Service(kind));
        let inner = Arc::clone(&self.inner);
        std::thread::spawn(move || terminate(inner, kind, pid));
    }

    pub fn start_all(&self) {
        for kind in ServiceKind::ALL {
            let snapshot = self.snapshot().into_iter().find(|s| s.kind == kind);
            if snapshot.is_some_and(|s| {
                s.installed() && s.stopped() && (!s.kind.needs_init() || s.data_ready)
            }) {
                let _ = self.start(kind);
            }
        }
    }

    pub fn start_autostart(&self) {
        let snapshots = self.snapshot();
        for s in snapshots {
            if s.autostart && s.installed() && s.stopped() && (!s.kind.needs_init() || s.data_ready)
            {
                let _ = self.start(s.kind);
            }
        }
    }

    pub fn stop_all(&self) {
        let running: Vec<ServiceKind> = {
            let inner = lock(&self.inner);
            inner
                .runtimes
                .iter()
                .filter(|(_, r)| r.pid.is_some())
                .map(|(k, _)| *k)
                .collect()
        };
        for kind in running {
            self.stop(kind);
        }
    }

    pub fn shutdown(&self) {
        let (pids, site_pids): (Vec<u32>, Vec<u32>) = {
            let inner = lock(&self.inner);
            (
                inner.runtimes.values().filter_map(|r| r.pid).collect(),
                inner.site_runtimes.values().map(|r| r.pid).collect(),
            )
        };
        for pid in pids.iter().chain(site_pids.iter()) {
            signal(*pid, false);
        }
        std::thread::sleep(Duration::from_millis(250));
        for pid in pids.iter().chain(site_pids.iter()) {
            signal(*pid, true);
        }
    }

    pub fn clear_logs(&self, kind: Option<ServiceKind>) {
        {
            let mut inner = lock(&self.inner);
            match kind {
                Some(kind) => {
                    if let Some(lines) = inner.logs.get_mut(&kind) {
                        lines.clear();
                    }
                }
                None => {
                    for lines in inner.logs.values_mut() {
                        lines.clear();
                    }
                }
            }
        }
        self.notify(CoreEvent::LogsCleared(kind));
    }

    /// Check the configured GitHub repository for a newer release, off the UI thread.
    pub fn check_updates(&self, current: &str) {
        let current = current.to_owned();
        let inner = Arc::clone(&self.inner);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = update::check(&current);
            notify(&inner, &tx, CoreEvent::Update(result));
        });
    }

    /// Download, replace and (on Windows) hand off to the release package, off the UI thread.
    pub fn install_update(&self, info: UpdateInfo) {
        let inner = Arc::clone(&self.inner);
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new()
            .name("conite-update".to_owned())
            .spawn(move || {
                let mut reported = 0u64;
                let result = update::install(&info, &mut |downloaded, total| {
                    let finished = total.is_some_and(|total| downloaded >= total);
                    if downloaded == 0
                        || finished
                        || downloaded.saturating_sub(reported) >= 128 * 1024
                    {
                        reported = downloaded;
                        notify(&inner, &tx, CoreEvent::UpdateProgress { downloaded, total });
                    }
                });
                notify(&inner, &tx, CoreEvent::UpdateInstalled(result));
            });
    }

    pub fn refresh_runtimes(&self) {
        let tx = self.tx.clone();
        let inner = Arc::clone(&self.inner);
        let paths = self.paths.clone();
        std::thread::spawn(move || {
            let runtimes = probe_runtimes_at(&paths);
            notify(&inner, &tx, CoreEvent::Runtimes(runtimes));
        });
    }

    /// Initialize a database's data directory in the background. Services that need no data
    /// directory report success immediately.
    pub fn initialize(&self, kind: ServiceKind) -> Result<(), String> {
        if !kind.needs_init() {
            return Ok(());
        }
        if data_ready(kind, &self.paths.service_data(kind)) {
            return Ok(());
        }
        let settings = self.service_settings(kind);
        let binary = resolve_service_binary(&self.paths, &settings).ok_or_else(|| {
            format!(
                "{} isn't installed, so there's nothing to initialize yet.",
                kind.name()
            )
        })?;
        {
            let inner = lock(&self.inner);
            if inner.runtimes.get(&kind).is_some_and(|r| r.pid.is_some()) {
                return Err("Stop the service before initializing its data directory.".to_owned());
            }
        }
        {
            let mut inner = lock(&self.inner);
            let rt = inner.runtimes.entry(kind).or_insert_with(Runtime::new);
            rt.status = ServiceStatus::Starting;
        }
        self.push_log(
            kind,
            Stream::System,
            format!("Initializing the {} data directory", kind.name()),
        );
        self.notify(CoreEvent::Service(kind));

        let paths = self.paths.clone();
        let inner = Arc::clone(&self.inner);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let data = paths.service_data(kind);
            // A previous failed first start can leave a half-written data directory that both
            // initializers refuse to touch. It was never usable, so move it aside (never delete)
            // and let the engine initialize a fresh one.
            if !data_ready(kind, &data) && has_entries(&data) {
                let stamp = Local::now().format("%Y%m%d-%H%M%S");
                let backup = data.with_file_name(format!("{}-unfinished-{stamp}", kind.slug()));
                if std::fs::rename(&data, &backup).is_ok() {
                    record_log(
                        &inner,
                        &tx,
                        kind,
                        Stream::System,
                        format!(
                            "Moved an incomplete data directory to {} before re-initializing.",
                            backup.display()
                        ),
                    );
                }
            }
            let _ = std::fs::create_dir_all(&data);
            let result = match kind {
                ServiceKind::Mysql => init_mysql(&binary, &data),
                ServiceKind::Postgres => init_postgres(&binary, &data),
                _ => Ok(String::new()),
            };

            let (ok, output) = match result {
                Ok(out) => (true, out),
                Err(err) => (false, err),
            };
            for line in output.lines().filter(|l| !l.trim().is_empty()).take(80) {
                record_log(&inner, &tx, kind, Stream::System, line.trim().to_owned());
            }

            {
                let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
                let rt = guard.runtimes.entry(kind).or_insert_with(Runtime::new);
                rt.pid = None;
                rt.child = None;
                rt.started = None;
                rt.status = if ok {
                    ServiceStatus::Stopped
                } else {
                    ServiceStatus::Failed {
                        message: format!("{} initialization failed.", kind.name()),
                    }
                };
            }
            let message = if ok {
                format!("{} is ready to start.", kind.name())
            } else {
                format!(
                    "{} could not be initialized. Check the service log.",
                    kind.name()
                )
            };
            notify(&inner, &tx, CoreEvent::Service(kind));
            notify(
                &inner,
                &tx,
                CoreEvent::Toast {
                    message,
                    error: !ok,
                },
            );
        });
        Ok(())
    }

    // Internals -------------------------------------------------------------

    fn edit(&self, change: impl FnOnce(&mut Config), event: CoreEvent) {
        {
            let mut inner = lock(&self.inner);
            change(&mut inner.config);
            let _ = inner.config.save(&self.paths);
        }
        self.notify(event);
    }

    fn notify(&self, event: CoreEvent) {
        notify(&self.inner, &self.tx, event);
    }

    fn push_log(&self, kind: ServiceKind, stream: Stream, text: impl Into<String>) {
        record_log(&self.inner, &self.tx, kind, stream, text.into());
    }

    fn attach_reader<R: Read + Send + 'static>(
        &self,
        kind: ServiceKind,
        stream: Stream,
        reader: R,
    ) {
        let inner = Arc::clone(&self.inner);
        let tx = self.tx.clone();
        let log_path = self.paths.service_log(kind);
        let _ = std::thread::Builder::new()
            .name(format!("conite-log-{}-{}", kind.slug(), stream.label()))
            .spawn(move || {
                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&log_path)
                    .ok();
                for line in BufReader::new(reader).lines() {
                    let Ok(text) = line else { break };
                    let text = strip_ansi(&text);
                    if text.trim().is_empty() {
                        continue;
                    }
                    let at = Local::now();
                    if let Some(file) = file.as_mut() {
                        // One write per line: stdout and stderr share the file in append mode, and
                        // formatting straight into it let the two threads interleave fragments.
                        let record = format!(
                            "{} [{}] {}\n",
                            at.format("%Y-%m-%d %H:%M:%S"),
                            stream.label(),
                            text
                        );
                        let _ = file.write_all(record.as_bytes());
                    }
                    let line = LogLine {
                        at,
                        service: kind,
                        stream,
                        text,
                    };
                    let waker = {
                        let mut guard = lock(&inner);
                        let lines = guard.logs.entry(kind).or_default();
                        lines.push_back(line.clone());
                        while lines.len() > 2000 {
                            lines.pop_front();
                        }
                        guard.waker.clone()
                    };
                    let _ = tx.send(CoreEvent::Log(line));
                    if let Some(wake) = waker {
                        wake();
                    }
                }
            });
    }

    fn build_command(
        &self,
        kind: ServiceKind,
        settings: &ServiceSettings,
    ) -> Result<(Command, String, PathBuf), String> {
        let binary = resolve_service_binary(&self.paths, settings).ok_or_else(|| {
            format!("{} isn't installed. Install it with your package manager, or point Conite at a binary in service settings.", kind.name())
        })?;
        let data = self.paths.service_data(kind);
        let run = self.paths.service_run(kind);
        let _ = std::fs::create_dir_all(&data);
        let _ = std::fs::create_dir_all(&run);

        let args: Vec<String> = match kind {
            ServiceKind::Mysql => {
                if !mysql_ready(&data) {
                    return Err("The MySQL data directory is empty. Open service settings and choose Initialize first.".to_owned());
                }
                let mut args = Vec::new();
                if let Some(basedir) = binary_basedir(&binary) {
                    args.push(format!("--basedir={}", Paths::unix_style(&basedir)));
                }
                args.extend([
                    format!("--datadir={}", Paths::unix_style(&data)),
                    format!("--port={}", settings.port),
                    format!("--socket={}", Paths::unix_style(&run.join("mysql.sock"))),
                    format!("--pid-file={}", Paths::unix_style(&run.join("mysql.pid"))),
                    "--bind-address=127.0.0.1".to_owned(),
                ]);
                #[cfg(windows)]
                args.push("--console".to_owned());
                args
            }
            ServiceKind::Postgres => {
                if !postgres_ready(&data) {
                    return Err("The PostgreSQL data directory is empty. Open service settings and choose Initialize first.".to_owned());
                }
                vec![
                    "-D".to_owned(),
                    Paths::unix_style(&data),
                    "-p".to_owned(),
                    settings.port.to_string(),
                    "-k".to_owned(),
                    Paths::unix_style(&run),
                    "-c".to_owned(),
                    "listen_addresses=127.0.0.1".to_owned(),
                ]
            }
            ServiceKind::Redis => vec![
                "--port".to_owned(),
                settings.port.to_string(),
                "--bind".to_owned(),
                "127.0.0.1".to_owned(),
                "--dir".to_owned(),
                Paths::unix_style(&data),
                "--appendonly".to_owned(),
                "no".to_owned(),
                "--save".to_owned(),
                String::new(),
            ],
            ServiceKind::Nginx => {
                let root = data.join("nginx");
                let conf = prepare_nginx(&root, settings.port)?;
                vec![
                    "-p".to_owned(),
                    Paths::unix_style(&root),
                    "-c".to_owned(),
                    Paths::unix_style(&conf),
                    "-g".to_owned(),
                    "daemon off;".to_owned(),
                ]
            }
            ServiceKind::Apache => {
                let root = data.join("apache");
                let conf = prepare_apache(&binary, &root, settings.port, &run)?;
                vec![
                    "-DFOREGROUND".to_owned(),
                    "-f".to_owned(),
                    Paths::unix_style(&conf),
                ]
            }
        };

        let mut command = Command::new(&binary);
        command.args(&args);
        for extra in &settings.extra_args {
            command.arg(extra);
        }
        command.current_dir(&data);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_console(&mut command);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            command.process_group(0);
        }
        let line = format!("{} {}", binary.display(), args.join(" "));
        Ok((command, line, binary))
    }
}

fn next_site_id(sites: &[Site]) -> u64 {
    sites
        .iter()
        .map(|site| site.id)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// Older builds minted ids from the clock and the list length, so removing a site and adding
/// another in the same second could give two projects the same id. Ids key the runtime map and
/// the per-site nginx file, so a collision made one site's vhost overwrite the other's. Give the
/// duplicate a fresh id above every existing one when the config is opened.
fn assign_site_ids(sites: &mut [Site]) -> bool {
    let mut used = BTreeSet::new();
    let mut next = next_site_id(sites);
    let mut changed = false;
    for site in sites.iter_mut() {
        if site.id != 0 && used.insert(site.id) {
            continue;
        }
        while used.contains(&next) {
            next = next.saturating_add(1);
        }
        site.id = next;
        used.insert(next);
        next = next.saturating_add(1);
        changed = true;
    }
    changed
}

/// Assign stable ports to sites created before ports existed. Ports are loopback-only and start
/// above the privileged range so serving works without elevation on every platform.
fn assign_site_ports(sites: &mut [Site]) -> bool {
    let mut used: BTreeSet<u16> = sites
        .iter()
        .filter(|site| site.port != 0)
        .map(|site| site.port)
        .collect();
    let mut changed = false;
    for site in sites.iter_mut().filter(|site| site.port == 0) {
        site.port = next_free_port(&used, 8100);
        used.insert(site.port);
        changed = true;
    }
    changed
}

fn next_site_port(sites: &[Site]) -> u16 {
    let used: BTreeSet<u16> = sites
        .iter()
        .filter(|site| site.port != 0)
        .map(|site| site.port)
        .collect();
    next_free_port(&used, 8100)
}

fn next_free_port(used: &BTreeSet<u16>, start: u16) -> u16 {
    for port in start..start.saturating_add(900) {
        if !used.contains(&port) && TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    18000
}

fn free_tcp_port(start: u16) -> Result<u16, String> {
    for port in start..start.saturating_add(500) {
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return Ok(port);
        }
    }
    Err("No free PHP port is available.".to_owned())
}

fn site_root(site: &Site) -> PathBuf {
    let public = site.path.join("public");
    if public.is_dir() {
        public
    } else {
        site.path.clone()
    }
}

fn nginx_site_config(site: &Site, php_port: Option<u16>, logs_dir: &Path, web_port: u16) -> String {
    let mut config = nginx_server_block(site, php_port, logs_dir, site.port, None, "_");
    config.push('\n');
    config.push_str(&nginx_server_block(
        site,
        php_port,
        logs_dir,
        web_port,
        Some(web_port),
        &site.serve_domain(),
    ));
    config
}

fn nginx_server_block(
    site: &Site,
    php_port: Option<u16>,
    logs_dir: &Path,
    ipv4_port: u16,
    ipv6_port: Option<u16>,
    server_name: &str,
) -> String {
    let root = Paths::unix_style(&site_root(site));
    let access = Paths::unix_style(&logs_dir.join(format!("site-{}.access.log", site.id)));
    let error = Paths::unix_style(&logs_dir.join(format!("site-{}.error.log", site.id)));
    let mut listens = format!("    listen 127.0.0.1:{ipv4_port};\n");
    if let Some(ipv6_port) = ipv6_port {
        listens.push_str(&format!("    listen [::1]:{ipv6_port};\n"));
    }
    let template = if php_port.is_some() {
        r#"server {
__LISTENS__    server_name __SERVER_NAME__;
    root "__ROOT__";
    index index.php index.html;
    client_max_body_size 128m;

    location / {
        proxy_pass http://127.0.0.1:__PHP_PORT__;
        proxy_http_version 1.1;
        proxy_set_header Host $http_host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Forwarded-Host $http_host;
        proxy_set_header X-Forwarded-Port $server_port;
        proxy_read_timeout 300s;
        proxy_buffering off;
    }

    access_log "__ACCESS__";
    error_log "__ERROR__" warn;
}
"#
    } else {
        r#"server {
__LISTENS__    server_name __SERVER_NAME__;
    root "__ROOT__";
    index index.html index.htm;

    location / {
        try_files $uri $uri/ =404;
    }

    access_log "__ACCESS__";
    error_log "__ERROR__" warn;
}
"#
    };
    template
        .replace("__LISTENS__", &listens)
        .replace("__SERVER_NAME__", server_name)
        .replace("__ROOT__", &root)
        .replace("__PHP_PORT__", &php_port.unwrap_or(0).to_string())
        .replace("__ACCESS__", &access)
        .replace("__ERROR__", &error)
}

fn wait_for_port(port: u16, child: &mut Child) -> Result<(), String> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        if TcpStream::connect_timeout(&address, Duration::from_millis(250)).is_ok() {
            return Ok(());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return Err(format!("The PHP server exited with {status}."));
            }
            Ok(None) => {}
            Err(error) => return Err(format!("Couldn't check the PHP server: {error}")),
        }
        if Instant::now() >= deadline {
            return Err("The PHP server didn't start in time.".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn log_tail(path: &Path, limit: usize) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines
        .iter()
        .skip(lines.len().saturating_sub(limit))
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
}
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn notify(inner: &Arc<Mutex<Inner>>, tx: &Sender<CoreEvent>, event: CoreEvent) {
    let waker = lock(inner).waker.clone();
    let _ = tx.send(event);
    if let Some(wake) = waker {
        wake();
    }
}

fn record_log(
    inner: &Arc<Mutex<Inner>>,
    tx: &Sender<CoreEvent>,
    kind: ServiceKind,
    stream: Stream,
    text: String,
) {
    let line = LogLine {
        at: Local::now(),
        service: kind,
        stream,
        text,
    };
    let waker = {
        let mut guard = lock(inner);
        let lines = guard.logs.entry(kind).or_default();
        lines.push_back(line.clone());
        while lines.len() > 2000 {
            lines.pop_front();
        }
        guard.waker.clone()
    };
    let _ = tx.send(CoreEvent::Log(line));
    if let Some(wake) = waker {
        wake();
    }
}

fn spawn_install_reader<R: Read + Send + 'static>(
    inner: Arc<Mutex<Inner>>,
    tx: Sender<CoreEvent>,
    kind: ServiceKind,
    reader: R,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        for line in BufReader::new(reader).lines() {
            let Ok(text) = line else { break };
            let text = strip_ansi(&text);
            if text.trim().is_empty() {
                continue;
            }
            let waker = {
                let mut guard = lock(&inner);
                let runtime = guard
                    .installs
                    .entry(kind)
                    .or_insert_with(InstallRuntime::new);
                runtime.lines.push_back(text);
                while runtime.lines.len() > 300 {
                    runtime.lines.pop_front();
                }
                guard.waker.clone()
            };
            let _ = tx.send(CoreEvent::InstallLine(kind));
            if let Some(wake) = waker {
                wake();
            }
        }
    })
}

/// Download, verify and extract one official service archive. Returns the executable to run.
fn fetch_service(
    kind: ServiceKind,
    paths: &Paths,
    spec: &DownloadSpec,
    inner: &Arc<Mutex<Inner>>,
    tx: &Sender<CoreEvent>,
) -> Result<PathBuf, String> {
    let downloads = paths.data_dir.join("downloads");
    fs::create_dir_all(&downloads)
        .map_err(|error| format!("Couldn't create {}: {error}", downloads.display()))?;
    let archive = downloads.join(&spec.file);
    record_install_line(
        inner,
        tx,
        kind,
        format!(
            "Downloading {} {} from the vendor…",
            kind.name(),
            spec.version
        ),
    );

    let mut bucket = u64::MAX;
    let mut last_bytes = 0u64;
    update::download(&spec.url, &archive, &mut |done, total| {
        let report = match total.filter(|total| *total > 0) {
            Some(total) => {
                let percent = done.saturating_mul(100) / total;
                let next = bucket == u64::MAX || percent / 10 != bucket / 10 || done >= total;
                if next {
                    bucket = percent;
                }
                next.then(|| {
                    format!(
                        "{} of {} ({}%)",
                        human_size(done),
                        human_size(total),
                        percent
                    )
                })
            }
            None => {
                let next =
                    bucket == u64::MAX || done.saturating_sub(last_bytes) >= 16 * 1024 * 1024;
                if next {
                    last_bytes = done;
                    bucket = 0;
                }
                next.then(|| human_size(done))
            }
        };
        if let Some(report) = report {
            record_install_line(inner, tx, kind, report);
        }
    })
    .inspect_err(|_| {
        let _ = fs::remove_file(&archive);
    })?;

    record_install_line(
        inner,
        tx,
        kind,
        "Verifying and extracting the archive…".to_owned(),
    );
    let staging = paths.bin_dir.join(format!(
        ".{}-{}-staging-{}",
        kind.slug(),
        spec.version,
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&staging);
    if let Err(error) = crate::archive::extract_zip(&archive, &staging) {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(&archive);
        return Err(error);
    }
    let found = find_binary_in(&staging, kind.binaries()).ok_or_else(|| {
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(&archive);
        format!(
            "The downloaded archive didn't contain {}.",
            kind.binaries()
                .first()
                .copied()
                .unwrap_or("the service executable")
        )
    })?;
    let relative = found
        .strip_prefix(&staging)
        .map(Path::to_path_buf)
        .unwrap_or_else(|_| {
            PathBuf::from(
                found
                    .file_name()
                    .unwrap_or_else(|| std::ffi::OsStr::new("service")),
            )
        });

    let destination = paths
        .bin_dir
        .join(format!("{}-{}", kind.slug(), spec.version));
    let displaced = if destination.exists() {
        let old = paths.bin_dir.join(format!(
            ".{}-{}-old-{}",
            kind.slug(),
            spec.version,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&old);
        fs::rename(&destination, &old).map_err(|error| {
            let _ = fs::remove_dir_all(&staging);
            format!(
                "Couldn't replace the previous {} install: {error}",
                kind.name()
            )
        })?;
        Some(old)
    } else {
        None
    };
    if let Err(error) = fs::rename(&staging, &destination) {
        if let Some(old) = &displaced {
            let _ = fs::rename(old, &destination);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "Couldn't move the new {} install into place: {error}",
            kind.name()
        ));
    }
    if let Some(old) = displaced {
        let _ = fs::remove_dir_all(old);
    }
    let _ = fs::remove_file(&archive);

    let installed = destination.join(relative);
    if !installed.is_file() {
        return Err(format!(
            "The new {} install is missing {}.",
            kind.name(),
            installed.display()
        ));
    }
    Ok(installed)
}

fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn finish_install(
    inner: &Arc<Mutex<Inner>>,
    tx: &Sender<CoreEvent>,
    paths: &Paths,
    settings: &ServiceSettings,
    kind: ServiceKind,
    ok: bool,
    message: Option<String>,
) {
    // The binary is the source of truth: a package manager can report an error after it has
    // already put the executable in place, and a terminal closes before we can ask it.
    let found = resolve_service_binary(paths, settings).is_some();
    let state = if found {
        InstallState::Done
    } else {
        let reason = message.clone().unwrap_or_else(|| {
            format!(
                "The installer finished, but {} still wasn't found on PATH. Set the binary in service settings.",
                kind.name()
            )
        });
        InstallState::Failed { message: reason }
    };
    let line = match &state {
        InstallState::Done => format!("{} is installed and ready.", kind.name()),
        InstallState::Failed { message } => message.clone(),
        _ => String::new(),
    };
    if !ok && found {
        // Keep the warning visible even though the binary is there.
        if let Some(warning) = message {
            record_install_line(inner, tx, kind, warning);
        }
    }
    {
        let mut guard = lock(inner);
        let runtime = guard
            .installs
            .entry(kind)
            .or_insert_with(InstallRuntime::new);
        runtime.state = state;
        if !line.is_empty() {
            runtime.lines.push_back(line);
            while runtime.lines.len() > 300 {
                runtime.lines.pop_front();
            }
        }
    }
    notify(inner, tx, CoreEvent::Install(kind));
    notify(inner, tx, CoreEvent::Service(kind));
}

fn fail_install(
    inner: &Arc<Mutex<Inner>>,
    tx: &Sender<CoreEvent>,
    kind: ServiceKind,
    message: String,
) {
    {
        let mut guard = lock(inner);
        let runtime = guard
            .installs
            .entry(kind)
            .or_insert_with(InstallRuntime::new);
        runtime.state = InstallState::Failed {
            message: message.clone(),
        };
        runtime.lines.push_back(message);
        while runtime.lines.len() > 300 {
            runtime.lines.pop_front();
        }
    }
    notify(inner, tx, CoreEvent::Install(kind));
    notify(inner, tx, CoreEvent::Service(kind));
}

fn record_install_line(
    inner: &Arc<Mutex<Inner>>,
    tx: &Sender<CoreEvent>,
    kind: ServiceKind,
    text: String,
) {
    let waker = {
        let mut guard = lock(inner);
        let runtime = guard
            .installs
            .entry(kind)
            .or_insert_with(InstallRuntime::new);
        runtime.lines.push_back(text);
        while runtime.lines.len() > 300 {
            runtime.lines.pop_front();
        }
        guard.waker.clone()
    };
    let _ = tx.send(CoreEvent::InstallLine(kind));
    if let Some(wake) = waker {
        wake();
    }
}

fn exit_label(status: std::process::ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => "a signal".to_owned(),
    }
}

/// Service and package-manager output often carries terminal colours and carriage returns.
/// Strip both so the Logs page and install transcript stay readable.
fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some('[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if next == '\x07' {
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

fn spawn_monitor(inner: Arc<Mutex<Inner>>, tx: Sender<CoreEvent>) {
    let _ = std::thread::Builder::new()
        .name("conite-monitor".to_owned())
        .spawn(move || {
            let mut sampler = sysinfo::System::new().ok();
            let mut last_sample = Instant::now();
            let mut sampled_any = false;
            loop {
                std::thread::sleep(Duration::from_millis(300));
                let mut changed = Vec::new();
                let mut lines = Vec::new();
                {
                    let mut guard = lock(&inner);
                    for (kind, runtime) in guard.runtimes.iter_mut() {
                        let Some(child) = runtime.child.as_mut() else {
                            continue;
                        };
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                let stopping = runtime.stopping;
                                runtime.child = None;
                                runtime.pid = None;
                                runtime.started = None;
                                runtime.stopping = false;
                                if stopping {
                                    runtime.status = ServiceStatus::Stopped;
                                    lines.push((*kind, format!("{} stopped.", kind.name())));
                                } else if status.success() {
                                    runtime.status = ServiceStatus::Failed {
                                        message: "The process exited unexpectedly.".to_owned(),
                                    };
                                    lines.push((
                                        *kind,
                                        format!("{} exited with status 0.", kind.name()),
                                    ));
                                } else {
                                    let code = status
                                        .code()
                                        .map(|c| c.to_string())
                                        .unwrap_or_else(|| "signal".to_owned());
                                    runtime.status = ServiceStatus::Failed {
                                        message: format!("Exited with {code}."),
                                    };
                                    lines.push((
                                        *kind,
                                        format!("{} exited with status {code}.", kind.name()),
                                    ));
                                }
                                changed.push(*kind);
                            }
                            Ok(None) => {}
                            Err(err) => {
                                runtime.child = None;
                                runtime.pid = None;
                                runtime.started = None;
                                runtime.status = ServiceStatus::Failed {
                                    message: format!("Lost track of the process: {err}"),
                                };
                                changed.push(*kind);
                            }
                        }
                    }
                }
                for (kind, text) in lines {
                    record_log(&inner, &tx, kind, Stream::System, text);
                }
                if !changed.is_empty() {
                    for kind in changed {
                        notify(&inner, &tx, CoreEvent::Service(kind));
                    }
                }

                let mut dead_sites = Vec::new();
                {
                    let mut guard = lock(&inner);
                    for (id, runtime) in guard.site_runtimes.iter_mut() {
                        if let Ok(Some(_)) = runtime.child.try_wait() {
                            dead_sites.push(*id);
                        }
                    }
                    for id in &dead_sites {
                        guard.site_runtimes.remove(id);
                    }
                }
                if !dead_sites.is_empty() {
                    notify(&inner, &tx, CoreEvent::Sites);
                }

                if last_sample.elapsed() >= Duration::from_secs(2) {
                    let services: Vec<(ServiceKind, u32)> = {
                        let guard = lock(&inner);
                        guard
                            .runtimes
                            .iter()
                            .filter_map(|(kind, runtime)| runtime.pid.map(|pid| (*kind, pid)))
                            .collect()
                    };
                    if services.is_empty() {
                        if sampled_any {
                            notify(
                                &inner,
                                &tx,
                                CoreEvent::Resources(ResourceSnapshot::default()),
                            );
                            sampled_any = false;
                        }
                    } else if let Some(sampler) = sampler.as_mut() {
                        let snapshot = resources::sample(sampler, &services);
                        notify(&inner, &tx, CoreEvent::Resources(snapshot));
                        sampled_any = true;
                    }
                    last_sample = Instant::now();
                }
            }
        });
}

/// A listening port we can't take is almost always another copy of the service (including one a
/// distro package started during install). Say that instead of letting the child fail obscurely.
fn port_problem(port: u16) -> Option<String> {
    match std::net::TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => {
            drop(listener);
            None
        }
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => Some(format!(
            "Port {port} is already in use. Stop the service using it, or choose another port in service settings."
        )),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => Some(format!(
            "Port {port} needs administrator privileges on this system. Choose a port above 1024 in service settings."
        )),
        Err(_) => None,
    }
}

fn mysql_ready(data: &Path) -> bool {
    let marker = ["ibdata1", "ib_logfile0", "aria_log_control", "mysql.ibd"]
        .iter()
        .any(|file| data.join(file).is_file());
    let mysql_has_files = std::fs::read_dir(data.join("mysql"))
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false);
    marker && mysql_has_files
}

fn postgres_ready(data: &Path) -> bool {
    data.join("PG_VERSION").is_file()
}

fn has_entries(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false)
}

/// The install root MySQL expects beside its bin folder. Passing it explicitly matters for the
/// managed Windows archive, where the working directory is Conite's data folder, not the vendor's.
fn binary_basedir(binary: &Path) -> Option<PathBuf> {
    binary
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
}

fn data_ready(kind: ServiceKind, data: &Path) -> bool {
    match kind {
        ServiceKind::Mysql => mysql_ready(data),
        ServiceKind::Postgres => postgres_ready(data),
        _ => true,
    }
}

fn init_mysql(binary: &Path, data: &Path) -> Result<String, String> {
    // A failed earlier attempt can leave an empty mysql/ directory, which makes both
    // initializers refuse to run. Remove it only when it is empty; never delete data.
    let _ = std::fs::remove_dir(data.join("mysql"));
    let name = binary
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let basedir = binary_basedir(binary);
    let output = if name.contains("maria") {
        let installer = find_near(binary, "mariadb-install-db")
            .or_else(|| find_near(binary, "mysql_install_db"))
            .ok_or_else(|| "mariadb-install-db was not found beside mariadbd.".to_owned())?;
        let mut command = Command::new(installer);
        command
            .arg(format!("--datadir={}", Paths::unix_style(data)))
            .arg("--auth-root-authentication-method=normal")
            .arg("--skip-test-db");
        if let Some(basedir) = &basedir {
            command.arg(format!("--basedir={}", Paths::unix_style(basedir)));
        }
        hide_console(&mut command);
        command.output()
    } else {
        let mut command = Command::new(binary);
        command.arg(format!("--datadir={}", Paths::unix_style(data)));
        if let Some(basedir) = &basedir {
            command.arg(format!("--basedir={}", Paths::unix_style(basedir)));
        }
        command.arg("--initialize-insecure");
        hide_console(&mut command);
        command.output()
    }
    .map_err(|e| format!("Could not run the MySQL initializer: {e}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.status.success() {
        Ok(text)
    } else {
        Err(if text.trim().is_empty() {
            "The MySQL initializer failed.".to_owned()
        } else {
            text
        })
    }
}

fn init_postgres(binary: &Path, data: &Path) -> Result<String, String> {
    let initdb = find_near(binary, "initdb")
        .ok_or_else(|| "initdb was not found beside postgres.".to_owned())?;
    let mut command = Command::new(initdb);
    command
        .arg("-D")
        .arg(data)
        .arg("-U")
        .arg("postgres")
        .arg("-A")
        .arg("trust")
        .arg("-E")
        .arg("UTF8")
        .arg("--locale=C");
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|e| format!("Could not run initdb: {e}"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if output.status.success() {
        Ok(text)
    } else {
        Err(if text.trim().is_empty() {
            "initdb failed.".to_owned()
        } else {
            text
        })
    }
}

fn prepare_nginx(root: &Path, port: u16) -> Result<PathBuf, String> {
    for dir in [
        "sites",
        "logs",
        "html",
        "tmp/client_body",
        "tmp/proxy",
        "tmp/fastcgi",
        "tmp/uwsgi",
        "tmp/scgi",
    ] {
        std::fs::create_dir_all(root.join(dir)).map_err(|e| e.to_string())?;
    }
    let logs = Paths::unix_style(&root.join("logs"));
    let sites = Paths::unix_style(&root.join("sites"));
    let html = Paths::unix_style(&root.join("html"));
    let tmp = Paths::unix_style(&root.join("tmp"));
    let welcome = root.join("html/index.html");
    if !welcome.exists() {
        let _ = std::fs::write(
            &welcome,
            "<!doctype html><meta charset=\"utf-8\"><title>Conite</title>\n<body style=\"font: 15px system-ui; display:grid; place-items:center; height:100vh; margin:0; background:#fafafa; color:#171717\">\n<main style=\"text-align:center\"><h1 style=\"font-weight:600\">No site is serving this address</h1><p style=\"color:#6f6f6f\">Start the site in Conite, or add a project to take it over.</p></main></body>\n",
        );
    }
    let conf = format!(
        "worker_processes 1;\n\
         pid \"{logs}/nginx.pid\";\n\
         error_log \"{logs}/error.log\" info;\n\
         events {{ worker_connections 1024; }}\n\
         http {{\n\
           server_names_hash_bucket_size 128;\n\
           server_names_hash_max_size 1024;\n\
           include \"{sites}/*.conf\";\n\
           default_type application/octet-stream;\n\
           access_log \"{logs}/access.log\";\n\
           sendfile on;\n\
           keepalive_timeout 65;\n\
           client_body_temp_path \"{tmp}/client_body\";\n\
           proxy_temp_path \"{tmp}/proxy\";\n\
           fastcgi_temp_path \"{tmp}/fastcgi\";\n\
           uwsgi_temp_path \"{tmp}/uwsgi\";\n\
           scgi_temp_path \"{tmp}/scgi\";\n\
           types {{ text/html html htm; text/css css; application/javascript js mjs; application/json json; image/svg+xml svg; image/png png; image/jpeg jpg jpeg; image/webp webp; font/woff2 woff2; font/ttf ttf; }}\n\
           server {{\n\
             listen 127.0.0.1:{port} default_server;\n\
             listen [::1]:{port} default_server;\n\
             server_name localhost;\n\
             root \"{html}\";\n\
             index index.html;\n\
             location / {{ try_files $uri $uri/ =404; }}\n\
           }}\n\
         }}\n"
    );
    let conf_path = root.join("nginx.conf");
    std::fs::write(&conf_path, conf).map_err(|e| e.to_string())?;
    Ok(conf_path)
}

fn prepare_apache(binary: &Path, root: &Path, port: u16, run: &Path) -> Result<PathBuf, String> {
    for dir in ["conf", "logs", "htdocs", "sites"] {
        std::fs::create_dir_all(root.join(dir)).map_err(|e| e.to_string())?;
    }
    let modules = module_dir(binary);
    let mut conf = String::new();
    conf.push_str(&format!("ServerRoot \"{}\"\n", Paths::unix_style(root)));
    conf.push_str(&format!(
        "PidFile \"{}\"\n",
        Paths::unix_style(&run.join("httpd.pid"))
    ));
    conf.push_str(&format!("Listen {port}\nServerName localhost\n"));
    if let Some(modules) = &modules {
        let m = |name: &str| modules.join(name);
        let mut load = |module: &str| {
            for name in [format!("mod_{module}.so"), format!("lib{module}.so")] {
                let path = m(&name);
                if path.is_file() {
                    conf.push_str(&format!(
                        "LoadModule {module}_module \"{}\"\n",
                        Paths::unix_style(&path)
                    ));
                    return;
                }
            }
        };
        for module in [
            "unixd",
            "authz_core",
            "authz_host",
            "mime",
            "log_config",
            "dir",
            "alias",
        ] {
            load(module);
        }
        if m("mod_mpm_event.so").is_file() {
            load("mpm_event");
        } else {
            load("mpm_prefork");
        }
    }
    conf.push_str(&format!(
        "ErrorLog \"{}\"\n",
        Paths::unix_style(&root.join("logs/error.log"))
    ));
    conf.push_str("LogLevel warn\n");
    conf.push_str(&format!(
        "DocumentRoot \"{}\"\n",
        Paths::unix_style(&root.join("htdocs"))
    ));
    conf.push_str(&format!(
        "<Directory \"{}\"\n  Options Indexes FollowSymLinks\n  AllowOverride All\n  Require all granted\n</Directory>\n",
        Paths::unix_style(&root.join("htdocs"))
    ));
    conf.push_str(&format!(
        "IncludeOptional \"{}/sites/*.conf\"\n",
        Paths::unix_style(root)
    ));
    let path = root.join("conf/httpd.conf");
    std::fs::write(&path, conf).map_err(|e| e.to_string())?;
    Ok(path)
}

fn module_dir(binary: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(parent) = binary.parent() {
        candidates.push(parent.join("modules"));
        candidates.push(parent.join("../modules"));
        candidates.push(parent.join("../lib/httpd/modules"));
    }
    candidates.push(PathBuf::from("/usr/lib/httpd/modules"));
    candidates.push(PathBuf::from("/usr/lib/apache2/modules"));
    candidates.push(PathBuf::from("/usr/local/apache2/modules"));
    if let Ok(root) = std::env::var("CONITE_APACHE_MODULES") {
        candidates.insert(0, PathBuf::from(root));
    }
    candidates.into_iter().find(|p| p.is_dir())
}

#[cfg(unix)]
fn signal(pid: u32, force: bool) {
    let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
    let pid = pid as i32;
    // The child's process group is its pid (Command::process_group(0)).
    unsafe {
        libc::kill(-pid, sig);
        libc::kill(pid, sig);
    }
}

#[cfg(not(unix))]
fn signal(pid: u32, force: bool) {
    let mut command = Command::new("taskkill");
    command.args(["/PID", &pid.to_string(), "/T"]);
    if force {
        command.arg("/F");
    }
    hide_console(&mut command);
    let _ = command.status();
}

/// Keep one previous generation of each service log; a busy queue worker can write for days.
fn rotate_log(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() < 8 * 1024 * 1024 {
        return;
    }
    let old = path.with_extension("log.1");
    let _ = std::fs::remove_file(&old);
    let _ = std::fs::rename(path, old);
}

fn terminate(inner: Arc<Mutex<Inner>>, kind: ServiceKind, pid: u32) {
    signal(pid, false);
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(100));
        let current = lock(&inner).runtimes.get(&kind).and_then(|r| r.pid);
        if current != Some(pid) {
            return;
        }
    }
    signal(pid, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_terminal_colours_and_carriage_returns() {
        assert_eq!(strip_ansi("\x1b[32mready\x1b[0m\r"), "ready");
        assert_eq!(strip_ansi("plain text"), "plain text");
        assert_eq!(strip_ansi("\x1b]0;title\x07done"), "done");
    }
}
