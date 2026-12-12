//! Conite's app state: the engine plus everything the dashboard needs on screen.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

use conite_core::{
    Appearance, Conite, CoreEvent, DomainMode, LogLine, ProjectEvent, ProjectKind, ProjectOutcome,
    ProjectRequest, ProjectTemplate, ResourceSnapshot, RuntimeInfo, ServiceKind, ServiceSettings,
    ServiceSnapshot, ServiceStatus, Settings, Site, TestFramework, UpdateInfo,
    update::InstallOutcome,
};
use rune::{Image, TextEdit, Tx, Waker};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Services,
    Resources,
    Sites,
    Runtimes,
    Terminal,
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
            Page::Terminal => "Terminal",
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
            Page::Terminal => "Run commands in a project folder.",
            Page::Logs => "Live output from every service.",
            Page::Settings => "Appearance, startup and where Conite keeps its files.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editor {
    VsCode,
    Zed,
    Cursor,
}

impl Editor {
    pub fn name(self) -> &'static str {
        match self {
            Editor::VsCode => "VS Code",
            Editor::Zed => "Zed",
            Editor::Cursor => "Cursor",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Editor::VsCode => "code",
            Editor::Zed => "zed",
            Editor::Cursor => "cursor",
        }
    }

    #[cfg(target_os = "macos")]
    fn mac_app(self) -> &'static str {
        match self {
            Editor::VsCode => "Visual Studio Code",
            Editor::Zed => "Zed",
            Editor::Cursor => "Cursor",
        }
    }
}

fn launch_editor(editor: Editor, path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let mut command = Command::new("cmd");
        command.arg("/C").arg(editor.command()).arg(path);
        command.creation_flags(0x0800_0000);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let status = command.status()?;
        return if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "{} exited with {status}",
                editor.name()
            )))
        };
    }

    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new(editor.command());
        command
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match command.spawn() {
            Ok(_) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let status = Command::new("open")
            .arg("-a")
            .arg(editor.mac_app())
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        return if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!(
                "open -a {} exited with {status}",
                editor.mac_app()
            )))
        };
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut last = std::io::Error::from(std::io::ErrorKind::NotFound);
        for program in editor_candidates(editor) {
            let mut command = Command::new(&program);
            command
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            match command.spawn() {
                Ok(_) => return Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => last = error,
                Err(error) => return Err(error),
            }
        }
        Err(last)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn editor_candidates(editor: Editor) -> Vec<PathBuf> {
    let command = editor.command();
    let mut candidates = vec![PathBuf::from(command)];
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join(".local/bin").join(command));
    }
    candidates.push(PathBuf::from("/usr/local/bin").join(command));
    candidates.push(PathBuf::from("/usr/bin").join(command));
    candidates.push(PathBuf::from("/snap/bin").join(command));
    candidates
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn terminal_shell_command(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let mut process = Command::new("cmd");
        process.arg("/C").arg(line);
        process.creation_flags(0x0800_0000);
        process
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_owned());
        let mut process = Command::new(shell);
        process.arg("-lc").arg(line);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            process.process_group(0);
        }
        process
    }
}

fn read_terminal_stream<R: Read + Send + 'static>(
    reader: R,
    tx: Sender<TerminalEvent>,
    waker: Option<Waker>,
    error: bool,
) {
    for line in BufReader::new(reader).lines() {
        let Ok(text) = line else { break };
        if tx.send(TerminalEvent::Line { text, error }).is_err() {
            break;
        }
        if let Some(wake) = &waker {
            wake();
        }
    }
}

fn spawn_terminal_command(
    command: String,
    cwd: PathBuf,
    tx: Sender<TerminalEvent>,
    waker: Option<Waker>,
) {
    let _ = std::thread::Builder::new()
        .name("conite-terminal".to_owned())
        .spawn(move || {
            let mut builder = terminal_shell_command(&command);
            builder
                .current_dir(&cwd)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = match builder.spawn() {
                Ok(child) => child,
                Err(error) => {
                    let _ = tx.send(TerminalEvent::Failed {
                        message: format!("Couldn't start the shell: {error}"),
                    });
                    if let Some(wake) = &waker {
                        wake();
                    }
                    return;
                }
            };
            let pid = child.id();
            let _ = tx.send(TerminalEvent::Started { pid });
            if let Some(wake) = &waker {
                wake();
            }
            let stdout = child.stdout.take();
            let stderr = child.stderr.take();
            let out_tx = tx.clone();
            let out_wake = waker.clone();
            let out = stdout.map(|reader| {
                std::thread::spawn(move || read_terminal_stream(reader, out_tx, out_wake, false))
            });
            let err_tx = tx.clone();
            let err_wake = waker.clone();
            let err = stderr.map(|reader| {
                std::thread::spawn(move || read_terminal_stream(reader, err_tx, err_wake, true))
            });
            let status = child.wait();
            if let Some(out) = out {
                let _ = out.join();
            }
            if let Some(err) = err {
                let _ = err.join();
            }
            let code = status.ok().and_then(|status| status.code());
            let _ = tx.send(TerminalEvent::Done { code });
            if let Some(wake) = &waker {
                wake();
            }
        });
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalLineKind {
    Command,
    Info,
    Output,
    Error,
}

pub struct TerminalLine {
    pub text: String,
    pub kind: TerminalLineKind,
}

pub enum TerminalEvent {
    Started { pid: u32 },
    Line { text: String, error: bool },
    Done { code: Option<i32> },
    Failed { message: String },
}

pub struct TerminalState {
    pub input: TextEdit,
    pub cwd: PathBuf,
    pub site_id: Option<u64>,
    pub lines: VecDeque<TerminalLine>,
    pub history: Vec<String>,
    pub running: bool,
    pub pid: Option<u32>,
    rx: Receiver<TerminalEvent>,
    tx: Sender<TerminalEvent>,
}

impl TerminalState {
    fn new(cwd: PathBuf, site_id: Option<u64>) -> TerminalState {
        let (tx, rx) = channel();
        TerminalState {
            input: TextEdit::default(),
            cwd,
            site_id,
            lines: VecDeque::new(),
            history: Vec::new(),
            running: false,
            pid: None,
            rx,
            tx,
        }
    }

    pub fn push_line(&mut self, text: impl Into<String>, kind: TerminalLineKind) {
        self.lines.push_back(TerminalLine {
            text: text.into(),
            kind,
        });
        while self.lines.len() > 2000 {
            self.lines.pop_front();
        }
    }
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
    pub terminal: TerminalState,
    pub waker: Option<Waker>,
}

impl ConiteApp {
    pub fn new() -> ConiteApp {
        let (core, events) = Conite::open();
        let services = core.snapshot();
        let sites = core.sites();
        let settings = core.settings();
        let terminal_site = sites.first().map(|site| site.id);
        let terminal_cwd = sites
            .first()
            .map(|site| site.path.clone())
            .unwrap_or_else(conite_core::paths::suggested_project_root);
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
            terminal: TerminalState::new(terminal_cwd, terminal_site),
            waker: None,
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

    pub fn set_site_domain(&mut self, id: u64, mode: DomainMode, tx: &mut Tx) {
        match self.core.set_site_domain(id, mode) {
            Ok(()) => {
                self.refresh_sites();
                self.toast(format!("Serving at .{}.", mode.suffix()), false, tx.clock());
            }
            Err(err) => self.toast(err, true, tx.clock()),
        }
    }

    pub fn terminal_select_site(&mut self, id: u64) {
        if let Some(site) = self.sites.iter().find(|site| site.id == id) {
            self.terminal.site_id = Some(id);
            self.terminal.cwd = site.path.clone();
        }
    }

    pub fn open_terminal(&mut self, id: u64) {
        self.terminal_select_site(id);
        self.page = Page::Terminal;
    }

    pub fn run_terminal_command(&mut self, tx: &mut Tx) {
        if self.terminal.running {
            self.toast(
                "A command is already running. Stop it first.".to_owned(),
                true,
                tx.clock(),
            );
            return;
        }
        let command = self.terminal.input.text.trim().to_owned();
        if command.is_empty() {
            return;
        }
        self.terminal.input.clear();
        self.terminal.history.push(command.clone());
        self.terminal
            .push_line(format!("$ {command}"), TerminalLineKind::Command);
        if command == "clear" {
            self.terminal.lines.clear();
            return;
        }
        if let Some(rest) = command.strip_prefix("cd")
            && (rest.is_empty() || rest.starts_with(' '))
        {
            let rest = rest.trim();
            let plain = !rest.contains("&&")
                && !rest.contains(';')
                && !rest.contains('|')
                && !rest.contains('>');
            if plain {
                match self.terminal_cd(rest) {
                    Ok(()) => {
                        let cwd = self.terminal.cwd.display().to_string();
                        self.terminal.push_line(cwd, TerminalLineKind::Info);
                    }
                    Err(error) => self.terminal.push_line(error, TerminalLineKind::Error),
                }
                return;
            }
        }
        self.terminal.running = true;
        self.terminal.pid = None;
        let cwd = self.terminal.cwd.clone();
        let sender = self.terminal.tx.clone();
        let waker = self.waker.clone();
        spawn_terminal_command(command, cwd, sender, waker);
    }

    pub fn terminal_clear(&mut self) {
        self.terminal.lines.clear();
    }

    pub fn stop_terminal(&mut self) {
        let Some(pid) = self.terminal.pid.take() else {
            return;
        };
        self.terminal
            .push_line("Stopping…".to_owned(), TerminalLineKind::Info);
        #[cfg(unix)]
        {
            let _ = Command::new("kill")
                .arg("-TERM")
                .arg(format!("-{pid}"))
                .status();
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(0x0800_0000)
                .status();
        }
    }

    fn terminal_cd(&mut self, rest: &str) -> Result<(), String> {
        let target = if rest.is_empty() {
            home_dir()
        } else {
            conite_core::paths::expand_home(rest)
        };
        let target = if target.is_absolute() {
            target
        } else {
            self.terminal.cwd.join(target)
        };
        let path = target
            .canonicalize()
            .map_err(|error| format!("cd: {}: {error}", target.display()))?;
        if !path.is_dir() {
            return Err(format!("cd: {} is not a folder.", path.display()));
        }
        self.terminal.cwd = path;
        Ok(())
    }

    fn poll_terminal(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.terminal.rx.try_recv() {
            match event {
                TerminalEvent::Started { pid } => {
                    self.terminal.pid = Some(pid);
                    self.terminal.running = true;
                }
                TerminalEvent::Line { text, error } => {
                    let kind = if error {
                        TerminalLineKind::Error
                    } else {
                        TerminalLineKind::Output
                    };
                    self.terminal.push_line(text, kind);
                }
                TerminalEvent::Done { code } => {
                    self.terminal.running = false;
                    self.terminal.pid = None;
                    match code {
                        Some(0) => {}
                        Some(code) => self.terminal.push_line(
                            format!("Process exited with code {code}."),
                            TerminalLineKind::Error,
                        ),
                        None => self
                            .terminal
                            .push_line("Process stopped.".to_owned(), TerminalLineKind::Info),
                    }
                }
                TerminalEvent::Failed { message } => {
                    self.terminal.running = false;
                    self.terminal.pid = None;
                    self.terminal.push_line(message, TerminalLineKind::Error);
                }
            }
            changed = true;
        }
        changed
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

    pub fn open_in_editor(&mut self, tx: &mut Tx, path: &Path, editor: Editor) {
        match launch_editor(editor, path) {
            Ok(()) => self.toast(format!("Opening in {}…", editor.name()), false, tx.clock()),
            Err(error) => {
                let message = if error.kind() == std::io::ErrorKind::NotFound {
                    format!("{} isn't installed or isn't on PATH.", editor.name())
                } else {
                    format!("Couldn't open {}: {error}", editor.name())
                };
                self.toast(message, true, tx.clock());
            }
        }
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
        if self.poll_terminal() {
            changed = true;
        }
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

#[cfg(test)]
mod terminal_tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    #[test]
    fn a_terminal_command_reports_output_and_exit() {
        let (tx, rx) = channel();
        spawn_terminal_command(
            "echo conite-terminal".to_owned(),
            std::env::temp_dir(),
            tx,
            None,
        );
        let mut output = String::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(TerminalEvent::Line { text, .. }) => output.push_str(&text),
                Ok(TerminalEvent::Done { .. }) | Ok(TerminalEvent::Failed { .. }) => break,
                Ok(_) => {}
                Err(_) => {}
            }
        }
        assert!(output.contains("conite-terminal"), "output: {output}");
    }
}
