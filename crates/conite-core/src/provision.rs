//! Managed PHP, Composer and Laravel project provisioning.
//!
//! The goal is Herd's first-run experience: the user names a project, and Conite downloads the
//! pieces it needs into its own folder, creates the app, configures it, and serves it. Nothing
//! here asks for an administrator password on Windows.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::Site;
use crate::paths::Paths;
use crate::process::hide_console;

/// Reported to the creation dialog as work proceeds.
pub type Progress<'a> = &'a mut dyn FnMut(&str, Option<f32>);

/// Laravel's official starter kits. There is no Rust or Go Laravel starter kit; those are
/// separate language ecosystems.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectTemplate {
    Blank,
    React,
    Vue,
    Svelte,
    Livewire,
}

impl ProjectTemplate {
    pub const ALL: [ProjectTemplate; 5] = [
        ProjectTemplate::React,
        ProjectTemplate::Vue,
        ProjectTemplate::Svelte,
        ProjectTemplate::Livewire,
        ProjectTemplate::Blank,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ProjectTemplate::Blank => "Blank",
            ProjectTemplate::React => "React",
            ProjectTemplate::Vue => "Vue",
            ProjectTemplate::Svelte => "Svelte",
            ProjectTemplate::Livewire => "Livewire",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            ProjectTemplate::Blank => "Bare Laravel, no starter kit",
            ProjectTemplate::React => "Inertia + React + Vite",
            ProjectTemplate::Vue => "Inertia + Vue + Vite",
            ProjectTemplate::Svelte => "Inertia + Svelte + Vite",
            ProjectTemplate::Livewire => "Blade + Livewire + Vite",
        }
    }

    pub fn needs_node(self) -> bool {
        self != ProjectTemplate::Blank
    }

    fn installer_flag(self) -> Option<&'static str> {
        match self {
            ProjectTemplate::Blank => None,
            ProjectTemplate::React => Some("--react"),
            ProjectTemplate::Vue => Some("--vue"),
            ProjectTemplate::Svelte => Some("--svelte"),
            ProjectTemplate::Livewire => Some("--livewire"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestFramework {
    Pest,
    PhpUnit,
}

impl TestFramework {
    pub fn label(self) -> &'static str {
        match self {
            TestFramework::Pest => "Pest",
            TestFramework::PhpUnit => "PHPUnit",
        }
    }

    fn installer_flag(self) -> &'static str {
        match self {
            TestFramework::Pest => "--pest",
            TestFramework::PhpUnit => "--phpunit",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProjectRequest {
    pub name: String,
    pub parent: PathBuf,
    pub template: ProjectTemplate,
    pub test_framework: TestFramework,
}

#[derive(Clone, Debug)]
pub struct ProjectOutcome {
    pub site: Site,
    /// Present when the site started successfully.
    pub url: Option<String>,
    /// Present when the project exists but serving it failed.
    pub warning: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ProjectEvent {
    Stage {
        label: String,
        progress: Option<f32>,
    },
    Done(ProjectOutcome),
    Failed(String),
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    TarGz,
    TarXz,
}

struct RemoteArchive {
    file: &'static str,
    url: &'static str,
    kind: ArchiveKind,
}

struct PhpRelease {
    version: &'static str,
    /// The folder tag makes side-by-side versions possible later.
    tag: &'static str,
    archives: &'static [RemoteArchive],
}

#[cfg(windows)]
fn php_release() -> PhpRelease {
    PhpRelease {
        version: "8.4.28",
        tag: "win64",
        archives: &[RemoteArchive {
            file: "php-8.4.28-nts-Win32-vs17-x64.zip",
            url: "https://windows.php.net/downloads/releases/php-8.4.28-nts-Win32-vs17-x64.zip",
            kind: ArchiveKind::Zip,
        }],
    }
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
fn php_release() -> PhpRelease {
    PhpRelease {
        version: "8.4.23",
        tag: "linux-aarch64",
        archives: &[RemoteArchive {
            file: "php-8.4.23-cli-linux-aarch64.tar.gz",
            url: "https://dl.static-php.dev/static-php-cli/common/php-8.4.23-cli-linux-aarch64.tar.gz",
            kind: ArchiveKind::TarGz,
        }],
    }
}

#[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
fn php_release() -> PhpRelease {
    PhpRelease {
        version: "8.4.23",
        tag: "linux-x86_64",
        archives: &[RemoteArchive {
            file: "php-8.4.23-cli-linux-x86_64.tar.gz",
            url: "https://dl.static-php.dev/static-php-cli/common/php-8.4.23-cli-linux-x86_64.tar.gz",
            kind: ArchiveKind::TarGz,
        }],
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn php_release() -> PhpRelease {
    PhpRelease {
        version: "8.4.23",
        tag: "macos-aarch64",
        archives: &[RemoteArchive {
            file: "php-8.4.23-cli-macos-aarch64.tar.gz",
            url: "https://dl.static-php.dev/static-php-cli/common/php-8.4.23-cli-macos-aarch64.tar.gz",
            kind: ArchiveKind::TarGz,
        }],
    }
}

#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
fn php_release() -> PhpRelease {
    PhpRelease {
        version: "8.4.23",
        tag: "macos-x86_64",
        archives: &[RemoteArchive {
            file: "php-8.4.23-cli-macos-x86_64.tar.gz",
            url: "https://dl.static-php.dev/static-php-cli/common/php-8.4.23-cli-macos-x86_64.tar.gz",
            kind: ArchiveKind::TarGz,
        }],
    }
}

#[derive(Clone, Debug)]
pub struct PhpRuntime {
    /// The CLI used for Composer, Artisan and the per-site development server.
    pub cli: PathBuf,
    pub ini: PathBuf,
    pub version: String,
}

/// Where a managed PHP version is unpacked.
pub fn php_install_dir(paths: &Paths) -> PathBuf {
    let release = php_release();
    paths
        .bin_dir
        .join(format!("php-{}-{}", release.version, release.tag))
}

/// The managed PHP install, if it is already on disk.
pub fn installed_php(paths: &Paths) -> Option<PhpRuntime> {
    let release = php_release();
    let dir = php_install_dir(paths);
    let cli = crate::detect::find_binary_in(&dir, &["php"])?;
    Some(PhpRuntime {
        ini: cli
            .parent()
            .map(|parent| parent.join("php.ini"))
            .unwrap_or_else(|| dir.join("php.ini")),
        cli,
        version: release.version.to_owned(),
    })
}

/// Download and unpack PHP once. Later calls return the existing runtime immediately.
pub fn ensure_php(paths: &Paths, progress: Progress<'_>) -> Result<PhpRuntime, String> {
    if let Some(runtime) = installed_php(paths) {
        progress("PHP is ready", Some(1.0));
        return Ok(runtime);
    }

    let release = php_release();
    let destination = php_install_dir(paths);
    let downloads = paths.data_dir.join("downloads");
    fs::create_dir_all(&downloads)
        .map_err(|error| format!("Couldn't create {}: {error}", downloads.display()))?;

    for (index, archive) in release.archives.iter().enumerate() {
        let label = format!("Downloading PHP {}", release.version);
        let base = index as f32 / release.archives.len() as f32;
        let span = 1.0 / release.archives.len() as f32;
        let archive_path = downloads.join(archive.file);
        crate::update::download(archive.url, &archive_path, &mut |done, total| {
            let fraction = total
                .filter(|total| *total > 0)
                .map(|total| done as f32 / total as f32);
            progress(
                &label,
                fraction.map(|fraction| 0.05 + (base + fraction * span) * 0.65),
            );
        })?;
        progress("Unpacking PHP", Some(0.75 + base * span));
        let result = match archive.kind {
            ArchiveKind::Zip => crate::archive::extract_zip(&archive_path, &destination),
            ArchiveKind::TarGz => crate::archive::extract_tar_gz(&archive_path, &destination),
            ArchiveKind::TarXz => {
                #[cfg(unix)]
                {
                    crate::archive::extract_tar_xz(&archive_path, &destination)
                }
                #[cfg(not(unix))]
                {
                    Err("xz-compressed PHP archives aren't supported here.".to_owned())
                }
            }
        };
        let _ = fs::remove_file(&archive_path);
        result?;
    }

    let cli = crate::detect::find_binary_in(&destination, &["php"])
        .ok_or_else(|| "The PHP archive didn't contain a php executable.".to_owned())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&cli, fs::Permissions::from_mode(0o755));
    }
    let ini = cli
        .parent()
        .map(|parent| parent.join("php.ini"))
        .unwrap_or_else(|| destination.join("php.ini"));
    write_php_ini(&ini, cli.parent().unwrap_or(&destination))?;

    let runtime = PhpRuntime {
        cli,
        ini,
        version: release.version.to_owned(),
    };
    progress("PHP is ready", Some(0.85));
    Ok(runtime)
}

fn write_php_ini(ini: &Path, php_dir: &Path) -> Result<(), String> {
    let _ = php_dir;
    #[allow(unused_mut)]
    let mut text = String::from(
        "memory_limit = 512M
         upload_max_filesize = 128M
         post_max_size = 128M
         max_execution_time = 300
         max_input_time = 300
         date.timezone = UTC
         display_errors = On
         error_reporting = E_ALL
         log_errors = On
         
",
    );
    #[cfg(windows)]
    {
        let ext = php_dir.join("ext");
        text.push_str(&format!(
            "extension_dir = "{}"
             extension=curl
             extension=fileinfo
             extension=gd
             extension=intl
             extension=mbstring
             extension=openssl
             extension=pdo_mysql
             extension=pdo_pgsql
             extension=pdo_sqlite
             extension=sqlite3
             extension=zip
",
            ext.display()
        ));
    }
    fs::write(ini, text).map_err(|error| format!("Couldn't write {}: {error}", ini.display()))
}

/// Download Composer into Conite's managed folder. It is run with the managed PHP, never with a
/// system PHP that may be missing or an unexpected version.
pub fn ensure_composer(paths: &Paths, progress: Progress<'_>) -> Result<PathBuf, String> {
    let path = paths.bin_dir.join("composer.phar");
    if path.is_file() && fs::metadata(&path).map(|m| m.len() > 1024).unwrap_or(false) {
        progress("Composer is ready", Some(0.15));
        return Ok(path);
    }
    progress("Downloading Composer", Some(0.05));
    let downloads = paths.data_dir.join("downloads");
    fs::create_dir_all(&downloads)
        .map_err(|error| format!("Couldn't create {}: {error}", downloads.display()))?;
    let temporary = downloads.join("composer.phar");
    crate::update::download(
        "https://getcomposer.org/composer-stable.phar",
        &temporary,
        &mut |done, total| {
            let fraction = total
                .filter(|total| *total > 0)
                .map(|total| done as f32 / total as f32);
            progress(
                "Downloading Composer",
                fraction.map(|fraction| 0.05 + fraction * 0.10),
            );
        },
    )?;
    fs::rename(&temporary, &path).map_err(|error| format!("Couldn't install Composer: {error}"))?;
    progress("Composer is ready", Some(0.15));
    Ok(path)
}

struct NodeRelease {
    version: &'static str,
    tag: &'static str,
    file: &'static str,
    url: &'static str,
    kind: ArchiveKind,
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn node_release() -> NodeRelease {
    NodeRelease {
        version: "22.14.0",
        tag: "win-x64",
        file: "node-v22.14.0-win-x64.zip",
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-win-x64.zip",
        kind: ArchiveKind::Zip,
    }
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
fn node_release() -> NodeRelease {
    NodeRelease {
        version: "22.14.0",
        tag: "linux-arm64",
        file: "node-v22.14.0-linux-arm64.tar.xz",
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-linux-arm64.tar.xz",
        kind: ArchiveKind::TarXz,
    }
}

#[cfg(all(target_os = "linux", not(target_arch = "aarch64")))]
fn node_release() -> NodeRelease {
    NodeRelease {
        version: "22.14.0",
        tag: "linux-x64",
        file: "node-v22.14.0-linux-x64.tar.xz",
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-linux-x64.tar.xz",
        kind: ArchiveKind::TarXz,
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn node_release() -> NodeRelease {
    NodeRelease {
        version: "22.14.0",
        tag: "darwin-arm64",
        file: "node-v22.14.0-darwin-arm64.tar.gz",
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-darwin-arm64.tar.gz",
        kind: ArchiveKind::TarGz,
    }
}

#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
fn node_release() -> NodeRelease {
    NodeRelease {
        version: "22.14.0",
        tag: "darwin-x64",
        file: "node-v22.14.0-darwin-x64.tar.gz",
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-darwin-x64.tar.gz",
        kind: ArchiveKind::TarGz,
    }
}

#[derive(Clone, Debug)]
pub struct NodeRuntime {
    pub node: PathBuf,
    pub npm_cli: PathBuf,
    pub bin_dir: PathBuf,
    pub version: String,
}

fn node_install_dir(paths: &Paths) -> PathBuf {
    let release = node_release();
    paths
        .bin_dir
        .join(format!("node-{}-{}", release.version, release.tag))
}

/// A managed Node runtime, if it has already been unpacked.
pub fn installed_node(paths: &Paths) -> Option<NodeRuntime> {
    let release = node_release();
    let dir = node_install_dir(paths);
    let node = crate::detect::find_binary_in(&dir, &["node"])?;
    let npm_cli = npm_cli_path(&node)?;
    Some(NodeRuntime {
        bin_dir: node.parent()?.to_path_buf(),
        node,
        npm_cli,
        version: release.version.to_owned(),
    })
}

fn npm_cli_path(node: &Path) -> Option<PathBuf> {
    let parent = node.parent()?;
    let candidates = [
        parent.join("node_modules/npm/bin/npm-cli.js"),
        parent.join("lib/node_modules/npm/bin/npm-cli.js"),
        parent.join("../lib/node_modules/npm/bin/npm-cli.js"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

/// Download Node when a starter kit needs npm. Plain Laravel does not touch Node.
pub fn ensure_node(paths: &Paths, progress: Progress<'_>) -> Result<NodeRuntime, String> {
    if let Some(runtime) = installed_node(paths) {
        progress("Node.js is ready", Some(1.0));
        return Ok(runtime);
    }
    let release = node_release();
    let destination = node_install_dir(paths);
    let downloads = paths.data_dir.join("downloads");
    fs::create_dir_all(&downloads)
        .map_err(|error| format!("Couldn't create {}: {error}", downloads.display()))?;
    let archive = downloads.join(release.file);
    progress(
        &format!("Downloading Node.js {}", release.version),
        Some(0.0),
    );
    crate::update::download(release.url, &archive, &mut |done, total| {
        let fraction = total
            .filter(|total| *total > 0)
            .map(|total| done as f32 / total as f32);
        progress(
            &format!("Downloading Node.js {}", release.version),
            fraction.map(|fraction| fraction * 0.75),
        );
    })?;
    progress("Unpacking Node.js", Some(0.80));
    let result = match release.kind {
        ArchiveKind::Zip => crate::archive::extract_zip(&archive, &destination),
        ArchiveKind::TarGz => crate::archive::extract_tar_gz(&archive, &destination),
        ArchiveKind::TarXz => {
            #[cfg(unix)]
            {
                crate::archive::extract_tar_xz(&archive, &destination)
            }
            #[cfg(not(unix))]
            {
                Err("xz-compressed Node.js archives aren't supported here.".to_owned())
            }
        }
    };
    let _ = fs::remove_file(&archive);
    result?;
    let node = crate::detect::find_binary_in(&destination, &["node"])
        .ok_or_else(|| "The Node.js archive didn't contain a node executable.".to_owned())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = fs::set_permissions(&node, fs::Permissions::from_mode(0o755));
    }
    let npm_cli =
        npm_cli_path(&node).ok_or_else(|| "The Node.js archive didn't contain npm.".to_owned())?;
    progress("Node.js is ready", Some(0.85));
    Ok(NodeRuntime {
        bin_dir: node.parent().unwrap_or(&destination).to_path_buf(),
        node,
        npm_cli,
        version: release.version.to_owned(),
    })
}

fn ensure_laravel_installer(
    paths: &Paths,
    php: &PhpRuntime,
    composer: &Path,
    progress: Progress<'_>,
) -> Result<PathBuf, String> {
    let home = paths.data_dir.join("composer");
    let installer = home.join("vendor/laravel/installer/bin/laravel");
    if installer.is_file() {
        return Ok(installer);
    }
    progress("Installing the Laravel installer", None);
    let mut command = Command::new(&php.cli);
    command
        .arg("-c")
        .arg(&php.ini)
        .arg(composer)
        .args([
            "global",
            "require",
            "laravel/installer",
            "--no-interaction",
            "--no-progress",
            "--no-ansi",
        ])
        .current_dir(&paths.data_dir)
        .env("PHPRC", &php.ini)
        .env("COMPOSER_HOME", &home)
        .env("COMPOSER_NO_INTERACTION", "1")
        .env("COMPOSER_ALLOW_SUPERUSER", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|error| format!("Could not install the Laravel installer: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Composer couldn't install the Laravel installer.\n{}",
            output_tail(&output)
        ));
    }
    if installer.is_file() {
        return Ok(installer);
    }
    Err("The Laravel installer was installed but its executable wasn't found.".to_owned())
}

/// A PATH-visible composer shim. The Laravel installer invokes `composer` as a child process;
/// without this it would pick up an unrelated system Composer (or fail) instead of the managed
/// PHP + Composer pair.
fn composer_wrapper(paths: &Paths, php: &PhpRuntime, composer: &Path) -> Result<PathBuf, String> {
    let dir = paths.bin_dir.join("bin");
    fs::create_dir_all(&dir)
        .map_err(|error| format!("Couldn't create {}: {error}", dir.display()))?;
    write_tool_wrapper(&dir, "php", &php.cli, &[], php)?;
    write_tool_wrapper(&dir, "composer", &php.cli, &[composer], php)?;
    Ok(dir)
}

fn write_tool_wrapper(
    dir: &Path,
    name: &str,
    binary: &Path,
    extra: &[&Path],
    php: &PhpRuntime,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let path = dir.join(format!("{name}.bat"));
        let mut args = String::new();
        for arg in extra {
            args.push_str(&format!("\"{}\" ", arg.display()));
        }
        let body = format!(
            "@echo off\r\n\"{}\" -c \"{}\" {}%*\r\n",
            binary.display(),
            php.ini.display(),
            args
        );
        fs::write(&path, body)
            .map_err(|error| format!("Couldn't write {}: {error}", path.display()))?;
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let path = dir.join(name);
        let args: Vec<String> = extra
            .iter()
            .map(|arg| shell_quote(&arg.to_string_lossy()))
            .collect();
        let body = format!(
            "#!/bin/sh\nexec {} -c {} {} \"$@\"\n",
            shell_quote(&binary.to_string_lossy()),
            shell_quote(&php.ini.to_string_lossy()),
            args.join(" ")
        );
        fs::write(&path, body)
            .map_err(|error| format!("Couldn't write {}: {error}", path.display()))?;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

#[cfg(unix)]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn path_with(extra: &[PathBuf]) -> std::ffi::OsString {
    let mut paths = extra.to_vec();
    if let Some(existing) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    std::env::join_paths(paths)
        .unwrap_or_else(|_| extra.first().cloned().unwrap_or_default().into_os_string())
}
/// Create a Laravel application with the official Laravel installer, point it at SQLite,
/// generate its key and run the initial migrations.
///
/// `url` is the public local URL Conite will serve it on. `node` is required for a starter
/// kit; the installer uses it to run npm install and npm run build via `--npm`.
#[allow(clippy::too_many_arguments)]
pub fn create_laravel(
    paths: &Paths,
    php: &PhpRuntime,
    composer: &Path,
    target: &Path,
    app_name: &str,
    url: &str,
    template: ProjectTemplate,
    test_framework: TestFramework,
    node: Option<&NodeRuntime>,
    progress: Progress<'_>,
) -> Result<(), String> {
    if target.exists() {
        return Err(format!("{} already exists.", target.display()));
    }
    let parent = target
        .parent()
        .ok_or_else(|| "The project needs a parent folder.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Couldn't create {}: {error}", parent.display()))?;
    if template.needs_node() && node.is_none() {
        return Err(format!(
            "The {} starter kit needs Node.js, but it wasn't available.",
            template.label()
        ));
    }
    let installer = ensure_laravel_installer(paths, php, composer, progress)?;
    let composer_path = composer_wrapper(paths, php, composer)?;
    let slug = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "The project needs a folder name.".to_owned())?;

    progress(
        &format!("Creating the Laravel project ({})", template.label()),
        None,
    );
    let mut command = Command::new(&php.cli);
    command
        .arg("-c")
        .arg(&php.ini)
        .arg(&installer)
        .arg("new")
        .arg(slug)
        .arg("--database=sqlite")
        .arg(test_framework.installer_flag())
        .arg("--no-interaction")
        .arg("--no-boost")
        .current_dir(parent)
        .env("PHPRC", &php.ini)
        .env("COMPOSER_HOME", paths.data_dir.join("composer"))
        .env("COMPOSER_NO_INTERACTION", "1")
        .env("COMPOSER_ALLOW_SUPERUSER", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(flag) = template.installer_flag() {
        command.arg(flag);
    }
    let mut extra_paths = vec![composer_path];
    if let Some(node) = node {
        extra_paths.push(node.bin_dir.clone());
    }
    command.env("PATH", path_with(&extra_paths));
    if template.needs_node() {
        command.arg("--npm");
    } else {
        command.arg("--no-node");
    }
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|error| format!("Could not run the Laravel installer: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "The Laravel installer couldn't create the project.\n{}",
            output_tail(&output)
        ));
    }

    progress("Configuring the application", Some(0.82));
    let env = target.join(".env");
    if !env.is_file() {
        let example = target.join(".env.example");
        fs::copy(&example, &env).map_err(|error| format!("Couldn't create .env: {error}"))?;
    }
    let database = target.join("database/database.sqlite");
    if let Some(dir) = database.parent() {
        fs::create_dir_all(dir)
            .map_err(|error| format!("Couldn't create {}: {error}", dir.display()))?;
    }
    if !database.is_file() {
        fs::File::create(&database)
            .map_err(|error| format!("Couldn't create the SQLite database: {error}"))?;
    }
    let database = database.to_string_lossy().replace('\\', "/");
    set_env(
        &env,
        "APP_NAME",
        &format!("\"{}\"", app_name.replace('"', "\\\"")),
    )?;
    set_env(&env, "APP_ENV", "local")?;
    set_env(&env, "APP_DEBUG", "true")?;
    set_env(&env, "APP_URL", url)?;
    set_env(&env, "DB_CONNECTION", "sqlite")?;
    set_env(&env, "DB_DATABASE", &format!("\"{database}\""))?;
    set_env(&env, "SESSION_DRIVER", "file")?;
    set_env(&env, "CACHE_STORE", "file")?;

    progress("Generating the application key", Some(0.88));
    run_artisan(php, target, &["key:generate", "--force"])?;
    progress("Running the first migrations", Some(0.92));
    run_artisan(php, target, &["migrate", "--force"])?;
    // Storage links are nice but can fail on Windows without symlink permission.
    let _ = run_artisan(php, target, &["storage:link"]);

    progress("Laravel is ready", Some(0.96));
    Ok(())
}

/// Set the public URL after the site has its final .localhost domain. Laravel reads .env on
/// each request, so no config cache is involved.
pub fn set_app_url(project: &Path, url: &str) -> Result<(), String> {
    set_env(&project.join(".env"), "APP_URL", url)
}

/// Update a local .test/localhost APP_URL after a Herd site moves to Conite. A real domain is
/// left alone so an imported project that points at production is not rewritten.
pub fn update_local_app_url(project: &Path, url: &str) -> Result<(), String> {
    let env = project.join(".env");
    let Ok(text) = fs::read_to_string(&env) else {
        return Ok(());
    };
    let current = text.lines().find_map(|line| line.strip_prefix("APP_URL="));
    let Some(current) = current else {
        return set_app_url(project, url);
    };
    let local =
        current.contains(".test") || current.contains("localhost") || current.contains("127.0.0.1");
    if local {
        set_env(&env, "APP_URL", url)
    } else {
        Ok(())
    }
}

fn run_artisan(php: &PhpRuntime, project: &Path, args: &[&str]) -> Result<(), String> {
    let mut command = Command::new(&php.cli);
    command
        .arg("-c")
        .arg(&php.ini)
        .arg("artisan")
        .args(args)
        .current_dir(project)
        .env("PHPRC", &php.ini)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|error| format!("Could not run php artisan: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "php artisan {} failed.\n{}",
            args.first().copied().unwrap_or("command"),
            output_tail(&output)
        ))
    }
}

fn output_tail(output: &std::process::Output) -> String {
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    lines
        .iter()
        .skip(lines.len().saturating_sub(30))
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Replace an existing dotenv assignment, including a commented placeholder, or append a new
/// one. Comments and unrelated lines are left alone.
fn set_env(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|error| format!("Couldn't read .env: {error}"))?;
    let assignment = format!("{key}={value}");
    let commented = format!("# {key}=");
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|line| {
            if line.starts_with(&format!("{key}=")) || line.starts_with(&commented) {
                found = true;
                assignment.clone()
            } else {
                line.to_owned()
            }
        })
        .collect();
    if !found {
        lines.push(assignment);
    }
    let mut output = lines.join("\n");
    output.push('\n');
    fs::write(path, output).map_err(|error| format!("Couldn't write .env: {error}"))
}
