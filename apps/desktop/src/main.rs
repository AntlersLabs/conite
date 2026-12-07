#![forbid(unsafe_code)]
// Release builds are GUI apps on Windows; debug builds keep a console for Rune's tooling output.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod view;

use app::{ConiteApp, Page};
use conite_core::{ServiceKind, UpdateInfo};
use rune::{App, AppSpec};

/// Inter carries the UI; CommitMono carries paths, ports and logs. Both ship beside the binary.
static FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/InterVariable.ttf"),
    include_bytes!("../assets/fonts/CommitMono-400-Regular.otf"),
    include_bytes!("../assets/fonts/CommitMono-700-Regular.otf"),
];

/// Named states for headless snapshots and screenshot review.
type Scene = (&'static str, fn(&mut ConiteApp));

static SCENES: &[Scene] = &[
    ("overview", |s| s.runtimes = conite_core::probe_runtimes()),
    ("services", |s| s.page = Page::Services),
    ("sites", |s| s.page = Page::Sites),
    ("runtimes", |s| {
        s.page = Page::Runtimes;
        s.runtimes = conite_core::probe_runtimes();
    }),
    ("logs", |s| s.page = Page::Logs),
    ("settings", |s| s.page = Page::Settings),
    ("add-site", |s| {
        s.page = Page::Sites;
        s.open_add_site();
    }),
    ("theme", |s| {
        s.page = Page::Settings;
        s.open_theme();
    }),
    ("service", |s| {
        s.page = Page::Services;
        s.open_service(ServiceKind::Mysql);
    }),
    ("install", |s| {
        s.page = Page::Services;
        s.open_install(ServiceKind::Mysql);
    }),
    ("update", |s| {
        s.update = Some(UpdateInfo {
            version: "0.1.3".to_owned(),
            tag: "v0.1.3".to_owned(),
            title: "Conite 0.1.3".to_owned(),
            notes: "In-app updates.".to_owned(),
            page_url: "https://github.com/AntlersLabs/conite/releases".to_owned(),
            download_url: "https://github.com/AntlersLabs/conite/releases".to_owned(),
            asset: Some("conite-0.1.3-linux-x86_64.AppImage".to_owned()),
            published_at: None,
        });
        s.update_installing = true;
        s.update_progress = Some((4_400_000, Some(15_700_000)));
    }),
];

fn main() {
    rune::set_app_id("dev.conite.Conite");
    let spec = AppSpec::<ConiteApp> {
        title: "Conite",
        size: (1280.0, 820.0),
        min_size: Some((1000.0, 660.0)),
        init: ConiteApp::new,
        view: view::view,
        scenes: SCENES,
        fonts: FONTS,
        families: ("Inter", "CommitMono"),
        setup: Some(view::setup),
        poll: Some(view::poll),
        on_key: None,
    };
    App::new(spec).on_close(view::on_close).run();
}
