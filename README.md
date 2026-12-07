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
- An automatic Install button that runs the platform package manager: pacman, apt, dnf or
  zypper on Linux; Homebrew on macOS; winget on Windows. The exact command is shown and
  requires confirmation. On Linux desktops without a polkit agent, Conite opens a terminal
  so sudo can ask for the administrator password, then watches for the new binary.
- Binary resolution in a documented order: an explicit path, then Conite's managed
  folder (`~/.local/share/conite/bin`), then the system `PATH`.
- Automatic first-start setup for MySQL/MariaDB and PostgreSQL: the data directory is
  initialized, then the service starts, from the same Start button.
- Generated, self-contained Nginx and Apache configurations.
- Project detection for Laravel, Rails, Phoenix and Django, with framework versions read
  from the manifests the project already has.
- Runtime discovery for PHP, Node.js, Ruby, Elixir and Python.
- Automatic update checks against the project's GitHub Releases: on launch and every six
  hours, the app shows a persistent Update card with a Download button that opens the exact
  platform asset on GitHub.

Next up: managed portable binary downloads, per-site virtual hosts, database provisioning
and one-click project creation.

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
shows an Update card in the sidebar plus an Updates row in Settings. **Download** opens the
best platform asset on GitHub — the AppImage on Linux, the setup installer on Windows — and
falls back to the portable archive. Conite never replaces its own executable or runs an
update without the user downloading and launching it.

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

The Install button is deliberately explicit: it shows the package manager, the package
name, and the exact command before anything runs. Nothing is downloaded or installed
silently.

- **Linux:** uses the distro package manager. If a polkit authentication agent is running,
  the install runs under `pkexec` and its output streams into the dialog. Otherwise Conite
  opens a terminal for the sudo password and watches the managed/system paths for the new
  executable.
- **macOS:** runs Homebrew (`brew install …`) without administrator rights.
- **Windows:** runs winget with the agreement flags, and Windows handles elevation.

Databases initialize automatically on their first start: Conite runs `mysqld
--initialize-insecure`, `mariadb-install-db` or `initdb` against its own data directory,
waits for it to finish, and then starts the service. This is the equivalent of Laragon
shipping a pre-initialized MariaDB — no separate “Initialize” step is needed for normal use.

Some distributions start the new service automatically. If that service takes the default
port, stop the system service or change Conite's port in service settings.

## Tests

```sh
cargo test --workspace
```

The suite covers the parts that must not lie: framework detection for the four target
frameworks, the site registry, the installer state machine against fake plans (success,
failure, exit code and binary discovery), and a real supervisor round trip against a fake
service (start, status, stdout/stderr capture, log-file formatting, graceful stop, and the
actionable "not installed" error). The UI is checked the way Rune intends: render each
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
