//! The dashboard pages.

use std::collections::VecDeque;

use conite_core::{
    Appearance, Category, DomainMode, Framework, InstallState, RuntimeInfo, ServiceKind,
    ServiceResource, ServiceSnapshot, ServiceStatus, Site,
};
use conite_ui::brands;
use conite_ui::components::{
    card, dot, empty, field_label, framework_chip, kv, quiet_button, section, tile,
};
use conite_ui::icons::PLAY;
use conite_ui::palette::{Pal, over};
use conite_ui::style::{
    BODY, CODE, CODE_SMALL, FIGURE, H1, H3, MICRO, PAGE_PAD, UI, UI_MED, UI_SMALL,
};
use conite_ui::themes;
use rune::{Color, El, Icon, ScrollSpec, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButtonVariant, Kit, Progress, Switch, TextInput,
};
use rune_theme_opencode::icons as ic;

use super::{
    action_button, framework_brand, icon_action, runtime_brand, service_brand, status_color,
    status_widget, update_fraction, update_progress_text,
};
use crate::app::{
    ConiteApp, Editor, Page, ResourcePoint, ServiceFilter, TerminalLine, TerminalLineKind, duration,
};

// ---------------------------------------------------------------------------
// Overview
// ---------------------------------------------------------------------------

pub fn overview(s: &ConiteApp, p: &Pal, k: &Kit, dark: bool) -> El {
    let running = s.running();
    let hero = card(p)
        .w_full()
        .padding(20.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(24.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(7.0)
                        .child(
                            row()
                                .gap(7.0)
                                .items_center()
                                .child(dot(if running > 0 { p.success } else { p.faint }, 8.0))
                                .child(text("LOCAL ENVIRONMENT".to_owned()).font(MICRO).color(p.faint).text_case(rune::TextCase::Uppercase)),
                        )
                        .child(text("Everything your stack needs, one window.".to_owned()).font(H1).color(p.text))
                        .child(
                            text(
                                "MySQL, PostgreSQL, Redis, Nginx and Apache with Laravel, Rails, Phoenix and Django projects detected automatically."
                                    .to_owned(),
                            )
                            .font(BODY)
                            .color(p.muted)
                            .max_w(560.0)
                            .wrap(),
                        ),
                )
                .child(
                    col()
                        .gap(10.0)
                        .items_end()
                        .child(
                            row()
                                .gap(6.0)
                                .items_end()
                                .child(text(running.to_string()).font(FIGURE).color(p.text))
                                .child(text(format!("/ {}", s.services.len())).font(UI).color(p.faint).pb(4.0)),
                        )
                        .child(text("services running".to_owned()).font(UI_SMALL).color(p.muted)),
                ),
        );

    let stats = row()
        .w_full()
        .gap(12.0)
        .child(stat(
            p,
            &ic::SERVER,
            "Services",
            &format!("{running}/{}", s.services.len()),
            "up and serving",
        ))
        .child(stat(
            p,
            &ic::GLOBE,
            "Sites",
            &s.sites.len().to_string(),
            "projects registered",
        ))
        .child(stat(
            p,
            &ic::CODE,
            "Runtimes",
            &format!(
                "{}/{}",
                s.runtimes.iter().filter(|r| r.available()).count(),
                s.runtimes.len().max(5)
            ),
            "toolchains found",
        ))
        .child(stat(
            p,
            &ic::OUTLINE_ROTATE_CLOCKWISE,
            "Uptime",
            &duration(s.core.uptime()),
            "this session",
        ));

    let services = section(
        p,
        "Services",
        Some(&format!("{running} of {} running", s.services.len())),
        Some(quiet_button(
            k,
            "Manage",
            Some(&ic::CHEVRON_RIGHT),
            |s: &mut ConiteApp, _tx| s.page = Page::Services,
        )),
    );

    let first_row = row()
        .w_full()
        .gap(12.0)
        .child(service_card(p, k, dark, s, ServiceKind::Mysql))
        .child(service_card(p, k, dark, s, ServiceKind::Postgres))
        .child(service_card(p, k, dark, s, ServiceKind::Redis));
    let second_row = row()
        .w_full()
        .gap(12.0)
        .child(service_card(p, k, dark, s, ServiceKind::Nginx))
        .child(service_card(p, k, dark, s, ServiceKind::Apache))
        .child(
            col()
                .grow(1.0)
                .h(158.0)
                .center()
                .gap(8.0)
                .radius(12.0)
                .border(1.0, p.border)
                .border_dash(5.0, 4.0)
                .cursor(rune::Cursor::Pointer)
                .hover_fill(p.hover)
                .on_press(|s: &mut ConiteApp| s.open_add_site())
                .child(icon(&ic::PLUS, 18.0).color(p.icon_muted))
                .child(text("Add a site".to_owned()).font(UI_MED).color(p.muted)),
        );

    let lower = row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(
            col()
                .grow(1.0)
                .gap(12.0)
                .child(sites_section(s, p, k, dark)),
        )
        .child(
            col()
                .w(310.0)
                .gap(12.0)
                .child(quick_actions(s, p))
                .child(system_card(s, p)),
        );

    scroll_page(vec![hero, stats, services, first_row, second_row, lower])
}

// ---------------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------------

pub fn resources(s: &ConiteApp, p: &Pal, k: &Kit, dark: bool) -> El {
    let sampled = &s.resources.services;
    if sampled.is_empty() {
        return scroll_page(vec![empty(
            p,
            &conite_ui::icons::RESOURCES,
            "Nothing to measure yet",
            "Start a service to see live CPU and memory. If nothing is installed, open Services and install one first.",
            Some(action_button(
                k,
                "Open Services",
                ButtonVariant::Outline,
                Some(&ic::SERVER),
                |s, _tx| s.page = Page::Services,
            )),
        )]);
    }

    let service_memory: u64 = s.resources.services.iter().map(|r| r.memory).sum();
    let service_cpu: f32 = s.resources.services.iter().map(|r| r.cpu).sum();
    let processes: usize = s.resources.services.iter().map(|r| r.processes).sum();
    let total = s.resources.system_memory_total;
    let used = s.resources.system_memory_used;
    let system_fraction = (total > 0).then(|| (used as f32 / total as f32).clamp(0.0, 1.0));
    let service_percent = if total > 0 {
        format!(
            "{:.1}% of system RAM",
            service_memory as f64 * 100.0 / total as f64
        )
    } else {
        "sampling…".to_owned()
    };
    let system_memory = if total > 0 {
        format!("of {} used", bytes(total))
    } else {
        "sampling…".to_owned()
    };

    let stats = row()
        .w_full()
        .gap(12.0)
        .child(resource_stat(
            p,
            &ic::ARCHIVE,
            "System memory",
            &if total > 0 {
                bytes(used)
            } else {
                "Sampling…".to_owned()
            },
            &system_memory,
        ))
        .child(resource_stat(
            p,
            &ic::SERVER,
            "Service memory",
            &bytes(service_memory),
            &service_percent,
        ))
        .child(resource_stat(
            p,
            &conite_ui::icons::RESOURCES,
            "Service CPU",
            &cpu_value(service_cpu),
            &format!("across {processes} processes"),
        ))
        .child(resource_stat(
            p,
            &ic::OUTLINE_ROTATE_CLOCKWISE,
            "System CPU",
            &cpu_value(s.resources.system_cpu),
            "all processes",
        ));

    let pressure = card(p)
        .w_full()
        .padding(16.0)
        .gap(9.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(10.0)
                .child(text("Memory pressure".to_owned()).font(UI_MED).color(p.text))
                .child(el().grow(1.0))
                .child(
                    text(format!("{} / {}", bytes(used), bytes(total)))
                        .font(CODE_SMALL)
                        .color(p.muted),
                ),
        )
        .child(Progress::new(system_fraction).build(k))
        .child(
            text(
                "System RAM used by every process on this machine. Service memory is the share Conite started."
                    .to_owned(),
            )
            .font(UI_SMALL)
            .color(p.faint)
            .wrap(),
        );

    let mut table = card(p)
        .w_full()
        .padding(18.0)
        .gap(0.0)
        .child(section(
            p,
            "Services",
            Some(&format!("{} running · sampled every 2s", sampled.len())),
            None,
        ))
        .child(el().h(12.0))
        .child(resource_header(p));
    for (index, service) in sampled.iter().enumerate() {
        if index > 0 {
            table = table.child(el().w_full().h(1.0).fill(p.border));
        }
        table = table.child(resource_row(s, p, dark, service));
    }
    table = table.child(el().h(14.0)).child(
        text(
            "CPU is the combined load of the service's whole process tree and can exceed 100% on a multi-core machine. Sparklines cover the last three minutes."
                .to_owned(),
        )
        .font(UI_SMALL)
        .color(p.faint)
        .wrap(),
    );

    scroll_page(vec![stats, pressure, table])
}

fn resource_stat(p: &Pal, glyph: &'static Icon, label: &str, value: &str, detail: &str) -> El {
    card(p)
        .grow(1.0)
        .padding(15.0)
        .gap(5.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(7.0)
                .child(icon(glyph, 13.0).color(p.icon_muted))
                .child(
                    text(label.to_owned())
                        .font(MICRO)
                        .color(p.faint)
                        .text_case(rune::TextCase::Uppercase),
                ),
        )
        .child(text(value.to_owned()).font(FIGURE).color(p.text))
        .child(text(detail.to_owned()).font(UI_SMALL).color(p.muted).wrap())
}

fn resource_header(p: &Pal) -> El {
    row()
        .w_full()
        .px(4.0)
        .pb(4.0)
        .gap(12.0)
        .child(
            text("SERVICE".to_owned())
                .font(MICRO)
                .color(p.faint)
                .grow(1.0),
        )
        .child(metric_header(p, "MEMORY", 100.0))
        .child(metric_header(p, "CPU", 80.0))
        .child(metric_header(p, "PROCESSES", 80.0))
        .child(metric_header(p, "LAST 3 MIN", 150.0))
}

fn metric_header(p: &Pal, label: &str, width: f32) -> El {
    col().w(width).items_end().child(
        text(label.to_owned())
            .font(MICRO)
            .color(p.faint)
            .text_case(rune::TextCase::Uppercase),
    )
}

fn resource_row(s: &ConiteApp, p: &Pal, dark: bool, resource: &ServiceResource) -> El {
    let kind = resource.kind;
    let (glyph, brand) = service_brand(kind);
    let color = brands::brand_color(brand, dark);
    let snap = s.service(kind);
    let name = snap.map(|service| service.name).unwrap_or(kind.name());
    let status = if resource.processes > 0 {
        "Running".to_owned()
    } else {
        snap.map(|service| service.status.label())
            .unwrap_or("Stopped")
            .to_owned()
    };
    let spark = s
        .resource_history
        .get(&kind)
        .filter(|history| !history.is_empty())
        .map(|history| sparkline(p, history, color, 150.0, 28.0))
        .unwrap_or_else(|| text("sampling…".to_owned()).font(UI_SMALL).color(p.faint));

    row()
        .w_full()
        .py(10.0)
        .gap(12.0)
        .items_center()
        .child(tile(p, glyph, color, 32.0))
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text(name.to_owned()).font(UI_MED).color(p.text))
                .child(text(status).font(UI_SMALL).color(p.muted)),
        )
        .child(metric(p, &bytes(resource.memory), 100.0))
        .child(metric(p, &cpu_value(resource.cpu), 80.0))
        .child(metric(p, &resource.processes.to_string(), 80.0))
        .child(el().w(150.0).child(spark))
}

fn metric(p: &Pal, value: &str, width: f32) -> El {
    col()
        .w(width)
        .items_end()
        .child(text(value.to_owned()).font(CODE).color(p.text))
}

fn sparkline(
    p: &Pal,
    history: &VecDeque<ResourcePoint>,
    color: Color,
    width: f32,
    height: f32,
) -> El {
    let mut chart = row().w(width).h(height).items_end().gap(1.0);
    if history.is_empty() {
        return chart.child(el().w_full().h(1.0).fill(p.border));
    }
    let count = history.len().min(60);
    let start = history.len() - count;
    let max = history
        .iter()
        .skip(start)
        .map(|point| point.memory)
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let gap = 1.0;
    let bar = ((width - gap * (count.saturating_sub(1)) as f32) / count as f32).max(1.0);
    for point in history.iter().skip(start) {
        let bar_height = ((point.memory as f32 / max) * (height - 2.0)).max(2.0);
        chart = chart.child(
            el().w(bar)
                .h(bar_height)
                .radius(1.0)
                .fill(color.alpha(0.55)),
        );
    }
    chart
}

fn bytes(value: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = value as f64;
    if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.0} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{value:.0} B")
    }
}

fn cpu_value(value: f32) -> String {
    if value <= 0.0 {
        "0%".to_owned()
    } else if value < 0.1 {
        "<0.1%".to_owned()
    } else {
        format!("{value:.1}%")
    }
}

fn stat(p: &Pal, glyph: &'static Icon, label: &str, value: &str, detail: &str) -> El {
    card(p)
        .grow(1.0)
        .padding(15.0)
        .gap(5.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(7.0)
                .child(icon(glyph, 13.0).color(p.icon_muted))
                .child(
                    text(label.to_owned())
                        .font(MICRO)
                        .color(p.faint)
                        .text_case(rune::TextCase::Uppercase),
                ),
        )
        .child(text(value.to_owned()).font(FIGURE).color(p.text))
        .child(text(detail.to_owned()).font(UI_SMALL).color(p.muted))
}

fn service_card(p: &Pal, k: &Kit, dark: bool, s: &ConiteApp, kind: ServiceKind) -> El {
    let Some(service) = s.service(kind) else {
        return el();
    };
    let (glyph, brand) = service_brand(kind);
    let color = brands::brand_color(brand, dark);
    let running = service.running();
    let busy = service.busy();
    let installing = service.installing();
    let install_failed = service.install_state.failed() && !service.installed();
    let status = if installing {
        "Installing".to_owned()
    } else if install_failed {
        "Install failed".to_owned()
    } else if !service.installed() {
        "Not installed".to_owned()
    } else {
        service.status.label().to_owned()
    };
    let tint = if installing {
        p.warning
    } else if install_failed {
        p.danger
    } else {
        status_color(p, &service.status)
    };
    let status_icon = if installing {
        rune_kit::Spinner::new()
            .size(11.0)
            .color(p.warning)
            .build(k)
    } else {
        dot(tint, 8.0)
    };
    let mut status_row = row()
        .w_full()
        .items_center()
        .gap(10.0)
        .child(tile(p, glyph, color, 34.0))
        .child(el().grow(1.0))
        .child(status_icon)
        .child(text(status).font(UI_SMALL).color(if service.installed() {
            p.muted
        } else {
            p.faint
        }));
    if let InstallState::Failed { message } = &service.install_state {
        status_row = status_row.help(message.clone());
    }

    let mut action = if installing {
        pending_button(k, "Installing…")
    } else if !service.installed() {
        action_button(
            k,
            "Install",
            ButtonVariant::Outline,
            Some(&ic::DOWNLOAD),
            move |s, _tx| s.open_install(kind),
        )
    } else if running {
        action_button(
            k,
            "Stop",
            ButtonVariant::Outline,
            Some(&ic::STOP),
            move |s, tx| s.stop(kind, tx),
        )
    } else {
        action_button(
            k,
            "Start",
            ButtonVariant::Ghost,
            Some(&conite_ui::icons::PLAY),
            move |s, tx| s.start_service(kind, tx),
        )
    };
    if busy {
        action = action_button(k, "Working…", ButtonVariant::Ghost, None, |_, _| {});
    }

    card(p)
        .grow(1.0)
        .h(158.0)
        .padding(15.0)
        .gap(9.0)
        .child(status_row)
        .child(
            col()
                .gap(2.0)
                .child(text(service.name.to_owned()).font(H3).color(p.text))
                .child(
                    text(service.tagline.to_owned())
                        .font(UI_SMALL)
                        .color(p.muted),
                ),
        )
        .child(el().grow(1.0))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(format!(":{}", service.port))
                        .font(CODE_SMALL)
                        .color(p.faint),
                )
                .child(el().grow(1.0))
                .child(action),
        )
}

fn sites_section(s: &ConiteApp, p: &Pal, k: &Kit, dark: bool) -> El {
    let head = section(
        p,
        "Sites",
        Some("Detected projects"),
        Some(quiet_button(
            k,
            "View all",
            Some(&ic::CHEVRON_RIGHT),
            |s: &mut ConiteApp, _tx| s.page = Page::Sites,
        )),
    );
    let body = if s.sites.is_empty() {
        card(p).padding(0.0).w_full().child(empty(
            p,
            &ic::GLOBE,
            "No sites yet",
            "Create a Laravel app and Conite provisions PHP, nginx and the database for you. You can also add an existing project folder.",
            Some(
                row()
                    .gap(6.0)
                    .child(action_button(
                        k,
                        "Create a project",
                        ButtonVariant::Submit,
                        Some(&ic::PLUS),
                        |s, _tx| s.open_new_project(),
                    ))
                    .child(action_button(
                        k,
                        "Add existing folder",
                        ButtonVariant::Outline,
                        Some(&ic::FOLDER_ADD_LEFT),
                        |s, _tx| s.open_add_site(),
                    )),
            ),
        ))
    } else {
        let mut list = card(p).w_full().padding(4.0);
        for (i, site) in s.sites.iter().take(4).enumerate() {
            if i > 0 {
                list = list.child(el().w_full().h(1.0).fill(p.border));
            }
            list = list.child(compact_site_row(p, k, dark, site));
        }
        list
    };
    col().w_full().gap(10.0).child(head).child(body)
}

fn compact_site_row(p: &Pal, k: &Kit, dark: bool, site: &Site) -> El {
    let (glyph, color) = match framework_brand(site.framework) {
        Some((glyph, id)) => (glyph, brands::brand_color(id, dark)),
        None => (&ic::FOLDER, p.icon_muted),
    };
    row()
        .key(format!("site-{}", site.id))
        .w_full()
        .h(52.0)
        .px(10.0)
        .gap(10.0)
        .items_center()
        .radius(8.0)
        .hover_fill(p.hover)
        .child(
            el().size(28.0, 28.0)
                .radius(7.0)
                .center()
                .fill(over(p.layer1, color, if dark { 0.14 } else { 0.08 }))
                .child(icon(glyph, 15.0).color(color)),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(1.0)
                .child(
                    text(site.name.clone())
                        .font(UI_MED)
                        .color(p.text)
                        .truncate(),
                )
                .child(
                    text(site.path.to_string_lossy().to_string())
                        .font(CODE_SMALL)
                        .color(p.faint)
                        .truncate(),
                ),
        )
        .child(text(site.label()).font(UI_SMALL).color(p.muted))
        .child(icon_action(
            k,
            &ic::GLOBE,
            "Open site",
            IconButtonVariant::Ghost,
            {
                let id = site.id;
                move |s, tx| s.open_site(id, tx)
            },
        ))
        .child(icon_action(
            k,
            &ic::FOLDER,
            "Open folder",
            IconButtonVariant::Ghost,
            {
                let path = site.path.clone();
                move |s, tx| s.open_path(tx, &path)
            },
        ))
}

fn quick_actions(s: &ConiteApp, p: &Pal) -> El {
    let mut panel = card(p).w_full().padding(14.0).gap(4.0);
    panel = panel
        .child(
            text("Quick actions".to_owned())
                .font(H3)
                .color(p.text)
                .pb(6.0),
        )
        .child(action_row(
            p,
            &ic::PLUS,
            "Create a project",
            |s: &mut ConiteApp, _| s.open_new_project(),
        ))
        .child(action_row(
            p,
            &ic::FOLDER_ADD_LEFT,
            "Add an existing folder",
            |s: &mut ConiteApp, _| s.open_add_site(),
        ))
        .child(action_row(
            p,
            &ic::APPEARANCE,
            "Choose a theme",
            |s: &mut ConiteApp, _| s.open_theme(),
        ))
        .child(action_row(
            p,
            &ic::TERMINAL,
            "Open logs",
            |s: &mut ConiteApp, _| s.page = Page::Logs,
        ));
    let data = s.core.paths().data_dir.clone();
    panel
        .child(action_row(
            p,
            &ic::FOLDER,
            "Reveal data folder",
            move |s: &mut ConiteApp, tx| s.reveal(tx, &data),
        ))
        .child(action_row(
            p,
            &ic::SETTINGS_GEAR,
            "Settings",
            |s: &mut ConiteApp, _| s.page = Page::Settings,
        ))
}

fn action_row<S: 'static>(
    p: &Pal,
    glyph: &'static Icon,
    label: &str,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    row()
        .w_full()
        .h(30.0)
        .px(7.0)
        .gap(9.0)
        .items_center()
        .radius(6.0)
        .cursor(rune::Cursor::Pointer)
        .hover_fill(p.hover)
        .on_press_tx(on_press)
        .child(icon(glyph, 14.0).color(p.icon_muted))
        .child(text(label.to_owned()).font(UI).color(p.muted))
}

fn system_card(s: &ConiteApp, p: &Pal) -> El {
    card(p)
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .child(text("System".to_owned()).font(H3).color(p.text))
        .child(field_label(p, "Platform"))
        .child(
            text(format!(
                "{} · {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ))
            .font(UI)
            .color(p.muted),
        )
        .child(field_label(p, "Data"))
        .child(
            text(s.core.paths().data_dir.to_string_lossy().to_string())
                .font(CODE_SMALL)
                .color(p.muted)
                .wrap(),
        )
}

// ---------------------------------------------------------------------------
// Services
// ---------------------------------------------------------------------------

pub fn services(s: &ConiteApp, p: &Pal, k: &Kit) -> El {
    let filters = row()
        .gap(4.0)
        .padding(3.0)
        .radius(8.0)
        .fill(p.layer2)
        .child(filter_tab(
            p,
            "All",
            s.filter == ServiceFilter::All,
            |s: &mut ConiteApp| s.filter = ServiceFilter::All,
        ))
        .child(filter_tab(
            p,
            "Running",
            s.filter == ServiceFilter::Running,
            |s: &mut ConiteApp| s.filter = ServiceFilter::Running,
        ))
        .child(filter_tab(
            p,
            "Stopped",
            s.filter == ServiceFilter::Stopped,
            |s: &mut ConiteApp| s.filter = ServiceFilter::Stopped,
        ));

    let installing = s.services.iter().filter(|snap| snap.installing()).count();
    let summary = if installing > 0 {
        format!(
            "{} installed · {} running · {installing} installing",
            s.installed(),
            s.running()
        )
    } else {
        format!("{} installed · {} running", s.installed(), s.running())
    };
    let mut content = vec![
        row()
            .w_full()
            .items_center()
            .child(text(summary).font(UI_SMALL).color(p.muted))
            .child(el().grow(1.0))
            .child(filters),
    ];

    for category in [Category::Database, Category::Cache, Category::Web] {
        let list: Vec<&ServiceSnapshot> = s
            .services
            .iter()
            .filter(|snap| snap.category == category)
            .filter(|snap| match s.filter {
                ServiceFilter::All => true,
                ServiceFilter::Running => snap.running() || snap.busy(),
                ServiceFilter::Stopped => !snap.running() && !snap.busy(),
            })
            .collect();
        if list.is_empty() {
            continue;
        }
        content.push(service_group(p, k, category, &list));
    }

    if content.len() == 1 {
        content.push(card(p).w_full().child(empty(
            p,
            &ic::SERVER,
            "Nothing here",
            "No services match this filter.",
            None,
        )));
    }

    scroll_page(content)
}

fn filter_tab(
    p: &Pal,
    label: &str,
    active: bool,
    on_press: impl Fn(&mut ConiteApp) + 'static,
) -> El {
    let tab = row()
        .h(24.0)
        .px(9.0)
        .center_y()
        .radius(6.0)
        .cursor(rune::Cursor::Pointer)
        .on_press(on_press)
        .child(
            text(label.to_owned())
                .font(if active { UI_MED } else { UI })
                .color(if active { p.text } else { p.muted }),
        );
    if active {
        tab.fill(p.layer1).border(1.0, p.border)
    } else {
        tab
    }
}

fn pending_button(k: &Kit, label: &str) -> El {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .disabled(true)
        .build(k)
}

fn service_group(p: &Pal, k: &Kit, category: Category, list: &[&ServiceSnapshot]) -> El {
    let mut panel = card(p).w_full().padding(0.0);
    panel = panel.child(
        row()
            .w_full()
            .h(42.0)
            .px(16.0)
            .items_center()
            .gap(8.0)
            .child(
                text(category.label().to_owned())
                    .font(MICRO)
                    .color(p.faint)
                    .text_case(rune::TextCase::Uppercase),
            )
            .child(
                text(list.len().to_string())
                    .font(UI_SMALL)
                    .color(p.faint)
                    .px(5.0)
                    .py(1.0)
                    .radius(4.0)
                    .fill(p.layer2),
            ),
    );
    for (i, snap) in list.iter().enumerate() {
        if i > 0 {
            panel = panel.child(el().w_full().h(1.0).fill(p.border));
        }
        panel = panel.child(service_row(p, k, snap));
    }
    panel
}

fn service_row(p: &Pal, k: &Kit, snap: &ServiceSnapshot) -> El {
    let kind = snap.kind;
    let (glyph, brand) = service_brand(kind);
    let brand_color = brands::brand_color(brand, p.dark);
    let running = snap.running();
    let busy = snap.busy();
    let installing = snap.installing();
    let install_failed = snap.install_state.failed() && !snap.installed();

    let action = if installing {
        pending_button(k, "Installing…")
    } else if !snap.installed() {
        action_button(
            k,
            "Install",
            ButtonVariant::Outline,
            Some(&ic::DOWNLOAD),
            move |s: &mut ConiteApp, _tx| s.open_install(kind),
        )
    } else if running {
        action_button(
            k,
            "Stop",
            ButtonVariant::Outline,
            Some(&ic::STOP),
            move |s, tx| s.stop(kind, tx),
        )
    } else if busy {
        action_button(
            k,
            if matches!(&snap.status, ServiceStatus::Stopping) {
                "Stopping…"
            } else {
                "Starting…"
            },
            ButtonVariant::Ghost,
            None,
            |_, _| {},
        )
    } else {
        action_button(
            k,
            "Start",
            ButtonVariant::Ghost,
            Some(&conite_ui::icons::PLAY),
            move |s, tx| s.start_service(kind, tx),
        )
    };

    let (status_label, status_color, status_glyph) = if installing {
        (
            "Installing",
            p.warning,
            rune_kit::Spinner::new()
                .size(11.0)
                .color(p.warning)
                .build(k),
        )
    } else if install_failed {
        ("Install failed", p.danger, dot(p.danger, 8.0))
    } else if !snap.installed() {
        ("Not installed", p.faint, dot(p.faint, 8.0))
    } else {
        (
            snap.status.label(),
            p.muted,
            status_widget(p, k, &snap.status),
        )
    };
    let mut status = row()
        .w(104.0)
        .gap(7.0)
        .items_center()
        .child(status_glyph)
        .child(
            text(status_label.to_owned())
                .font(UI_SMALL)
                .color(status_color),
        );
    if let InstallState::Failed { message } = &snap.install_state {
        status = status.help(message.clone());
    } else if let ServiceStatus::Failed { message } = &snap.status {
        status = status.help(message.clone());
    }

    let mut meta = col().w(120.0).gap(1.0);
    meta = meta.child(text(format!(":{}", snap.port)).font(CODE).color(p.text));
    meta = if !snap.installed() {
        meta
    } else if snap.kind.needs_init() && !snap.data_ready {
        meta.child(
            text("Set up on start".to_owned())
                .font(UI_SMALL)
                .color(p.warning),
        )
    } else if running {
        meta.child(
            text(duration(snap.running_since.unwrap_or(0)))
                .font(UI_SMALL)
                .color(p.faint),
        )
    } else {
        meta.child(text("Ready".to_owned()).font(UI_SMALL).color(p.faint))
    };

    row()
        .key(format!("service-{}", kind.slug()))
        .w_full()
        .h(66.0)
        .px(16.0)
        .gap(12.0)
        .items_center()
        .child(tile(p, glyph, brand_color, 34.0))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(
                    row()
                        .gap(7.0)
                        .items_center()
                        .child(text(snap.name.to_owned()).font(H3).color(p.text))
                        .child(text(snap.tagline.to_owned()).font(UI_SMALL).color(p.faint)),
                )
                .child(
                    text(snap.description.to_owned())
                        .font(UI_SMALL)
                        .color(p.muted)
                        .truncate(),
                ),
        )
        .child(meta)
        .child(status)
        .child(
            row()
                .gap(4.0)
                .items_center()
                .child(action)
                .child(if running {
                    icon_action(
                        k,
                        &ic::REFRESH,
                        "Restart",
                        IconButtonVariant::Ghost,
                        move |s, tx| s.restart(kind, tx),
                    )
                } else {
                    el()
                })
                .child(icon_action(
                    k,
                    &ic::TERMINAL,
                    "Open logs",
                    IconButtonVariant::Ghost,
                    move |s, _tx| {
                        s.page = Page::Logs;
                        s.log_filter = Some(kind);
                    },
                ))
                .child(icon_action(
                    k,
                    &ic::SETTINGS_GEAR,
                    "Service settings",
                    IconButtonVariant::Ghost,
                    move |s, _tx| s.open_service(kind),
                )),
        )
}

// ---------------------------------------------------------------------------
// Sites
// ---------------------------------------------------------------------------

pub fn sites(s: &ConiteApp, p: &Pal, k: &Kit) -> El {
    if s.sites.is_empty() {
        return scroll_page(
            vec![
                text("Create a Laravel or Rust project here, or register an existing project folder.".to_owned()).font(UI_SMALL).color(p.muted),
                card(p).w_full().child(empty(
                    p,
                    &ic::FOLDER_ADD_LEFT,
                    "Create your first project",
                    "Herd-style setup: Conite downloads PHP and nginx if needed, creates the app, configures SQLite, runs migrations and serves it. Nothing is installed system-wide.",
                    Some(
                        row()
                            .gap(6.0)
                            .child(action_button(k, "Create a project", ButtonVariant::Submit, Some(&ic::PLUS), |s, _tx| s.open_new_project()))
                            .child(action_button(k, "Add existing folder", ButtonVariant::Outline, Some(&ic::FOLDER), |s, _tx| s.open_add_site())),
                    ),
                )),
            ],
        );
    }

    let mut rows = Vec::new();
    for chunk in s.sites.chunks(2) {
        let mut line = row().w_full().gap(12.0).items_stretch();
        for site in chunk {
            line = line.child(site_card(s, p, k, site));
        }
        if chunk.len() == 1 {
            line = line.child(el().grow(1.0));
        }
        rows.push(line);
    }

    let head = row().w_full().items_center().child(
        text(format!(
            "{} project{} · manifests detected automatically",
            s.sites.len(),
            if s.sites.len() == 1 { "" } else { "s" }
        ))
        .font(UI_SMALL)
        .color(p.muted),
    );

    let mut children = vec![head];
    children.extend(rows);
    scroll_page(children)
}

fn domain_mode_chip(p: &Pal, id: u64, label: &str, active: bool, mode: DomainMode) -> El {
    let mut chip = row()
        .h(18.0)
        .px(5.0)
        .items_center()
        .radius(4.0)
        .cursor(rune::Cursor::Pointer)
        .on_press_tx(move |s: &mut ConiteApp, tx| s.set_site_domain(id, mode, tx));
    if active {
        chip = chip.fill(p.layer1).border(1.0, p.border);
    }
    chip.child(text(format!(".{label}")).font(UI_SMALL).color(if active {
        p.text
    } else {
        p.faint
    }))
}

fn site_card(s: &ConiteApp, p: &Pal, k: &Kit, site: &Site) -> El {
    let (glyph, color) = match framework_brand(site.framework) {
        Some((glyph, id)) => (glyph, brands::brand_color(id, p.dark)),
        None => (&ic::FOLDER, p.icon_muted),
    };
    let path = site.path.clone();
    let id = site.id;
    let running = s.core.site_running(id);
    let can_serve = matches!(
        site.framework,
        Framework::Laravel | Framework::Php | Framework::Rust | Framework::Static
    );
    card(p)
        .key(format!("site-card-{}", site.id))
        .grow(1.0)
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(11.0)
                .items_start()
                .child(tile(p, glyph, color, 36.0))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .gap(2.0)
                        .child(text(site.name.clone()).font(H3).color(p.text).truncate())
                        .child(
                            text(site.path.to_string_lossy().to_string())
                                .font(CODE_SMALL)
                                .color(p.faint)
                                .truncate(),
                        ),
                )
                .child(icon_action(
                    k,
                    &ic::TERMINAL,
                    "Open terminal",
                    IconButtonVariant::Ghost,
                    move |s: &mut ConiteApp, _tx| s.open_terminal(id),
                ))
                .child({
                    let id = site.id;
                    icon_action(
                        k,
                        &ic::TRASH,
                        "Remove site",
                        IconButtonVariant::Ghost,
                        move |s, _tx| {
                            if let Some(site) = s.sites.iter().find(|x| x.id == id) {
                                let site = site.clone();
                                s.confirm_remove(&site);
                            }
                        },
                    )
                }),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(framework_chip(
                    p,
                    framework_brand(site.framework).map(|(g, _)| g),
                    &site.label(),
                    color,
                ))
                .child(
                    row()
                        .h(22.0)
                        .px(7.0)
                        .gap(4.0)
                        .items_center()
                        .radius(6.0)
                        .fill(p.layer2)
                        .child(icon(&ic::GLOBE, 11.0).color(p.icon_muted))
                        .child(text(site.domain_base()).font(UI_SMALL).color(p.muted))
                        .child(domain_mode_chip(
                            p,
                            id,
                            "localhost",
                            site.domain_mode == DomainMode::Localhost,
                            DomainMode::Localhost,
                        ))
                        .child(domain_mode_chip(
                            p,
                            id,
                            "test",
                            site.domain_mode == DomainMode::Test,
                            DomainMode::Test,
                        )),
                )
                .child(el().grow(1.0))
                .child(if running {
                    dot(p.success, 8.0)
                } else if can_serve {
                    dot(p.faint, 8.0)
                } else {
                    dot(p.warning, 8.0)
                })
                .child(
                    text(
                        if running {
                            "Serving"
                        } else if can_serve {
                            "Stopped"
                        } else {
                            "Not served yet"
                        }
                        .to_owned(),
                    )
                    .font(UI_SMALL)
                    .color(if running {
                        p.success
                    } else if can_serve {
                        p.faint
                    } else {
                        p.warning
                    }),
                ),
        )
        .child(el().h(1.0).w_full().fill(p.border))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(if can_serve {
                    action_button(
                        k,
                        if running { "Open" } else { "Start" },
                        ButtonVariant::Submit,
                        Some(&ic::GLOBE),
                        move |s, tx| s.open_site(id, tx),
                    )
                } else {
                    Button::new("Not served yet")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .disabled(true)
                        .build(k)
                })
                .child(action_button(
                    k,
                    "Open folder",
                    ButtonVariant::Ghost,
                    Some(&ic::FOLDER),
                    {
                        let path = path.clone();
                        move |s, tx| s.open_path(tx, &path)
                    },
                ))
                .child(el().grow(1.0))
                .child(if running {
                    action_button(
                        k,
                        "Stop",
                        ButtonVariant::Ghost,
                        Some(&ic::STOP),
                        move |s, tx| s.stop_site(id, tx),
                    )
                } else {
                    text("PHP + nginx".to_owned()).font(UI_SMALL).color(p.faint)
                }),
        )
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(text("Open with".to_owned()).font(UI_SMALL).color(p.faint))
                .child(action_button(
                    k,
                    "VS Code",
                    ButtonVariant::Ghost,
                    Some(&brands::VSCODE),
                    {
                        let path = path.clone();
                        move |s, tx| s.open_in_editor(tx, &path, Editor::VsCode)
                    },
                ))
                .child(action_button(
                    k,
                    "Zed",
                    ButtonVariant::Ghost,
                    Some(&brands::ZED),
                    {
                        let path = path.clone();
                        move |s, tx| s.open_in_editor(tx, &path, Editor::Zed)
                    },
                ))
                .child(action_button(
                    k,
                    "Cursor",
                    ButtonVariant::Ghost,
                    Some(&brands::CURSOR),
                    move |s, tx| s.open_in_editor(tx, &path, Editor::Cursor),
                )),
        )
}

// ---------------------------------------------------------------------------
// Runtimes
// ---------------------------------------------------------------------------

pub fn runtimes(s: &ConiteApp, p: &Pal, dark: bool) -> El {
    let found = s.runtimes.iter().filter(|r| r.available()).count();
    let note = card(p)
        .w_full()
        .padding(14.0)
        .child(
            row()
                .gap(10.0)
                .items_center()
                .child(icon(&ic::INFO, 15.0).color(p.icon_muted))
                .child(
                    text(
                        "Conite downloads PHP, Node.js and Rust into its own folder when a project needs them. Ruby, Elixir and Python are discovered from your PATH."
                            .to_owned(),
                    )
                    .font(UI_SMALL)
                    .color(p.muted)
                    .grow(1.0)
                    .wrap(),
                ),
        );

    let mut rows = Vec::new();
    for chunk in s.runtimes.chunks(3) {
        let mut line = row().w_full().gap(12.0).items_stretch();
        for info in chunk {
            line = line.child(runtime_card(p, dark, info));
        }
        for _ in chunk.len()..3 {
            line = line.child(el().grow(1.0));
        }
        rows.push(line);
    }

    let mut children = vec![
        row().w_full().items_center().child(
            text(format!(
                "{found} of {} runtimes available",
                s.runtimes.len().max(5)
            ))
            .font(UI_SMALL)
            .color(p.muted),
        ),
        note,
    ];
    children.extend(rows);
    if s.runtimes.is_empty() {
        children.push(card(p).w_full().child(empty(
            p,
            &ic::CODE,
            "Checking runtimes",
            "Conite is asking your PATH for each toolchain.",
            None,
        )));
    }
    scroll_page(children)
}

fn runtime_card(p: &Pal, dark: bool, info: &RuntimeInfo) -> El {
    let (glyph, id) = runtime_brand(info.kind);
    let color = brands::brand_color(id, dark);
    let available = info.available();
    card(p)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .padding(15.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(10.0)
                .child(tile(p, glyph, color, 34.0))
                .child(
                    col()
                        .grow(1.0)
                        .gap(1.0)
                        .child(text(info.name.to_owned()).font(H3).color(p.text))
                        .child(text(info.serves.to_owned()).font(UI_SMALL).color(p.muted)),
                )
                .child(
                    text(info.version.clone().unwrap_or_else(|| "—".to_owned()))
                        .font(CODE_SMALL)
                        .color(if available { p.text } else { p.faint })
                        .px(6.0)
                        .py(2.0)
                        .radius(5.0)
                        .fill(p.layer2),
                ),
        )
        .child(el().h(1.0).w_full().fill(p.border))
        .child(
            text(
                info.path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Not found on PATH".to_owned()),
            )
            .font(CODE_SMALL)
            .color(if available { p.faint } else { p.muted })
            .w_full()
            .truncate(),
        )
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(dot(if available { p.success } else { p.faint }, 8.0))
                .child(
                    text(
                        if available {
                            "Available"
                        } else {
                            "Not detected"
                        }
                        .to_owned(),
                    )
                    .font(UI_SMALL)
                    .color(p.muted),
                ),
        )
}

// ---------------------------------------------------------------------------
// Terminal
// ---------------------------------------------------------------------------

pub fn terminal(s: &ConiteApp, p: &Pal, k: &Kit) -> El {
    let term = &s.terminal;
    let mut picker = row().gap(4.0).flex_wrap();
    if s.sites.is_empty() {
        picker = picker.child(
            text("No sites yet".to_owned())
                .font(UI_SMALL)
                .color(p.faint),
        );
    } else {
        for site in &s.sites {
            let id = site.id;
            let active = term.site_id == Some(id);
            let mut chip = row()
                .h(24.0)
                .px(9.0)
                .gap(5.0)
                .center()
                .radius(6.0)
                .cursor(rune::Cursor::Pointer)
                .on_press(move |s: &mut ConiteApp| s.terminal_select_site(id))
                .child(text(site.name.clone()).font(UI_SMALL).color(if active {
                    p.text
                } else {
                    p.muted
                }));
            if active {
                chip = chip.fill(p.layer1).border(1.0, p.border);
            }
            picker = picker.child(chip);
        }
    }

    let cwd = term.cwd.display().to_string();
    let mut header = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(dot(if term.running { p.success } else { p.faint }, 8.0))
        .child(
            text(if term.running { "Running" } else { "Ready" }.to_owned())
                .font(UI_SMALL)
                .color(if term.running { p.success } else { p.muted }),
        )
        .child(text(cwd).font(CODE_SMALL).color(p.faint).truncate())
        .child(el().grow(1.0));
    if term.running {
        header = header.child(quiet_button(
            k,
            "Stop",
            Some(&ic::STOP),
            |s: &mut ConiteApp, _tx| s.stop_terminal(),
        ));
    }
    header = header.child(icon_action(
        k,
        &ic::TRASH,
        "Clear terminal",
        IconButtonVariant::Ghost,
        |s: &mut ConiteApp, _tx| s.terminal_clear(),
    ));

    let mut output = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::stick_bottom())
        .padding(12.0)
        .gap(1.0);
    if term.lines.is_empty() {
        output = output.child(el().w_full().grow(1.0).center().child(empty(
            p,
            &ic::TERMINAL,
            "A terminal for your projects",
            "Run composer, artisan, npm or cargo in the selected site's folder.",
            None,
        )));
    } else {
        for (index, line) in term.lines.iter().rev().take(1200).rev().enumerate() {
            output = output.child(terminal_line(p, line, index));
        }
    }

    let input = TextInput::new(&term.input)
        .placeholder("Run a command…")
        .leading_icon(&ic::TERMINAL)
        .width(None)
        .on_edit(|s: &mut ConiteApp| &mut s.terminal.input)
        .on_submit(|s: &mut ConiteApp, tx| s.run_terminal_command(tx))
        .build(k);

    let viewer = card(p)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(0.0)
        .child(header.padding(12.0))
        .child(el().w_full().h(1.0).fill(p.border))
        .child(output.grow(1.0))
        .child(el().w_full().h(1.0).fill(p.border))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .padding(10.0)
                .child(text("$".to_owned()).font(CODE).color(p.accent))
                .child(el().grow(1.0).child(input))
                .child(action_button(
                    k,
                    "Run",
                    ButtonVariant::Submit,
                    Some(&PLAY),
                    |s: &mut ConiteApp, tx| s.run_terminal_command(tx),
                )),
        );

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(PAGE_PAD)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(text("Folder".to_owned()).font(UI_SMALL).color(p.faint))
                .child(picker)
                .child(el().grow(1.0)),
        )
        .child(viewer)
}

fn terminal_line(p: &Pal, line: &TerminalLine, index: usize) -> El {
    let color = match line.kind {
        TerminalLineKind::Command => p.text,
        TerminalLineKind::Info => p.faint,
        TerminalLineKind::Output => p.muted,
        TerminalLineKind::Error => p.danger,
    };
    row().key(format!("terminal-line-{index}")).w_full().child(
        text(line.text.clone())
            .font(CODE_SMALL)
            .color(color)
            .grow(1.0)
            .wrap(),
    )
}

// ---------------------------------------------------------------------------
// Logs
// ---------------------------------------------------------------------------

pub fn logs(s: &ConiteApp, p: &Pal, k: &Kit) -> El {
    let mut tabs = row()
        .gap(4.0)
        .padding(3.0)
        .radius(9.0)
        .fill(p.layer2)
        .flex_wrap();
    tabs = tabs.child(log_tab(p, "All", s.log_filter.is_none(), None, s));
    for kind in ServiceKind::ALL {
        tabs = tabs.child(log_tab(
            p,
            kind.name(),
            s.log_filter == Some(kind),
            Some(kind),
            s,
        ));
    }

    let mut lines: Vec<&conite_core::LogLine> = match s.log_filter {
        Some(kind) => s
            .logs
            .get(&kind)
            .map(|l| l.iter().collect())
            .unwrap_or_default(),
        None => s.logs.values().flat_map(|l| l.iter()).collect(),
    };
    if s.log_filter.is_none() {
        lines.sort_by_key(|l| l.at);
    }

    let title = match s.log_filter {
        Some(kind) => format!("{} output", kind.name()),
        None => "All services".to_owned(),
    };

    let mut viewer = card(p).w_full().grow(1.0).min_h(0.0).padding(0.0);
    viewer = viewer.child(
        row()
            .w_full()
            .h(42.0)
            .px(14.0)
            .items_center()
            .gap(8.0)
            .child(dot(p.accent, 8.0))
            .child(text(title).font(UI_MED).color(p.text))
            .child(
                text(format!("{} lines", lines.len()))
                    .font(UI_SMALL)
                    .color(p.faint),
            )
            .child(el().grow(1.0))
            .child(icon_action(
                k,
                &ic::TRASH,
                "Clear logs",
                IconButtonVariant::Ghost,
                move |s, tx| {
                    s.core.clear_logs(s.log_filter);
                    s.toast("Logs cleared.", false, tx.clock());
                },
            )),
    );
    viewer = viewer.child(el().w_full().h(1.0).fill(p.border));

    if lines.is_empty() {
        viewer = viewer.child(el().w_full().grow(1.0).center().child(empty(
            p,
            &ic::TERMINAL,
            "No output yet",
            "Start a service and its stdout and stderr will stream here, line by line.",
            None,
        )));
    } else {
        let mut body = col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .scroll(ScrollSpec::stick_bottom())
            .padding(12.0)
            .gap(1.0);
        for (i, line) in lines.iter().rev().take(700).rev().enumerate() {
            body = body.child(log_row(p, line, i));
        }
        viewer = viewer.child(body.grow(1.0));
    }

    col()
        .w_full()
        .h_full()
        .padding(PAGE_PAD)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(tabs)
                .child(el().grow(1.0)),
        )
        .child(viewer)
}

fn log_tab(p: &Pal, label: &str, active: bool, kind: Option<ServiceKind>, s: &ConiteApp) -> El {
    let mut tab = row()
        .h(24.0)
        .px(9.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut ConiteApp| s.log_filter = kind);
    if let Some(snap) = kind.and_then(|kind| s.service(kind)) {
        tab = tab.child(dot(status_color(p, &snap.status), 7.0));
    }
    tab = tab.child(
        text(label.to_owned())
            .font(if active { UI_MED } else { UI })
            .color(if active { p.text } else { p.muted }),
    );
    if active {
        tab.fill(p.layer1).border(1.0, p.border)
    } else {
        tab
    }
}

fn log_row(p: &Pal, line: &conite_core::LogLine, index: usize) -> El {
    let tint = match line.stream {
        conite_core::Stream::Stderr => p.danger,
        conite_core::Stream::System => p.accent,
        conite_core::Stream::Stdout => p.faint,
    };
    row()
        .key(format!("log-line-{index}"))
        .w_full()
        .gap(10.0)
        .items_start()
        .child(
            text(line.time())
                .font(CODE_SMALL)
                .color(p.faint)
                .w(54.0)
                .shrink(),
        )
        .child(
            text(line.service.name().to_owned())
                .font(CODE_SMALL)
                .color(p.faint)
                .w(64.0)
                .shrink()
                .truncate(),
        )
        .child(
            text(line.stream.label().to_owned())
                .font(CODE_SMALL)
                .color(tint)
                .w(24.0)
                .shrink(),
        )
        .child(
            text(line.text.clone())
                .font(CODE_SMALL)
                .color(if line.stream == conite_core::Stream::Stderr {
                    p.text
                } else {
                    p.muted
                })
                .grow(1.0)
                .wrap(),
        )
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

pub fn settings(s: &ConiteApp, p: &Pal, k: &Kit, dark: bool) -> El {
    let current = themes::all()
        .iter()
        .find(|t| t.id == s.settings.theme)
        .copied();
    let theme_name = current
        .map(|t| t.name.clone())
        .unwrap_or_else(|| "OpenCode".to_owned());

    let appearance = card(p)
        .w_full()
        .padding(18.0)
        .gap(16.0)
        .child(section(p, "Appearance", None, None))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Theme".to_owned()).font(UI_MED).color(p.text))
                        .child(
                            text("Every theme from the original OpenCode palette.".to_owned())
                                .font(UI_SMALL)
                                .color(p.muted),
                        ),
                )
                .child(theme_swatches(p))
                .child(action_button(
                    k,
                    "Change",
                    ButtonVariant::Outline,
                    Some(&ic::APPEARANCE),
                    |s, _tx| s.open_theme(),
                ))
                .child(
                    text(theme_name)
                        .font(UI_SMALL)
                        .color(p.faint)
                        .w(110.0)
                        .truncate(),
                ),
        )
        .child(el().w_full().h(1.0).fill(p.border))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Mode".to_owned()).font(UI_MED).color(p.text))
                        .child(
                            text("System follows your desktop's light or dark setting.".to_owned())
                                .font(UI_SMALL)
                                .color(p.muted),
                        ),
                )
                .child(appearance_choice(
                    p,
                    "System",
                    s.settings.appearance == Appearance::System,
                    |s| s.set_appearance(Appearance::System),
                ))
                .child(appearance_choice(
                    p,
                    "Light",
                    s.settings.appearance == Appearance::Light,
                    |s| s.set_appearance(Appearance::Light),
                ))
                .child(appearance_choice(
                    p,
                    "Dark",
                    s.settings.appearance == Appearance::Dark,
                    |s| s.set_appearance(Appearance::Dark),
                )),
        );

    let general = card(p)
        .w_full()
        .padding(18.0)
        .gap(14.0)
        .child(section(p, "General", None, None))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text("Start services on launch".to_owned())
                                .font(UI_MED)
                                .color(p.text),
                        )
                        .child(
                            text("Starts every installed service marked for autostart.".to_owned())
                                .font(UI_SMALL)
                                .color(p.muted),
                        ),
                )
                .child(
                    Switch::new(s.settings.start_services)
                        .label("Start services on launch")
                        .hide_label()
                        .on_toggle(|s: &mut ConiteApp| {
                            s.set_start_services(!s.settings.start_services)
                        })
                        .build(k),
                ),
        )
        .child(el().w_full().h(1.0).fill(p.border))
        .child(path_row(
            p,
            k,
            "Data folder",
            &s.core.paths().data_dir,
            "Managed binaries, service data and logs.",
            |s, tx, path| s.reveal(tx, path),
        ))
        .child(el().w_full().h(1.0).fill(p.border))
        .child(path_row(
            p,
            k,
            "Configuration",
            &s.core.paths().config_file,
            "Services, sites and preferences, as readable JSON.",
            |s, tx, path| s.open_path(tx, path),
        ))
        .child(el().w_full().h(1.0).fill(p.border))
        .child(path_row(
            p,
            k,
            "Managed binaries",
            &s.core.paths().bin_dir,
            "Portable service archives resolve from here before PATH.",
            |s, tx, path| s.reveal(tx, path),
        ));

    let configured = conite_core::update::configured();
    let checking =
        configured && s.settings.check_updates && (s.update_checking || s.next_update_check <= 0.0);
    let (update_status, update_ink) = if !configured {
        (
            "Updates aren't configured for this build.".to_owned(),
            p.faint,
        )
    } else if !s.settings.check_updates {
        ("Automatic checks are off.".to_owned(), p.faint)
    } else if checking {
        ("Checking GitHub for a newer release…".to_owned(), p.muted)
    } else if s.update_installing {
        (update_progress_text(s.update_progress), p.accent)
    } else if let Some(update) = &s.update {
        (format!("Conite {} is available.", update.version), p.accent)
    } else if let Some(error) = &s.update_error {
        (format!("Couldn't check: {error}"), p.danger)
    } else {
        ("You're running the latest release.".to_owned(), p.muted)
    };
    let mut update_actions = row().gap(6.0).child(
        Button::new("Check now")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .disabled(!configured || s.update_checking)
            .on_press_tx(|s: &mut ConiteApp, tx| s.check_updates(tx))
            .build(k),
    );
    if let Some(update) = &s.update {
        let action = if s.update_installing {
            "Updating…"
        } else if update.asset.is_some() {
            "Update now"
        } else {
            "Open release"
        };
        update_actions = update_actions
            .child(
                Button::new(action)
                    .variant(ButtonVariant::Submit)
                    .control_size(ControlSize::Small)
                    .disabled(s.update_installing)
                    .on_press_tx(|s: &mut ConiteApp, tx| s.install_update(tx))
                    .build(k),
            )
            .child(
                Button::new("Notes")
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .on_press_tx(|s: &mut ConiteApp, tx| s.open_release(tx))
                    .build(k),
            );
    }
    let mut updates = card(p)
        .w_full()
        .padding(18.0)
        .gap(14.0)
        .child(section(p, "Updates", None, None))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Check for updates automatically".to_owned()).font(UI_MED).color(p.text))
                        .child(
                            text(format!(
                                "Conite asks GitHub when it opens and every six hours, installs an update in place and restarts. Current version {}.",
                                env!("CARGO_PKG_VERSION")
                            ))
                            .font(UI_SMALL)
                            .color(p.muted),
                        ),
                )
                .child(
                    Switch::new(s.settings.check_updates)
                        .label("Check for updates automatically")
                        .hide_label()
                        .on_toggle(|s: &mut ConiteApp| s.set_check_updates(!s.settings.check_updates))
                        .build(k),
                ),
        )
        .child(el().w_full().h(1.0).fill(p.border))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(10.0)
                .child(if checking {
                    rune_kit::Spinner::new().size(12.0).color(p.muted).build(k)
                } else {
                    dot(update_ink, 8.0)
                })
                .child(text(update_status).font(UI_SMALL).color(update_ink).grow(1.0).wrap())
                .child(update_actions),
        )
        .child(
            text(
                conite_core::update::repo()
                    .map(|repo| format!("Source: github.com/{repo}"))
                    .unwrap_or_else(|| "A released build is configured with its GitHub repository.".to_owned()),
            )
            .font(CODE_SMALL)
            .color(p.faint),
        );

    if s.update_installing {
        updates = updates.child(
            col()
                .w_full()
                .gap(5.0)
                .child(
                    Progress::new(update_fraction(s.update_progress))
                        .show_value()
                        .build(k),
                )
                .child(
                    text(
                        "Conite will restart automatically when the update is in place.".to_owned(),
                    )
                    .font(UI_SMALL)
                    .color(p.muted),
                ),
        );
    }

    let about = card(p)
        .w_full()
        .padding(18.0)
        .gap(14.0)
        .child(section(p, "About", None, None))
        .child(
            row()
                .gap(12.0)
                .items_center()
                .child(
                    el().size(42.0, 42.0)
                        .radius(11.0)
                        .center()
                        .fill(over(p.layer1, p.accent, if dark { 0.14 } else { 0.08 }))
                        .child(super::logo(s, p, 26.0)),
                )
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text(format!("Conite {}", env!("CARGO_PKG_VERSION")))
                                .font(H3)
                                .color(p.text),
                        )
                        .child(
                            text(
                                "A fast, native local development environment built in Rust."
                                    .to_owned(),
                            )
                            .font(UI_SMALL)
                            .color(p.muted),
                        ),
                )
                .child(el().grow(1.0))
                .child(
                    text(format!("{} themes", themes::all().len()))
                        .font(UI_SMALL)
                        .color(p.faint),
                ),
        )
        .child(kv(p, "Engine", "Rune · GPU-rendered native UI"))
        .child(kv(
            p,
            "Service process model",
            "Direct child processes, one supervisor",
        ))
        .child(kv(p, "Licence", "MIT"));

    scroll_page(vec![appearance, general, updates, about])
}

fn theme_swatches(p: &Pal) -> El {
    row()
        .gap(3.0)
        .child(
            el().size(18.0, 18.0)
                .radius(5.0)
                .fill(p.bg_base)
                .border(1.0, p.border)
                .a11y_hidden(),
        )
        .child(
            el().size(18.0, 18.0)
                .radius(5.0)
                .fill(p.layer2)
                .border(1.0, p.border)
                .a11y_hidden(),
        )
        .child(
            el().size(18.0, 18.0)
                .radius(5.0)
                .fill(p.accent)
                .a11y_hidden(),
        )
}

fn appearance_choice(
    p: &Pal,
    label: &str,
    active: bool,
    on_press: impl Fn(&mut ConiteApp) + 'static,
) -> El {
    let button = row()
        .h(26.0)
        .px(10.0)
        .center_y()
        .radius(6.0)
        .cursor(rune::Cursor::Pointer)
        .on_press(on_press)
        .child(
            text(label.to_owned())
                .font(if active { UI_MED } else { UI })
                .color(if active { p.text } else { p.muted }),
        );
    if active {
        button.fill(p.layer2).border(1.0, p.border)
    } else {
        button.hover_fill(p.hover)
    }
}

fn path_row(
    p: &Pal,
    k: &Kit,
    label: &str,
    path: &std::path::Path,
    detail: &str,
    on_reveal: impl Fn(&ConiteApp, &mut rune::Tx, &std::path::Path) + 'static,
) -> El {
    let path = path.to_path_buf();
    let reveal_path = path.clone();
    row()
        .w_full()
        .items_center()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .gap(2.0)
                .child(text(label.to_owned()).font(UI_MED).color(p.text))
                .child(
                    text(path.to_string_lossy().to_string())
                        .font(CODE_SMALL)
                        .color(p.faint)
                        .truncate(),
                )
                .child(text(detail.to_owned()).font(UI_SMALL).color(p.muted)),
        )
        .child(icon_action(
            k,
            &ic::FOLDER,
            "Reveal",
            IconButtonVariant::Ghost,
            move |s, tx| on_reveal(s, tx, &reveal_path),
        ))
}

fn scroll_page(children: Vec<El>) -> El {
    super::scroll_page(children)
}
