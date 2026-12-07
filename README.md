# Conite

[![CI](https://github.com/AntlersLabs/conite/actions/workflows/ci.yml/badge.svg)](https://github.com/AntlersLabs/conite/actions/workflows/ci.yml)
[![Release](https://github.com/AntlersLabs/conite/actions/workflows/release.yml/badge.svg)](https://github.com/AntlersLabs/conite/actions/workflows/release.yml)

A fast, native local development environment for Laravel, Ruby on Rails, Phoenix and
Django — a modern take on Laragon, written in Rust and rendered on the GPU with
[Rune](https://github.com/anomalyco/rune). No Electron, no Chromium, no webview.

Conite runs the services a project needs directly on the machine:

| Service | Default port | Used by |
| --- | --- | --- |
| MySQL / MariaDB | 3306 | Laravel, PHP |
| PostgreSQL | 5432 | Rails, Phoenix, Django |
| Redis | 6379 | Any framework |
| Nginx | 80 | Default web front end |
| Apache | 8080 | Alternative web front end |

## Status

This is the **foundation milestone**. What works today:

- A native Rune dashboard with light, dark and system appearance, and all 47 OpenCode
  themes from the supplied design assets.
- A real service supervisor: start, stop, restart, per-service ports, autostart,
  process-group shutdown, live stdout/stderr capture and log files.
- An automatic Install button. **Windows** downloads the vendor's official portable ZIP
  (MySQL from Oracle's archive, PostgreSQL from EnterpriseDB, Redis from its GitHub
  release, Nginx from nginx.org, Apache from Apache Lounge), verifies it and extracts it
  into Conite's managed folder with no administrator prompt. **Linux** uses pacman, apt,
  dnf or zypper; **macOS** uses Homebrew. The source, version and exact command are shown
  before anything runs. On Linux desktops without a polkit agent, Conite opens a terminal
  so sudo can ask for the administrator password, then watches for the new binary.
- Binary resolution in a documented order: an explicit path, then Conite's managed
  folder (`~/.local/share/conite/bin`), then the system `PATH`.
- Automatic first-start setup for MySQL/MariaDB and PostgreSQL: the data directory is
  initialized, then the service starts, from the same Start button.
- A live **Resources** page: per-service RAM, CPU and process count, three-minute memory
  sparklines, and system-wide memory pressure. Sampling includes each service's whole
  process tree and runs every two seconds only while something is running.
- **Create a Laravel or Rust project** from the Sites page. Laravel offers React, Vue,
  Svelte, Livewire or blank starter kits; Rust offers Axum or Actix Web. Conite downloads
  managed PHP, Composer, Node.js, Rust, nginx and the project's dependencies as needed,
  builds the app, registers the site and serves it at `http://<name>.localhost`.
  No terminal or separate installer is needed on Windows.
- **Herd migration**: **Import Herd** scans Herd's parked paths and linked-site symlinks and
  registers the projects without moving them. Each site is served at `.localhost` and also
  has a `.test` vhost alias for machines that still have a .test DNS layer.
- Generated, self-contained Nginx and Apache configurations.
- Project detection for Laravel, Rails, Phoenix and Django, with framework versions read
  from the manifests the project already has.
- Runtime discovery for PHP, Node.js, Ruby, Elixir and Python.
- Automatic updates from the project's GitHub Releases: on launch and every six hours the
  app checks for a newer release. **Update now** downloads it with live progress, replaces
  the AppImage or Linux binary atomically, or hands off to the Windows installer, then
  restarts Conite. No browser and no manual download.

Next up: MySQL/Postgres database provisioning for new sites, Go and
Rails/Phoenix/Django project creation, and PHP-FPM instead of the built-in PHP development
server behind nginx.

## Run it

```sh
cargo run -p conite
```

Build a release binary:

```sh
cargo build --release -p conite
```

The debug build keeps Rune's headless tooling, so a screen can be rendered to PNG without
a display:

```sh
cargo run -p conite -- --snap /tmp/conite.png
```

A local build points updates at `AntlersLabs/conite` by default. To point it at a fork
without rebuilding:

```sh
CONITE_GITHUB_REPO=your-user/conite cargo run -p conite
```

## Releases and updates

Pushing a tag starts `.github/workflows/release.yml`:

```sh
# bump [workspace.package] version in Cargo.toml, then:
git tag v0.2.0
git push origin v0.2.0
```

The workflow refuses a tag that doesn't match `Cargo.toml`, builds on Ubuntu 22.04 and
Windows, and publishes:

- `conite-<version>-linux-x86_64.AppImage` (primary Linux build)
- `conite-<version>-linux-x86_64.tar.gz` (portable fallback)
- `conite-<version>-windows-x86_64-setup.exe` (per-user installer, no admin prompt)
- `conite-<version>-windows-x86_64.exe` (portable single executable)

CI stamps the repository into the binary via `CONITE_GITHUB_REPO`. At launch and every six
hours, the app asks GitHub for the latest release, compares it with its own version, and
shows an Update card in the sidebar plus an Updates row in Settings. **Update now**
downloads the asset that matches how this copy was installed and applies it:

- **AppImage:** downloads to the AppImage's folder, verifies the length, makes it
  executable, atomically replaces the running file and starts the new AppImage.
- **Linux tar.gz:** extracts just the `conite` binary, replaces the running executable and
  starts it.
- **Windows setup install:** downloads `-setup.exe` and starts a hidden helper that waits for
  Conite to exit, runs the installer silently, and launches the updated app.
- **Windows portable exe:** a helper waits for exit, swaps the exe and relaunches it.

The update runs only after the user presses **Update now**; nothing is downloaded in the
background beyond the release metadata. The UI shows bytes, percentage and "will restart
automatically". A read-only installation (a distro package, or an AppImage in `/opt`) falls
back to opening the release page with a clear explanation.

For unattended machines, set `CONITE_UPDATE_ON_LAUNCH=1` to apply an available update as
soon as the check finds it. Running services stop when Conite restarts.

AppImages may need FUSE on the host; if it is unavailable, run the AppImage with
`--appimage-extract-and-run`. The tar.gz is there for systems that prefer an extracted
binary.

Both release targets are x86_64. Linux needs a Vulkan-capable driver (or the CPU fallback),
the usual X11/Wayland libraries, and OpenSSL 3; Windows needs the standard MSVC runtime.
macOS code paths exist but are not part of the release workflow yet.

The update repository must be public: the app checks the GitHub API anonymously. Private
repositories return 404 and simply appear as "no release yet". A local release build can
stamp its repository with:

```sh
CONITE_GITHUB_REPO=your-user/conite cargo build --release -p conite
```

### Installing services

The Install button is deliberately explicit: it shows the source, version and exact
command or URL before anything runs. Nothing is installed silently.

- **Linux:** uses the distro package manager. If a polkit authentication agent is running,
  the install runs under `pkexec` and its output streams into the dialog. Otherwise Conite
  opens a terminal for the sudo password and watches the managed/system paths for the new
  executable.
- **macOS:** runs Homebrew (`brew install …`) without administrator rights.
- **Windows:** downloads an official portable build and extracts it to
  `%APPDATA%\conite\bin\<service>-<version>`, then pins that executable in the service
  settings. No winget, no elevation, no system-wide install:
  - MySQL 8.4.3 from `cdn.mysql.com/archives/mysql-8.4`
  - PostgreSQL 17.2 from EnterpriseDB's Windows binaries
  - Redis 5.0.14.1 from `tporadowski/redis`
  - Nginx 1.27.3 from `nginx.org/download`
  - Apache 2.4.71 from Apache Lounge

  The previous `winget` plan remains only as a fallback if a catalog entry is unavailable.
  If a system package is already detected but cannot initialize its data directory, the
  service's **Official build → Install** action downloads the vendor build and pins it
  without touching the system package.

  Service processes are started with `CREATE_NO_WINDOW`, so Windows Terminal does not attach
  a tab to MySQL, PostgreSQL, Redis, Nginx or Apache. Closing a terminal can no longer stop a
  running service; services stop only from Conite.

Databases initialize automatically on their first start: Conite runs `mysqld
--initialize-insecure`, `mariadb-install-db` or `initdb` against its own data directory,
waits for it to finish, and then starts the service. This is the equivalent of Laragon
shipping a pre-initialized MariaDB — no separate “Initialize” step is needed for normal use.

Some distributions start the new service automatically. If that service takes the default
port, stop the system service or change Conite's port in service settings.

### Creating a project

The **New project** action on Sites (or the Overview) asks for a project type, a name and a
parent folder. Everything else is automatic.

For **Laravel**:

1. Managed PHP is downloaded if this is the first project: the official NTS build from
   windows.php.net on Windows, or a static CLI build from static-php.dev on Linux and macOS.
2. Composer is downloaded into Conite's folder.
3. nginx is installed through the same managed download/package-manager path as the
   Services page, then started.
4. React, Vue, Svelte and Livewire kits also get Node.js; blank Laravel skips Node.
5. The official `laravel/installer` creates the project with the chosen starter kit,
   testing framework (`--pest` or `--phpunit`) and SQLite. Starter kits run npm install and
   npm run build automatically.
6. `.env` gets an `APP_URL`, a SQLite database and the project name; the application key is
   generated and the first migrations run.
7. The site is registered and started. Conite opens its `.localhost` address in the browser.

For **Rust** (Axum or Actix Web):

1. The official `rustup-init` is downloaded into Conite's folder and installs a minimal
   stable toolchain under `<data>/bin/rust`; no system Rust is required.
2. Conite writes a small `Cargo.toml`, `src/main.rs` and `.gitignore`.
3. `cargo build --release` downloads crates and builds the server.
4. The binary is registered as a site and started on a loopback port behind nginx.
5. On Windows, Rust still needs the Microsoft Visual Studio C++ Build Tools; the project
   dialog says so before anything downloads.

### Managed resources

Conite's Windows path is fully managed; nothing is installed system-wide:

| Resource | Source |
|---|---|
| MySQL | Oracle archive CDN |
| PostgreSQL | EnterpriseDB Windows binaries |
| Redis | tporadowski/redis GitHub release |
| nginx | nginx.org official Windows zip |
| Apache | Apache Lounge |
| PHP | windows.php.net official NTS zip |
| Node.js | nodejs.org official zip |
| Rust | static.rust-lang.org rustup |
| Composer | getcomposer.org phar |

Linux/macOS also manage PHP, Node.js, Rust and Composer. Their nginx and database services
use the distro/Homebrew package manager, because nginx and the database vendors do not
publish generic portable bundles for every Linux distribution.

The responsibility split is deliberately boring: PHP and Composer live under Conite's data
folder, nginx stays a supervised service, and the project is an ordinary folder you can open
in an editor. Nothing is installed system-wide on Windows.

Serving uses PHP's built-in development server as a child process behind an nginx virtual
host. That keeps the first-project path reliable on both Windows and Unix without requiring
PHP-FPM configuration; an FPM backend can replace it without changing the project or URL
model.

Sites added with **Add site** can use the same Start/Open path once they are registered.
Project creation currently targets Laravel; Rails, Phoenix and Django are still detected but
not provisioned or served automatically.

### Domains and Herd migration

Conite serves each project on `<name>.localhost`, which modern browsers resolve to loopback
without editing hosts. The nginx site also has a `<name>.test` alias; it works when the
machine already has a .test DNS/hosts layer (for example while Herd is still installed).
Conite deliberately does not modify the Windows hosts file or install a privileged DNS
service, so `.test` is not automatic on a clean machine.

The nginx listener follows the nginx service port. When that port is 80 the URL has no
port; when it falls back to 8080 (busy or privileged port), the URL includes `:8080`.

**Import Herd** reads Herd's Valet-style `config.json`, parked directories and linked-site
symlinks, then registers every PHP project it finds. Project folders are not moved and
nothing is duplicated. Conite updates a local `.test`/`localhost` `APP_URL` in `.env` to
the new `.localhost` URL when the site starts; a real production domain is left alone.
Database contents, Herd's PHP version pins and Herd services are not migrated automatically.




## Tests

```sh
cargo test --workspace
```

The suite covers the parts that must not lie: framework detection for the four target
frameworks, the site registry, the installer state machine against fake plans (success,
failure, exit code and binary discovery), a real supervisor round trip against a fake
service (start, status, stdout/stderr capture, log-file formatting, graceful stop, and the
actionable "not installed" error), first-start MySQL initialization, live resource
sampling against a real fake service process, site start/stop with a generated nginx vhost,
managed PHP/Composer/Node/Rust provisioning, real Laravel and React starter-kit creation,
a real Axum/Actix build, and local HTTP round trips of the updater's AppImage/tar
replacement and the portable ZIP download/extract/select path. The UI is checked the way Rune intends: render each
scene headlessly to a PNG and inspect it.

## Where things live

Conite follows each platform's standard directories:

| What | Linux | macOS | Windows |
| --- | --- | --- | --- |
| Configuration | `~/.config/conite` | `~/Library/Application Support/conite` | `%APPDATA%\conite` |
| Data, logs, managed binaries | `~/.local/share/conite` | `~/Library/Application Support/conite` | `%LOCALAPPDATA%\conite` |

The configuration is one readable JSON file, `conite.json`, with services, sites and
preferences.

## Architecture

```
conite/
├── apps/desktop/                 # the Rune application: window, pages and dialogs
│   ├── packaging/                # AppImage entrypoint/desktop file and Inno Setup script
│   ├── assets/fonts/             # Inter (UI) and CommitMono (code, paths, logs)
│   └── src/
│       ├── app.rs                # app state, event pump and user actions
│       └── view/                 # chrome, six pages and dialogs
├── crates/conite-core/           # UI-free engine: config, detection, supervisor
│   └── src/
│       ├── engine.rs             # process lifecycle, logs, site registry
│       ├── framework.rs          # Laravel/Rails/Phoenix/Django detection
│       ├── runtime.rs            # PHP/Node/Ruby/Elixir/Python discovery
│       ├── update.rs             # GitHub Releases check and platform asset choice
│       ├── install.rs            # package-manager plans and the terminal fallback
│       ├── service.rs            # the five services and their install hints
│       └── detect.rs             # binary resolution order
└── crates/conite-ui/             # design system: palette, themes, type, controls, marks
    ├── src/brands.rs             # service and framework marks
    └── src/palette.rs            # v2 tokens resolved from the theme assets
```

`conite-core` is deliberately UI-free. It owns the configuration and the child
processes and reports changes over an event channel, so a CLI or a different front end can
drive the same engine.

### Process model

Every service is a direct child process in its own process group. Conite asks the process
group to stop with `SIGTERM` (Windows: `taskkill /T`), waits, then forces it with
`SIGKILL`. Output is streamed from stdout and stderr into the Logs page and appended to
`<data>/logs/<service>.log` for later reading.

## Design

The palette, themes, type scale and component language come from OpenCode's design system,
copied from `anomalyco/opencode-rune` (MIT, © 2026 Anomaly) and adapted for Conite. The
theme JSON files are generated upstream and are not hand-edited, so Conite never invents
its own colours: it resolves the same tokens the official app uses.

Service and framework marks are from [Simple Icons](https://simpleicons.org) (CC0), with
MySQL's dolphin taken from [SVGL](https://svgl.app), tinted with each brand's own colour.

The Conite mark is the project's own `apps/desktop/assets/conite.svg`, rendered by Rune's
SVG rasterizer at run time. Its white facet is swapped for the theme's dark ink in light
mode, so the mark reads on both backgrounds.

## Licence

MIT. See `LICENSE.opencode-rune` for the upstream design-system licence and the font
licences in `apps/desktop/assets/fonts`.
