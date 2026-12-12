//! The window: sidebar, page header, page body, overlays and the toast.

mod dialogs;
mod pages;

use conite_core::{Appearance, ServiceKind, ServiceStatus};
use conite_ui::brands;
use conite_ui::components::{dot, nav_item, quiet_button};
use conite_ui::palette::{Pal, kit, pal};
use conite_ui::style::{H1, MICRO, PAGE_PAD, SIDEBAR_W, UI, UI_MED, UI_SMALL};
use conite_ui::themes;
use rune::{
    Color, Cx, El, Icon, Image, ImageCache, ScrollSpec, SurfaceFit, Tx, Waker, col, el, icon, row,
    text,
};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, Progress};

use rune_theme_opencode::icons as ic;

use crate::app::{ConiteApp, Page};

pub fn view(s: &ConiteApp, cx: &mut Cx<ConiteApp>) -> El {
    let (dark, p, k) = theme_for(s, cx);
    let body = row()
        .w_full()
        .h_full()
        .fill(p.bg_base)
        .child(sidebar(s, p, k))
        .child(el().w(1.0).h_full().fill(p.border))
        .child(main(s, p, k, dark));

    let mut layers = Vec::new();
    if let Some(modal) = &s.modal {
        dialogs::modal(s, p, k, dark, modal, &mut layers);
    }
    let mut root = rune_kit::root(body, layers);
    if let Some(toast) = &s.toast {
        root = root.child(toast_panel(p, k, toast).pin(None, None, Some(22.0), Some(22.0)));
    }
    root
}

pub fn setup(s: &mut ConiteApp, waker: Waker) {
    s.waker = Some(waker.clone());
    s.core.set_waker(waker.clone());
    let cache = ImageCache::new(waker);
    s.logo_dark = Some(load_logo(&cache, false));
    s.logo_light = Some(load_logo(&cache, true));
    s.core.refresh_runtimes();
    s.refresh_services();
    if s.settings.start_services {
        s.start_autostart();
    }
}

/// The custom mark shipped as assets/conite.svg. The artwork's white facet becomes the theme's
/// dark ink in light mode, so the shape isn't lost on a white window.
fn load_logo(cache: &ImageCache, light: bool) -> Image {
    const SVG: &str = include_str!("../../assets/conite.svg");
    let bytes = if light {
        SVG.replace("fill:white", "fill:#161616")
    } else {
        SVG.to_owned()
    };
    let image = cache.svg(bytes.into_bytes(), 32.0, 2.0);
    let _ = image.wait();
    image
}

/// The wordmark's mark: the supplied SVG when it decoded, the embedded fallback otherwise.
pub(crate) fn logo(s: &ConiteApp, p: &Pal, size: f32) -> El {
    let image = if p.dark {
        s.logo_dark.as_ref()
    } else {
        s.logo_light.as_ref()
    };
    match image {
        Some(image) => el()
            .size(size, size)
            .center()
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
            .a11y_hidden(),
        None => icon(&brands::CONITE, size).color(p.text).a11y_hidden(),
    }
}

pub fn poll(s: &mut ConiteApp, now: f64, tx: &mut Tx) -> bool {
    s.poll(now, tx)
}

pub fn on_close(s: &mut ConiteApp, _tx: &mut Tx) {
    s.stop_terminal();
    s.core.shutdown();
}

pub(crate) fn theme_for(s: &ConiteApp, cx: &Cx<ConiteApp>) -> (bool, &'static Pal, &'static Kit) {
    themes::set_active(&s.settings.theme);
    let dark = match s.settings.appearance {
        Appearance::System => cx.system_dark(),
        Appearance::Light => false,
        Appearance::Dark => true,
    };
    let p = pal(dark);
    (dark, p, kit(p))
}

fn sidebar(s: &ConiteApp, p: &Pal, k: &Kit) -> El {
    let running = s.running();
    let mut nav = col().w_full().gap(2.0);
    nav = nav
        .child(nav_section(p, "Workspace"))
        .child(nav_item(
            p,
            &ic::WINDOW_ANALYTICS,
            "Overview",
            s.page == Page::Overview,
            None,
            |s: &mut ConiteApp| s.page = Page::Overview,
        ))
        .child(nav_item(
            p,
            &ic::SERVER,
            "Services",
            s.page == Page::Services,
            (running > 0).then_some(running),
            |s: &mut ConiteApp| s.page = Page::Services,
        ))
        .child(nav_item(
            p,
            &conite_ui::icons::RESOURCES,
            "Resources",
            s.page == Page::Resources,
            None,
            |s: &mut ConiteApp| s.page = Page::Resources,
        ))
        .child(nav_item(
            p,
            &ic::GLOBE,
            "Sites",
            s.page == Page::Sites,
            (!s.sites.is_empty()).then_some(s.sites.len()),
            |s: &mut ConiteApp| s.page = Page::Sites,
        ));
    nav = nav
        .child(el().h(10.0))
        .child(nav_section(p, "Toolchain"))
        .child(nav_item(
            p,
            &ic::CODE,
            "Runtimes",
            s.page == Page::Runtimes,
            Some(s.runtimes.iter().filter(|r| r.available()).count()).filter(|n| *n > 0),
            |s: &mut ConiteApp| s.page = Page::Runtimes,
        ))
        .child(nav_item(
            p,
            &ic::TERMINAL,
            "Terminal",
            s.page == Page::Terminal,
            None,
            |s: &mut ConiteApp| s.page = Page::Terminal,
        ))
        .child(nav_item(
            p,
            &ic::BULLET_LIST,
            "Logs",
            s.page == Page::Logs,
            None,
            |s: &mut ConiteApp| s.page = Page::Logs,
        ));

    let status = if running == 0 {
        format!("{} services stopped", s.services.len())
    } else {
        format!("{running} of {} running", s.services.len())
    };
    let environment = col()
        .key("environment-card")
        .w_full()
        .gap(7.0)
        .padding(11.0)
        .radius(9.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .cursor(rune::Cursor::Pointer)
        .on_press(|s: &mut ConiteApp| s.page = Page::Services)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(7.0)
                .child(dot(if running > 0 { p.success } else { p.faint }, 8.0))
                .child(
                    text("LOCAL ENVIRONMENT".to_owned())
                        .font(MICRO)
                        .color(p.faint)
                        .text_case(rune::TextCase::Uppercase),
                )
                .child(el().grow(1.0))
                .child(icon(&ic::CHEVRON_RIGHT, 12.0).color(p.icon_faint)),
        )
        .child(text("This machine".to_owned()).font(UI_MED).color(p.text))
        .child(text(status).font(UI_SMALL).color(p.muted));

    let version = col()
        .w_full()
        .px(9.0)
        .gap(1.0)
        .child(
            text(format!("Conite {}", env!("CARGO_PKG_VERSION")))
                .font(UI_SMALL)
                .color(p.faint),
        )
        .child(
            text("Built with Rune".to_owned())
                .font(UI_SMALL)
                .color(p.faint),
        );

    let mut sidebar = col()
        .w(SIDEBAR_W)
        .h_full()
        .fill(p.bg_deep)
        .pt(18.0)
        .pb(14.0)
        .px(10.0)
        .child(brand(s, p))
        .child(el().h(18.0))
        .child(nav)
        .child(el().grow(1.0));
    if let Some(update) = &s.update {
        sidebar = sidebar
            .child(update_card(p, k, s, update))
            .child(el().h(10.0));
    }
    sidebar
        .child(environment)
        .child(el().h(10.0))
        .child(nav_item(
            p,
            &ic::SETTINGS_GEAR,
            "Settings",
            s.page == Page::Settings,
            None,
            |s: &mut ConiteApp| s.page = Page::Settings,
        ))
        .child(el().h(10.0))
        .child(version)
}

fn update_card(p: &Pal, k: &Kit, s: &ConiteApp, update: &conite_core::UpdateInfo) -> El {
    let installing = s.update_installing;
    let action = if installing {
        "Updating…"
    } else if update.asset.is_some() {
        "Update now"
    } else {
        "Open release"
    };
    let body = if installing {
        col()
            .w_full()
            .gap(5.0)
            .child(
                Progress::new(update_fraction(s.update_progress))
                    .show_value()
                    .build(k),
            )
            .child(
                text(update_progress_text(s.update_progress))
                    .font(UI_SMALL)
                    .color(p.muted)
                    .wrap(),
            )
    } else {
        col().w_full().child(
            text("Installs in place and restarts Conite.".to_owned())
                .font(UI_SMALL)
                .color(p.muted)
                .wrap(),
        )
    };
    col()
        .key("update-card")
        .w_full()
        .gap(6.0)
        .padding(10.0)
        .radius(9.0)
        .fill(p.accent.alpha(0.10))
        .border(1.0, p.accent.alpha(0.35))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(dot(p.accent, 8.0))
                .child(
                    text(
                        if installing {
                            "UPDATING"
                        } else {
                            "UPDATE AVAILABLE"
                        }
                        .to_owned(),
                    )
                    .font(MICRO)
                    .color(p.accent)
                    .text_case(rune::TextCase::Uppercase),
                ),
        )
        .child(
            text(format!("Conite {}", update.version))
                .font(UI_MED)
                .color(p.text),
        )
        .child(body)
        .child(
            row()
                .w_full()
                .gap(4.0)
                .child(
                    Button::new(action)
                        .variant(ButtonVariant::Submit)
                        .control_size(rune_kit::ControlSize::Small)
                        .disabled(installing)
                        .on_press_tx(|s: &mut ConiteApp, tx| s.install_update(tx))
                        .build(k),
                )
                .child(
                    Button::new("Notes")
                        .variant(ButtonVariant::Ghost)
                        .control_size(rune_kit::ControlSize::Small)
                        .on_press_tx(|s: &mut ConiteApp, tx| s.open_release(tx))
                        .build(k),
                ),
        )
}

/// A 0..1 fraction for the update progress bar, when the server sent a total.
pub(crate) fn update_fraction(progress: Option<(u64, Option<u64>)>) -> Option<f32> {
    let (done, total) = progress?;
    let total = total.filter(|total| *total > 0)?;
    Some((done as f32 / total as f32).clamp(0.0, 1.0))
}

/// The line under the update progress bar: bytes and percent when GitHub sends a length.
pub(crate) fn update_progress_text(progress: Option<(u64, Option<u64>)>) -> String {
    match progress {
        Some((done, Some(total))) if total > 0 => format!(
            "Downloading… {} of {} ({}%)",
            update_size(done),
            update_size(total),
            done.saturating_mul(100) / total
        ),
        Some((done, _)) => format!("Downloading… {}", update_size(done)),
        None => "Preparing the update…".to_owned(),
    }
}

fn update_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let bytes = bytes as f64;
    if bytes >= MB {
        format!("{:.1} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{:.0} KB", bytes / KB)
    } else {
        format!("{bytes:.0} B")
    }
}

fn brand(s: &ConiteApp, p: &Pal) -> El {
    row()
        .key("brand")
        .w_full()
        .h(30.0)
        .px(9.0)
        .gap(9.0)
        .items_center()
        .child(logo(s, p, 25.0))
        .child(
            text("conite".to_owned())
                .font(rune::TextStyle::new(16.0, 600.0).lh(20.0).tracking(-0.5))
                .color(p.text),
        )
        .child(el().grow(1.0))
        .child(
            text("LOCAL".to_owned())
                .font(MICRO)
                .color(p.faint)
                .px(5.0)
                .py(2.0)
                .radius(4.0)
                .fill(p.layer2),
        )
}

fn nav_section(p: &Pal, label: &str) -> El {
    text(label.to_owned())
        .font(MICRO)
        .color(p.faint)
        .text_case(rune::TextCase::Uppercase)
        .w_full()
        .px(9.0)
        .pt(10.0)
        .pb(5.0)
}

fn main(s: &ConiteApp, p: &Pal, k: &Kit, dark: bool) -> El {
    let actions = header_actions(s, k);
    let header = row()
        .key("page-header")
        .w_full()
        .h(64.0)
        .px(PAGE_PAD)
        .items_center()
        .gap(12.0)
        .child(
            col()
                .gap(2.0)
                .child(text(s.page.title().to_owned()).font(H1).color(p.text))
                .child(
                    text(s.page.subtitle().to_owned())
                        .font(UI_SMALL)
                        .color(p.muted),
                ),
        )
        .child(el().grow(1.0))
        .children(actions);

    let body = match s.page {
        Page::Overview => pages::overview(s, p, k, dark),
        Page::Services => pages::services(s, p, k),
        Page::Resources => pages::resources(s, p, k, dark),
        Page::Sites => pages::sites(s, p, k),
        Page::Runtimes => pages::runtimes(s, p, dark),
        Page::Terminal => pages::terminal(s, p, k),
        Page::Logs => pages::logs(s, p, k),
        Page::Settings => pages::settings(s, p, k, dark),
    };

    col()
        .grow(1.0)
        .shrink()
        .h_full()
        .min_h(0.0)
        .fill(p.bg_base)
        .child(header)
        .child(el().w_full().h(1.0).fill(p.border))
        .child(body)
}

fn header_actions(s: &ConiteApp, k: &Kit) -> Vec<El> {
    match s.page {
        Page::Overview => vec![
            quiet_button(
                k,
                "Add site",
                Some(&ic::FOLDER_ADD_LEFT),
                |s: &mut ConiteApp, _tx| s.open_add_site(),
            ),
            quiet_button(
                k,
                "New project",
                Some(&ic::PLUS),
                |s: &mut ConiteApp, _tx| s.open_new_project(),
            ),
            primary(
                k,
                "Start all",
                Some(&conite_ui::icons::PLAY),
                |s: &mut ConiteApp, tx| s.start_all(tx),
            ),
        ],
        Page::Services => {
            let mut actions = Vec::new();
            if s.running() > 0 {
                actions.push(quiet_button(
                    k,
                    "Stop all",
                    Some(&ic::STOP),
                    |s: &mut ConiteApp, tx| s.stop_all(tx),
                ));
            }
            actions.push(primary(
                k,
                "Start all",
                Some(&conite_ui::icons::PLAY),
                |s: &mut ConiteApp, tx| s.start_all(tx),
            ));
            actions
        }
        Page::Resources => vec![quiet_button(
            k,
            "Services",
            Some(&ic::SERVER),
            |s: &mut ConiteApp, _tx| s.page = Page::Services,
        )],
        Page::Sites => vec![
            quiet_button(
                k,
                "Import Herd",
                Some(&ic::DOWNLOAD),
                |s: &mut ConiteApp, tx| s.import_herd(tx),
            ),
            quiet_button(
                k,
                "Add site",
                Some(&ic::FOLDER_ADD_LEFT),
                |s: &mut ConiteApp, _tx| s.open_add_site(),
            ),
            primary(
                k,
                "New project",
                Some(&ic::PLUS),
                |s: &mut ConiteApp, _tx| s.open_new_project(),
            ),
        ],
        Page::Runtimes => vec![quiet_button(
            k,
            "Refresh",
            Some(&ic::REFRESH),
            |s: &mut ConiteApp, _tx| s.refresh_runtimes(),
        )],
        Page::Terminal => Vec::new(),
        Page::Logs => Vec::new(),
        Page::Settings => Vec::new(),
    }
}

fn primary(
    k: &Kit,
    label: &str,
    glyph: Option<&'static Icon>,
    on_press: impl Fn(&mut ConiteApp, &mut Tx) + 'static,
) -> El {
    let mut button = Button::new(label).variant(ButtonVariant::Submit);
    if let Some(glyph) = glyph {
        button = button.icon(glyph);
    }
    button.on_press_tx(on_press).build(k)
}

pub(crate) fn action_button(
    k: &Kit,
    label: &str,
    variant: ButtonVariant,
    glyph: Option<&'static Icon>,
    on_press: impl Fn(&mut ConiteApp, &mut Tx) + 'static,
) -> El {
    let mut button = Button::new(label)
        .variant(variant)
        .control_size(rune_kit::ControlSize::Small);
    if let Some(glyph) = glyph {
        button = button.icon(glyph);
    }
    button.on_press_tx(on_press).build(k)
}

pub(crate) fn icon_action(
    k: &Kit,
    glyph: &'static Icon,
    label: &str,
    variant: IconButtonVariant,
    on_press: impl Fn(&mut ConiteApp, &mut Tx) + 'static,
) -> El {
    IconButton::new(glyph)
        .variant(variant)
        .control_size(rune_kit::ControlSize::Small)
        .label(label.to_owned())
        .help(label.to_owned())
        .on_press_tx(on_press)
        .build(k)
}

pub(crate) fn service_brand(kind: ServiceKind) -> (&'static Icon, &'static str) {
    match kind {
        ServiceKind::Mysql => (&brands::MYSQL, "mysql"),
        ServiceKind::Postgres => (&brands::POSTGRES, "postgres"),
        ServiceKind::Redis => (&brands::REDIS, "redis"),
        ServiceKind::Nginx => (&brands::NGINX, "nginx"),
        ServiceKind::Apache => (&brands::APACHE, "apache"),
    }
}

pub(crate) fn framework_brand(
    framework: conite_core::Framework,
) -> Option<(&'static Icon, &'static str)> {
    match framework {
        conite_core::Framework::Laravel => Some((&brands::LARAVEL, "laravel")),
        conite_core::Framework::Rails => Some((&brands::RAILS, "rails")),
        conite_core::Framework::Phoenix => Some((&brands::PHOENIX, "phoenix")),
        conite_core::Framework::Django => Some((&brands::DJANGO, "django")),
        conite_core::Framework::Rust => Some((&brands::RUST, "rust")),
        _ => None,
    }
}

pub(crate) fn runtime_brand(kind: conite_core::RuntimeKind) -> (&'static Icon, &'static str) {
    use conite_core::RuntimeKind;
    match kind {
        RuntimeKind::Php => (&brands::PHP, "php"),
        RuntimeKind::Node => (&brands::NODE, "node"),
        RuntimeKind::Ruby => (&brands::RUBY, "ruby"),
        RuntimeKind::Elixir => (&brands::ELIXIR, "elixir"),
        RuntimeKind::Python => (&brands::PYTHON, "python"),
        RuntimeKind::Rust => (&brands::RUST, "rust"),
    }
}

pub(crate) fn status_color(p: &Pal, status: &ServiceStatus) -> Color {
    match status {
        ServiceStatus::Running { .. } => p.success,
        ServiceStatus::Failed { .. } => p.danger,
        ServiceStatus::Starting | ServiceStatus::Stopping => p.warning,
        ServiceStatus::Stopped => p.faint,
    }
}

pub(crate) fn status_widget(p: &Pal, k: &Kit, status: &ServiceStatus) -> El {
    if matches!(status, ServiceStatus::Starting | ServiceStatus::Stopping) {
        rune_kit::Spinner::new()
            .size(11.0)
            .color(status_color(p, status))
            .build(k)
    } else {
        dot(status_color(p, status), 8.0)
    }
}

pub(crate) fn scroll_page(children: Vec<El>) -> El {
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .padding(PAGE_PAD)
                .gap(22.0)
                .children(children),
        )
}

fn toast_panel(p: &Pal, k: &Kit, toast: &crate::app::Toast) -> El {
    let ink = if toast.error { p.danger } else { p.success };
    let glyph = if toast.error {
        &ic::WARNING
    } else {
        &ic::CIRCLE_CHECK
    };
    row()
        .key("toast")
        .gap(10.0)
        .items_center()
        .w(380.0)
        .padding(12.0)
        .pr(14.0)
        .radius(10.0)
        .fill(p.layer3)
        .border(1.0, p.border)
        .child(icon(glyph, 16.0).color(ink))
        .child(
            text(toast.message.clone())
                .font(UI)
                .color(p.text)
                .wrap()
                .grow(1.0),
        )
        .child(
            IconButton::new(&ic::CLOSE)
                .variant(IconButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Mini)
                .label("Dismiss")
                .on_press(|s: &mut ConiteApp| s.toast = None)
                .build(k),
        )
}
