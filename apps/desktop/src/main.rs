#![forbid(unsafe_code)]
// Release builds are GUI apps on Windows; debug builds keep a console for Rune's tooling output.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod view;

use app::{ConiteApp, Modal, Page, ProjectCreation};
use std::collections::VecDeque;

use crate::app::ResourcePoint;
use conite_core::{
    ProjectKind, ResourceSnapshot, ServiceKind, ServiceResource, ServiceStatus, UpdateInfo,
};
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
    ("overview", |s| {
        s.runtimes = conite_core::probe_runtimes_at(s.core.paths())
    }),
    ("services", |s| s.page = Page::Services),
    ("resources", |s| {
        s.page = Page::Resources;
        for (index, service) in s.services.iter_mut().enumerate() {
            if index < 4 {
                service.status = ServiceStatus::Running {
                    pid: 4_000 + index as u32,
                };
            }
        }
        let mib = 1024 * 1024;
        s.resources = ResourceSnapshot {
            services: vec![
                ServiceResource {
                    kind: ServiceKind::Mysql,
                    cpu: 3.4,
                    memory: 412 * mib,
                    processes: 1,
                },
                ServiceResource {
                    kind: ServiceKind::Postgres,
                    cpu: 0.6,
                    memory: 86 * mib,
                    processes: 7,
                },
                ServiceResource {
                    kind: ServiceKind::Redis,
                    cpu: 0.2,
                    memory: 14 * mib,
                    processes: 1,
                },
                ServiceResource {
                    kind: ServiceKind::Nginx,
                    cpu: 1.1,
                    memory: 28 * mib,
                    processes: 3,
                },
            ],
            system_memory_total: 32 * 1024 * mib,
            system_memory_used: 13 * 1024 * mib,
            system_cpu: 18.4,
        };
        for (index, kind) in [
            ServiceKind::Mysql,
            ServiceKind::Postgres,
            ServiceKind::Redis,
            ServiceKind::Nginx,
        ]
        .into_iter()
        .enumerate()
        {
            let base = [412, 86, 14, 28][index] * mib;
            let mut history = VecDeque::new();
            for sample in 0..45u64 {
                let wobble = (sample * 13 + index as u64 * 7) % 11;
                history.push_back(ResourcePoint {
                    memory: base + wobble * mib,
                });
            }
            s.resource_history.insert(kind, history);
        }
    }),
    ("sites", |s| s.page = Page::Sites),
    ("runtimes", |s| {
        s.page = Page::Runtimes;
        s.runtimes = conite_core::probe_runtimes_at(s.core.paths());
    }),
    ("terminal", |s| s.page = Page::Terminal),
    ("logs", |s| s.page = Page::Logs),
    ("settings", |s| s.page = Page::Settings),
    ("add-site", |s| {
        s.page = Page::Sites;
        s.open_add_site();
    }),
    ("new-project", |s| {
        s.page = Page::Sites;
        s.open_new_project();
    }),
    ("new-rust-project", |s| {
        s.page = Page::Sites;
        s.open_new_project();
        if let Some(Modal::NewProject(form)) = &mut s.modal {
            form.kind = ProjectKind::Axum;
        }
    }),
    ("project-progress", |s| {
        s.page = Page::Sites;
        s.modal = Some(Modal::Project(Box::new(ProjectCreation {
            name: "my-app".to_owned(),
            stage: "Creating the Laravel project (downloading packages)".to_owned(),
            progress: Some(0.62),
            lines: [
                "Preparing PHP",
                "Preparing Composer",
                "Preparing nginx",
                "Creating the Laravel project",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            outcome: None,
            error: None,
        })));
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
