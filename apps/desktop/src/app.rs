//! Conite's app state: the engine plus everything the dashboard needs on screen.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use conite_core::{
    Appearance, Conite, CoreEvent, LogLine, ProjectEvent, ProjectKind, ProjectOutcome,
    ProjectRequest, ProjectTemplate, ResourceSnapshot, RuntimeInfo, ServiceKind, ServiceSettings,
    ServiceSnapshot, ServiceStatus, Settings, Site, TestFramework, UpdateInfo,
    update::InstallOutcome,
};
use rune::{Image, TextEdit, Tx};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Services,
    Resources,
    Sites,
    Runtimes,
    Logs,
    Settings,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Services => "Services",
            Page::Resources => "Resources",
            Page::Sites => "Sites",
            Page::Runtimes => "Runtimes",
            Page::Logs => "Logs",
            Page::Settings => "Settings",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Page::Overview => "Your local stack at a glance.",
            Page::Services => "Start, stop and inspect the engines behind your projects.",
            Page::Resources => "Live CPU and memory for every service.",
            Page::Sites => "Create projects or bring existing ones in, then serve them locally.",
            Page::Runtimes => "The language toolchains your projects can use.",
            Page::Logs => "Live output from every service.",
            Page::Settings => "Appearance, startup and where Conite keeps its files.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceFilter {
    All,
    Running,
    Stopped,
}

pub struct Toast {
    pub message: String,
    pub error: bool,
    pub until: f64,
}

/// One two-second sample used by the Resources page sparklines.
#[derive(Clone, Copy, Debug, Default)]
pub struct ResourcePoint {
    pub memory: u64,
}

pub struct AddSiteForm {
    pub path: TextEdit,
    pub error: Option<String>,
}

pub struct NewProjectForm {
    pub name: TextEdit,
    pub parent: TextEdit,
    pub kind: ProjectKind,
    pub template: ProjectTemplate,
    pub test_framework: TestFramework,
    pub error: Option<String>,
}

pub struct ProjectCreation {
    pub name: String,
    pub stage: String,
    pub progress: Option<f32>,
    pub lines: VecDeque<String>,
    pub outcome: Option<ProjectOutcome>,
    pub error: Option<String>,
}

pub struct ServiceForm {
    pub kind: ServiceKind,
    pub port: TextEdit,
    pub binary: TextEdit,
    pub autostart: bool,
    pub error: Option<String>,
}

pub enum Modal {
    AddSite(Box<AddSiteForm>),
    NewProject(Box<NewProjectForm>),
    Project(Box<ProjectCreation>),
    Service(Box<ServiceForm>),
    Install(ServiceKind),
    Theme,
    RemoveSite { id: u64, name: String },
}

pub struct ConiteApp {
    pub core: Conite,
    pub events: Receiver<CoreEvent>,
    pub page: Page,
    pub services: Vec<ServiceSnapshot>,
    pub resources: ResourceSnapshot,
    pub resource_history: BTreeMap<ServiceKind, VecDeque<ResourcePoint>>,
    pub sites: Vec<Site>,
    pub settings: Settings,
    pub logs: BTreeMap<ServiceKind, VecDeque<LogLine>>,
    pub runtimes: Vec<RuntimeInfo>,
    pub modal: Option<Modal>,
    pub filter: ServiceFilter,
    pub log_filter: Option<ServiceKind>,
    pub toast: Option<Toast>,
    pub pending_restart: Option<ServiceKind>,
    /// Services whose data directory is initializing before their first start.
    pub pending_start: BTreeSet<ServiceKind>,
    /// The custom Conite mark, rasterized from assets/conite.svg in both ink variants.
    pub logo_dark: Option<Image>,
    pub logo_light: Option<Image>,
    pub update: Option<UpdateInfo>,
    pub update_checking: bool,
    pub update_error: Option<String>,
    pub next_update_check: f64,
    /// Bytes downloaded for the update in progress, and the server's total when known.
    pub update_progress: Option<(u64, Option<u64>)>,
    pub update_installing: bool,
}

impl ConiteApp {
    pub fn new() -> ConiteApp {
        let (core, events) = Conite::open();
        let services = core.snapshot();
        let sites = core.sites();
        let settings = core.settings();
        let mut logs = BTreeMap::new();
        for kind in ServiceKind::ALL {
            logs.insert(kind, core.logs(kind, 400).into_iter().collect());
        }
        ConiteApp {
            core,
            events,
            page: Page::Overview,
            services,
            resources: ResourceSnapshot::default(),
            resource_history: BTreeMap::new(),
            sites,
            settings,
            logs,
            runtimes: Vec::new(),
            modal: None,
            filter: ServiceFilter::All,
            log_filter: None,
            toast: None,
            pending_restart: None,
            pending_start: BTreeSet::new(),
            logo_dark: None,
            logo_light: None,
            update: None,
            update_checking: false,
            update_error: None,
            next_update_check: 0.0,
            update_progress: None,
            update_installing: false,
        }
    }

    pub fn running(&self) -> usize {
        self.services.iter().filter(|s| s.running()).count()
    }

    pub fn installed(&self) -> usize {
        self.services.iter().filter(|s| s.installed()).count()
    }

    pub fn service(&self, kind: ServiceKind) -> Option<&ServiceSnapshot> {
        self.services.iter().find(|s| s.kind == kind)
    }

    pub fn refresh_services(&mut self) {
        self.services = self.core.snapshot();
    }

    /// A stopped service starts a fresh sparkline when it next runs.
    fn clear_stopped_history(&mut self) {
        let stopped: Vec<ServiceKind> = self
            .services
            .iter()
            .filter(|service| service.stopped())
            .map(|service| service.kind)
            .collect();
        for kind in stopped {
            self.resource_history.remove(&kind);
        }
        if self.services.iter().all(|service| !service.running()) {
            self.resources = ResourceSnapshot::default();
        }
    }

    pub fn refresh_sites(&mut self) {
        self.sites = self.core.sites();
    }

    pub fn refresh_settings(&mut self) {
        self.settings = self.core.settings();
    }

    pub fn toast(&mut self, message: impl Into<String>, error: bool, now: f64) {
        self.toast = Some(Toast {
            message: message.into(),
            error,
            until: now + 4.0,
        });
    }

    pub fn open_add_site(&mut self) {
        self.modal = Some(Modal::AddSite(Box::new(AddSiteForm {
            path: TextEdit::default(),
            error: None,
        })));
    }

    pub fn open_new_project(&mut self) {
        let mut parent = TextEdit::default();
        parent.replace_text(
            conite_core::paths::suggested_project_root()
                .to_string_lossy()
                .to_string(),
        );
        self.modal = Some(Modal::NewProject(Box::new(NewProjectForm {
            name: TextEdit::default(),
            parent,
            kind: ProjectKind::Laravel,
            template: ProjectTemplate::React,
            test_framework: TestFramework::Pest,
            error: None,
        })));
    }

    pub fn open_service(&mut self, kind: ServiceKind) {
        let settings: ServiceSettings = self.core.service_settings(kind);
        let mut port = TextEdit::default();
        port.replace_text(settings.port.to_string());
        let mut binary = TextEdit::default();
        if let Some(path) = &settings.binary {
            binary.replace_text(path.clone());
        }
        self.modal = Some(Modal::Service(Box::new(ServiceForm {
            kind,
            port,
            binary,
            autostart: settings.autostart,
            error: None,
        })));
    }

    pub fn open_install(&mut self, kind: ServiceKind) {
        self.modal = Some(Modal::Install(kind));
    }

    pub fn open_theme(&mut self) {
        self.modal = Some(Modal::Theme);
    }

    pub fn confirm_remove(&mut self, site: &Site) {
        self.modal = Some(Modal::RemoveSite {
            id: site.id,
            name: site.name.clone(),
        });
    }

    pub fn browse_folder(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions {
            title: "Choose a project folder".to_owned(),
            ..Default::default()
        };
        tx.open_folder(options, |s: &mut ConiteApp, result, _tx| {
            if let Ok(Some(path)) = result
                && let Some(Modal::AddSite(form)) = &mut s.modal
            {
                form.path.replace_text(path.to_string_lossy().to_string());
                form.error = None;
            }
        });
    }

    pub fn submit_project(&mut self, _tx: &mut Tx) {
        let Some(Modal::NewProject(form)) = &mut self.modal else {
            return;
        };
        let name = form.name.text.trim().to_owned();
        if name.is_empty() {
            form.error = Some("Give the project a name.".to_owned());
            return;
        }
        let parent = conite_core::paths::expand_home(&form.parent.text);
        if form.parent.text.trim().is_empty() {
            form.error = Some("Choose where the project should be created.".to_owned());
            return;
        }
        let kind = form.kind;
        let template = form.template;
        let test_framework = form.test_framework;
        match self.core.create_project(ProjectRequest {
            name: name.clone(),
            parent,
            kind,
            template,
            test_framework,
        }) {
            Ok(()) => {
                self.modal = Some(Modal::Project(Box::new(ProjectCreation {
                    name,
                    stage: "Preparing the development environment".to_owned(),
                    progress: Some(0.0),
                    lines: VecDeque::new(),
                    outcome: None,
                    error: None,
                })));
            }
            Err(error) => form.error = Some(error),
        }
    }

    pub fn browse_project_parent(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions {
            title: "Choose where to create the project".to_owned(),
            ..Default::default()
        };
        tx.open_folder(options, |s: &mut ConiteApp, result, _tx| {
            if let Ok(Some(path)) = result
                && let Some(Modal::NewProject(form)) = &mut s.modal
            {
                form.parent.replace_text(path.to_string_lossy().to_string());
                form.error = None;
            }
        });
    }

    pub fn import_herd(&mut self, tx: &mut Tx) {
        match self.core.import_herd_sites() {
            Ok(sites) if sites.is_empty() => self.toast(
                "No Herd sites found. Herd's config may be in a different folder.",
                true,
                tx.clock(),
            ),
            Ok(sites) => {
                self.refresh_sites();
                self.toast(
                    format!(
                        "Imported {} Herd site{}. Press Start to serve one at its .localhost address.",
                        sites.len(),
                        if sites.len() == 1 { "" } else { "s" }
                    ),
                    false,
                    tx.clock(),
                );
            }
            Err(error) => self.toast(error, true, tx.clock()),
        }
    }

    pub fn open_site(&mut self, id: u64, tx: &mut Tx) {
        if let Some(site) = self.sites.iter().find(|site| site.id == id) {
            self.toast(format!("Starting {}…", site.name), false, tx.clock());
        }
        self.core.open_site(id);
    }

    pub fn stop_site(&mut self, id: u64, tx: &mut Tx) {
        self.core.stop_site(id);
        self.refresh_sites();
        self.toast("Site stopped.", false, tx.clock());
    }

    pub fn browse_binary(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions {
            title: "Choose the service executable".to_owned(),
            ..Default::default()
        };
        tx.open_file(options, |s: &mut ConiteApp, result, _tx| {
            if let Ok(Some(path)) = result
                && let Some(Modal::Service(form)) = &mut s.modal
            {
                form.binary.replace_text(path.to_string_lossy().to_string());
                form.error = None;
            }
        });
    }

    pub fn submit_site(&mut self, tx: &mut Tx) {
        let Some(Modal::AddSite(form)) = &mut self.modal else {
            return;
        };
        let path = PathBuf::from(form.path.text.trim());
        if form.path.text.trim().is_empty() {
            form.error = Some("Choose the folder your project lives in.".to_owned());
            return;
        }
        match self.core.add_site(&path) {
            Ok(site) => {
                let label = site.label();
                self.modal = None;
                self.refresh_sites();
                self.toast(
                    format!("Added {} · {}", site.name, label),
                    false,
                    tx.clock(),
                );
            }
            Err(err) => form.error = Some(err),
        }
    }

    pub fn remove_site(&mut self, id: u64, tx: &mut Tx) {
        self.core.remove_site(id);
        self.modal = None;
        self.refresh_sites();
        self.toast(
            "Site removed. The project folder is untouched.",
            false,
            tx.clock(),
        );
    }

    /// Start a service, initializing a database's data directory first when this is its first
    /// run. This is the one-click path Laragon users expect.
    pub fn start_service(&mut self, kind: ServiceKind, tx: &mut Tx) {
        let Some(snapshot) = self.service(kind) else {
            return;
        };
        if snapshot.installed() && snapshot.kind.needs_init() && !snapshot.data_ready {
            match self.core.initialize(kind) {
                Ok(()) => {
                    self.pending_start.insert(kind);
                    self.toast(
                        format!(
                            "Setting up {} — first start initializes its data directory.",
                            kind.name()
                        ),
                        false,
                        tx.clock(),
                    );
                }
                Err(err) => self.toast(err, true, tx.clock()),
            }
            self.refresh_services();
            return;
        }
        self.start(kind, tx);
    }

    pub fn start(&mut self, kind: ServiceKind, tx: &mut Tx) {
        match self.core.start(kind) {
            Ok(()) => self.toast(format!("Starting {}.", kind.name()), false, tx.clock()),
            Err(err) => self.toast(err, true, tx.clock()),
        }
        self.refresh_services();
    }

    pub fn stop(&mut self, kind: ServiceKind, tx: &mut Tx) {
        self.core.stop(kind);
        self.toast(format!("Stopping {}.", kind.name()), false, tx.clock());
        self.refresh_services();
    }

    pub fn restart(&mut self, kind: ServiceKind, tx: &mut Tx) {
        self.pending_restart = Some(kind);
        self.core.stop(kind);
        self.toast(format!("Restarting {}.", kind.name()), false, tx.clock());
        self.refresh_services();
    }

    /// Start the services marked for autostart, initializing first-run databases first.
    pub fn start_autostart(&mut self) {
        let snapshots = self.services.clone();
        for snapshot in snapshots {
            if !snapshot.autostart || !snapshot.installed() || !snapshot.stopped() {
                continue;
            }
            if snapshot.kind.needs_init() && !snapshot.data_ready {
                if self.core.initialize(snapshot.kind).is_ok() {
                    self.pending_start.insert(snapshot.kind);
                }
            } else {
                let _ = self.core.start(snapshot.kind);
            }
        }
        self.refresh_services();
    }

    pub fn start_all(&mut self, tx: &mut Tx) {
        let snapshots = self.services.clone();
        let mut starting = 0;
        let mut initializing = 0;
        for snapshot in snapshots {
            if !snapshot.installed() || !snapshot.stopped() {
                continue;
            }
            if snapshot.kind.needs_init() && !snapshot.data_ready {
                match self.core.initialize(snapshot.kind) {
                    Ok(()) => {
                        self.pending_start.insert(snapshot.kind);
                        initializing += 1;
                    }
                    Err(err) => self.toast(err, true, tx.clock()),
                }
            } else if self.core.start(snapshot.kind).is_ok() {
                starting += 1;
            }
        }
        self.refresh_services();
        let message = match (starting, initializing) {
            (0, 0) => "No installed, stopped services are ready to start.".to_owned(),
            (started, 0) => format!(
                "Starting {started} service{}.",
                if started == 1 { "" } else { "s" }
            ),
            (0, setting_up) => format!(
                "Setting up {setting_up} database{}. They start automatically when ready.",
                if setting_up == 1 { "" } else { "s" }
            ),
            (started, setting_up) => format!(
                "Starting {started} service{} and setting up {setting_up} database{}.",
                if started == 1 { "" } else { "s" },
                if setting_up == 1 { "" } else { "s" }
            ),
        };
        self.toast(message, false, tx.clock());
    }

    pub fn stop_all(&mut self, tx: &mut Tx) {
        let running = self.running();
        self.core.stop_all();
        self.refresh_services();
        if running == 0 {
            self.toast("Every service is already stopped.", false, tx.clock());
        } else {
            self.toast(
                format!(
                    "Stopping {running} service{}.",
                    if running == 1 { "" } else { "s" }
                ),
                false,
                tx.clock(),
            );
        }
    }

    pub fn save_service(&mut self, tx: &mut Tx) {
        let Some(Modal::Service(form)) = &self.modal else {
            return;
        };
        let port: u16 = match form.port.text.trim().parse() {
            Ok(port) if port > 0 => port,
            _ => {
                if let Some(Modal::Service(form)) = &mut self.modal {
                    form.error = Some("Use a port between 1 and 65535.".to_owned());
                }
                return;
            }
        };
        let kind = form.kind;
        let binary = form.binary.text.trim().to_owned();
        let autostart = form.autostart;
        if let Err(err) = self.core.set_port(kind, port) {
            if let Some(Modal::Service(form)) = &mut self.modal {
                form.error = Some(err);
            }
            return;
        }
        self.core.set_binary(
            kind,
            if binary.is_empty() {
                None
            } else {
                Some(binary)
            },
        );
        self.core.set_autostart(kind, autostart);
        self.modal = None;
        self.refresh_services();
        self.toast(
            format!("{} settings saved.", kind.name()),
            false,
            tx.clock(),
        );
    }

    pub fn install(&mut self, kind: ServiceKind, tx: &mut Tx) {
        match self.core.install(kind) {
            Ok(()) => self.toast(format!("Installing {}…", kind.name()), false, tx.clock()),
            Err(err) => self.toast(err, true, tx.clock()),
        }
        self.refresh_services();
    }

    /// Replace a detected system executable with the vendor's portable build.
    pub fn install_official(&mut self, kind: ServiceKind, tx: &mut Tx) {
        match self.core.install_managed(kind) {
            Ok(()) => self.toast(
                format!("Downloading the official {} build…", kind.name()),
                false,
                tx.clock(),
            ),
            Err(err) => self.toast(err, true, tx.clock()),
        }
        self.refresh_services();
    }

    pub fn initialize(&mut self, kind: ServiceKind, tx: &mut Tx) {
        match self.core.initialize(kind) {
            Ok(()) => self.toast(
                format!("Preparing {}'s data directory.", kind.name()),
                false,
                tx.clock(),
            ),
            Err(err) => self.toast(err, true, tx.clock()),
        }
        self.refresh_services();
    }

    pub fn choose_theme(&mut self, id: &str, tx: &mut Tx) {
        self.core.set_theme(id);
        self.settings.theme = id.to_owned();
        self.modal = None;
        self.toast("Theme updated.", false, tx.clock());
    }

    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.core.set_appearance(appearance);
        self.settings.appearance = appearance;
    }

    pub fn set_start_services(&mut self, on: bool) {
        self.core.set_start_services(on);
        self.settings.start_services = on;
    }

    pub fn set_check_updates(&mut self, on: bool) {
        self.core.set_check_updates(on);
        self.settings.check_updates = on;
        if on {
            self.next_update_check = 0.0;
        }
    }

    pub fn check_updates(&mut self, tx: &mut Tx) {
        if !conite_core::update::configured() {
            self.toast(
                "This build wasn't configured with a GitHub repository.",
                true,
                tx.clock(),
            );
            return;
        }
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_error = None;
        self.core.check_updates(env!("CARGO_PKG_VERSION"));
        self.next_update_check = tx.clock() + 6.0 * 3600.0;
        self.toast("Checking for updates…", false, tx.clock());
    }

    /// Download and apply the update in place. AppImage and tar.gz builds are replaced and
    /// relaunched; Windows hands off to the installer or a portable-exe helper.
    pub fn install_update(&mut self, tx: &mut Tx) {
        let Some(update) = self.update.clone() else {
            return;
        };
        if self.update_installing {
            return;
        }
        if self
            .services
            .iter()
            .any(|service| service.busy() || service.installing())
        {
            self.toast(
                "Wait for the service operation to finish before updating.",
                true,
                tx.clock(),
            );
            return;
        }
        if update.asset.is_none() {
            self.open_release(tx);
            return;
        }
        self.update_installing = true;
        self.update_progress = Some((0, None));
        self.core.install_update(update);
        self.toast("Downloading the update…", false, tx.clock());
    }

    pub fn open_release(&mut self, tx: &mut Tx) {
        let Some(update) = &self.update else { return };
        if let Err(err) = tx.open_url(&update.page_url) {
            self.toast(err.to_string(), true, tx.clock());
        }
    }

    pub fn reveal(&self, tx: &mut Tx, path: &Path) {
        let _ = tx.reveal_path(path);
    }

    pub fn open_path(&self, tx: &mut Tx, path: &Path) {
        let _ = tx.open_path(path);
    }

    pub fn refresh_runtimes(&mut self) {
        self.core.refresh_runtimes();
    }

    pub fn apply(&mut self, event: CoreEvent, now: f64, tx: &mut Tx) {
        match event {
            CoreEvent::Service(_) => {
                self.refresh_services();
                self.clear_stopped_history();
            }
            CoreEvent::Log(line) => {
                let lines = self.logs.entry(line.service).or_default();
                lines.push_back(line);
                while lines.len() > 800 {
                    lines.pop_front();
                }
            }
            CoreEvent::LogsCleared(kind) => match kind {
                Some(kind) => {
                    if let Some(lines) = self.logs.get_mut(&kind) {
                        lines.clear();
                    }
                }
                None => {
                    for lines in self.logs.values_mut() {
                        lines.clear();
                    }
                }
            },
            CoreEvent::Sites => self.refresh_sites(),
            CoreEvent::Settings => self.refresh_settings(),
            CoreEvent::Install(_) => self.refresh_services(),
            CoreEvent::InstallLine(_) => {}
            CoreEvent::Update(result) => {
                self.update_checking = false;
                match result {
                    Ok(Some(info)) => {
                        let announce =
                            self.update.as_ref().map(|u| &u.version) != Some(&info.version);
                        self.update = Some(info.clone());
                        self.update_error = None;
                        if announce {
                            self.toast(
                                format!("Conite {} is available.", info.version),
                                false,
                                now,
                            );
                        }
                        if std::env::var_os("CONITE_UPDATE_ON_LAUNCH").is_some() {
                            self.install_update(tx);
                        }
                    }
                    Ok(None) => {
                        self.update = None;
                        self.update_error = None;
                    }
                    Err(err) => self.update_error = Some(err),
                }
            }
            CoreEvent::UpdateProgress { downloaded, total } => {
                self.update_progress = Some((downloaded, total));
            }
            CoreEvent::UpdateInstalled(result) => {
                self.update_installing = false;
                self.update_progress = None;
                match result {
                    Ok(InstallOutcome::Relaunch(path)) => {
                        // The new process will autostart its services; the old ones must not
                        // keep their ports.
                        self.core.shutdown();
                        match std::process::Command::new(&path).spawn() {
                            Ok(_) => tx.quit(),
                            Err(err) => self.toast(
                                format!(
                                    "The update was installed, but Conite couldn't restart: {err}"
                                ),
                                true,
                                now,
                            ),
                        }
                    }
                    Ok(InstallOutcome::Handoff) => {
                        // The helper waits for this process to exit, then installs and restarts.
                        self.core.shutdown();
                        tx.quit();
                    }
                    Ok(InstallOutcome::Manual(message)) => {
                        self.toast(message, false, now);
                        if let Some(update) = &self.update {
                            let _ = tx.open_url(&update.page_url);
                        }
                    }
                    Err(err) => self.toast(format!("Update failed: {err}"), true, now),
                }
            }
            CoreEvent::Project(event) => match event {
                ProjectEvent::Stage { label, progress } => {
                    if let Some(Modal::Project(project)) = &mut self.modal {
                        project.stage = label.clone();
                        project.progress = progress;
                        if project.lines.back() != Some(&label) {
                            project.lines.push_back(label);
                            while project.lines.len() > 24 {
                                project.lines.pop_front();
                            }
                        }
                    }
                }
                ProjectEvent::Done(outcome) => {
                    if let Some(Modal::Project(project)) = &mut self.modal {
                        project.stage = "Project ready".to_owned();
                        project.progress = Some(1.0);
                        if let Some(warning) = &outcome.warning {
                            project.error = Some(warning.clone());
                        }
                        project.outcome = Some(outcome.clone());
                    }
                    self.refresh_sites();
                    if let Some(url) = &outcome.url {
                        self.toast(
                            format!("{} is live at {url}", outcome.site.name),
                            false,
                            now,
                        );
                        let _ = tx.open_url(url);
                    } else if let Some(warning) = &outcome.warning {
                        self.toast(warning.clone(), true, now);
                    }
                }
                ProjectEvent::Failed(error) => {
                    if let Some(Modal::Project(project)) = &mut self.modal {
                        project.stage = "Couldn't create the project".to_owned();
                        project.progress = None;
                        project.error = Some(error.clone());
                    }
                    self.toast(error, true, now);
                }
            },
            CoreEvent::SiteOpened { result, .. } => match result {
                Ok(url) => {
                    self.toast(format!("Opening {url}"), false, now);
                    let _ = tx.open_url(&url);
                }
                Err(error) => self.toast(error, true, now),
            },
            CoreEvent::Resources(snapshot) => {
                if snapshot.services.is_empty() {
                    self.resource_history.clear();
                }
                for service in &snapshot.services {
                    let history = self.resource_history.entry(service.kind).or_default();
                    history.push_back(ResourcePoint {
                        memory: service.memory,
                    });
                    while history.len() > 90 {
                        history.pop_front();
                    }
                }
                self.resources = snapshot;
            }
            CoreEvent::Runtimes(runtimes) => self.runtimes = runtimes,
            CoreEvent::Toast { message, error } => self.toast(message, error, now),
        }
        let _ = tx;
    }

    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            self.apply(event, now, tx);
            changed = true;
        }
        if let Some(kind) = self.pending_restart
            && self.service(kind).is_some_and(|s| s.stopped())
        {
            self.pending_restart = None;
            if let Err(err) = self.core.start(kind) {
                self.toast(err, true, now);
            }
            self.refresh_services();
            changed = true;
        }
        let pending: Vec<ServiceKind> = self.pending_start.iter().copied().collect();
        for kind in pending {
            let Some(snapshot) = self.service(kind) else {
                self.pending_start.remove(&kind);
                continue;
            };
            if snapshot.stopped() {
                // The initializer finished (ready or not); try the actual start once.
                self.pending_start.remove(&kind);
                if let Err(err) = self.core.start(kind) {
                    self.toast(err, true, now);
                }
                self.refresh_services();
                changed = true;
            } else if matches!(snapshot.status, ServiceStatus::Failed { .. }) {
                self.pending_start.remove(&kind);
                changed = true;
            }
        }
        if let Some(toast) = &self.toast {
            if now >= toast.until {
                self.toast = None;
                changed = true;
            } else {
                tx.wake_at(toast.until);
            }
        }
        if self.settings.check_updates
            && conite_core::update::configured()
            && !self.update_checking
            && !self.update_installing
            && now >= self.next_update_check
        {
            self.update_checking = true;
            self.core.check_updates(env!("CARGO_PKG_VERSION"));
            self.next_update_check = now + 6.0 * 3600.0;
            changed = true;
        }
        if self.settings.check_updates && conite_core::update::configured() {
            tx.wake_at(self.next_update_check);
        }
        // Tick only while a service is actually running: the elapsed time is the one thing on
        // these pages that changes without an event, and an idle window should stay at rest.
        let live = self.services.iter().any(ServiceSnapshot::running);
        if live && matches!(self.page, Page::Overview | Page::Services) && self.toast.is_none() {
            tx.wake_at(now + 1.0);
            changed = true;
        }
        changed
    }
}

/// A human duration for uptimes: "12s", "4m 12s", "2h 09m".
pub fn duration(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    }
}
