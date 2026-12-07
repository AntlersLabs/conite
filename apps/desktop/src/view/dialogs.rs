//! Dialogs: add a site, tune a service, install help, theme gallery and removal.

use conite_core::{
    InstallMethod, InstallState, ProjectKind, ProjectTemplate, ServiceKind, ServiceStatus,
    TestFramework,
};
use conite_ui::brands;
use conite_ui::components::{badge, tile};
use conite_ui::palette::{Pal, pal};
use conite_ui::style::{CODE, CODE_SMALL, H2, MICRO, UI, UI_MED, UI_SMALL};
use conite_ui::themes;
use rune::{El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, Kit, Progress, Spinner, Switch, TextInput,
};
use rune_theme_opencode::icons as ic;

use super::{icon_action, service_brand, status_widget};
use crate::app::{ConiteApp, Modal};

pub fn modal(s: &ConiteApp, p: &Pal, k: &Kit, dark: bool, modal: &Modal, layers: &mut Vec<El>) {
    match modal {
        Modal::AddSite(form) => add_site(p, k, form, layers),
        Modal::NewProject(form) => new_project(p, k, form, layers),
        Modal::Project(project) => project_creation(s, p, k, project, layers),
        Modal::Service(form) => service(s, p, k, form, layers),
        Modal::Install(kind) => install(s, p, k, *kind, layers),
        Modal::Theme => theme(s, p, k, dark, layers),
        Modal::RemoveSite { id, name } => remove(p, k, *id, name, layers),
    }
}

fn base_dialog(key: &str, title: &str) -> Dialog {
    Dialog::new(key, title)
        .open(true)
        .width(520.0)
        .fit()
        .click_outside(true)
        .on_close(|s: &mut ConiteApp| s.modal = None)
}

fn add_site(p: &Pal, k: &Kit, form: &crate::app::AddSiteForm, layers: &mut Vec<El>) {
    let input = TextInput::new(&form.path)
        .placeholder("/home/you/code/project")
        .leading_icon(&ic::FOLDER)
        .width(None)
        .large()
        .on_edit(|s: &mut ConiteApp| match &mut s.modal {
            Some(Modal::AddSite(form)) => &mut form.path,
            _ => unreachable!(),
        })
        .on_submit(|s: &mut ConiteApp, tx| s.submit_site(tx))
        .build(k);

    let mut body = col().w_full().padding(16.0).gap(14.0);
    body = body
        .child(field(p, "Project folder", row().w_full().gap(8.0).child(el().grow(1.0).child(input)).child(
            Button::new("Browse")
                .variant(ButtonVariant::Outline)
                .on_press_tx(|s: &mut ConiteApp, tx| s.browse_folder(tx))
                .build(k),
        )))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .padding(10.0)
                .radius(8.0)
                .fill(p.layer2)
                .child(icon(&ic::INFO, 14.0).color(p.icon_muted))
                .child(
                    text(
                        "Conite reads composer.json, Gemfile, mix.exs and manage.py to identify Laravel, Rails, Phoenix and Django. Your files are never modified."
                            .to_owned(),
                    )
                    .font(UI_SMALL)
                    .color(p.muted)
                    .wrap()
                    .grow(1.0),
                ),
        );
    if let Some(error) = &form.error {
        body = body.child(text(error.clone()).font(UI_SMALL).color(p.danger).wrap());
    }
    body = body.child(footer(
        k,
        "Cancel",
        "Add site",
        |s: &mut ConiteApp, _tx| s.modal = None,
        |s: &mut ConiteApp, tx| s.submit_site(tx),
        false,
    ));

    base_dialog("add-site", "Add a site")
        .description("Point Conite at a project folder. Detection runs before anything is written.")
        .child(body)
        .build(k, layers);
}

fn new_project(p: &Pal, k: &Kit, form: &crate::app::NewProjectForm, layers: &mut Vec<El>) {
    let name = TextInput::new(&form.name)
        .placeholder("my-app")
        .leading_icon(&ic::FOLDER_ADD_LEFT)
        .width(None)
        .large()
        .on_edit(|s: &mut ConiteApp| match &mut s.modal {
            Some(Modal::NewProject(form)) => &mut form.name,
            _ => unreachable!(),
        })
        .on_submit(|s: &mut ConiteApp, tx| s.submit_project(tx))
        .build(k);
    let parent = TextInput::new(&form.parent)
        .placeholder("~/Code")
        .leading_icon(&ic::FOLDER)
        .width(None)
        .on_edit(|s: &mut ConiteApp| match &mut s.modal {
            Some(Modal::NewProject(form)) => &mut form.parent,
            _ => unreachable!(),
        })
        .build(k);

    let mut kinds = row().w_full().gap(5.0);
    for kind in ProjectKind::ALL {
        let selected = form.kind == kind;
        kinds = kinds.child(
            Button::new(kind.label())
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut ConiteApp| {
                    if let Some(Modal::NewProject(form)) = &mut s.modal {
                        form.kind = kind;
                        form.error = None;
                    }
                })
                .build(k),
        );
    }
    let mut templates = row().w_full().gap(5.0);
    for template in ProjectTemplate::ALL {
        let selected = form.template == template;
        templates = templates.child(
            Button::new(template.label())
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut ConiteApp| {
                    if let Some(Modal::NewProject(form)) = &mut s.modal {
                        form.template = template;
                        form.error = None;
                    }
                })
                .build(k),
        );
    }
    let mut tests = row().w_full().gap(5.0);
    for test in [TestFramework::Pest, TestFramework::PhpUnit] {
        let selected = form.test_framework == test;
        tests = tests.child(
            Button::new(test.label())
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .control_size(ControlSize::Small)
                .on_press(move |s: &mut ConiteApp| {
                    if let Some(Modal::NewProject(form)) = &mut s.modal {
                        form.test_framework = test;
                        form.error = None;
                    }
                })
                .build(k),
        );
    }

    let mut badges = row().w_full().gap(6.0);
    if form.kind.is_rust() {
        badges = badges
            .child(badge(k, "Rust"))
            .child(badge(k, "nginx"))
            .child(badge(k, form.kind.label()));
    } else {
        badges = badges
            .child(badge(k, "Laravel"))
            .child(badge(k, "PHP 8.4"))
            .child(badge(k, "SQLite"));
    }
    let mut body = col().w_full().padding(16.0).gap(14.0);
    body = body.child(badges).child(field(p, "Project type", kinds));
    if form.kind.is_rust() {
        body = body
            .child(text(form.kind.detail().to_owned()).font(UI_SMALL).color(p.muted))
            .child(
                text(
                    "Rust and the crates this project needs are downloaded automatically. On Windows, Rust also needs the Visual Studio C++ Build Tools installed."
                        .to_owned(),
                )
                .font(UI_SMALL)
                .color(p.faint)
                .wrap(),
            );
    } else {
        body = body
            .child(field(p, "Starter kit", templates))
            .child(
                text(form.template.detail().to_owned())
                    .font(UI_SMALL)
                    .color(p.muted),
            )
            .child(field(p, "Testing", tests));
    }
    body = body
        .child(field(p, "Project name", name))
        .child(field(
            p,
            "Create inside",
            row()
                .w_full()
                .gap(8.0)
                .child(el().grow(1.0).child(parent))
                .child(
                    Button::new("Browse")
                        .variant(ButtonVariant::Outline)
                        .on_press_tx(|s: &mut ConiteApp, tx| s.browse_project_parent(tx))
                        .build(k),
                ),
        ))
        .child(
            col()
                .w_full()
                .gap(5.0)
                .padding(11.0)
                .radius(8.0)
                .fill(p.layer2)
                .child(
                    text("Conite handles the setup".to_owned())
                        .font(UI_MED)
                        .color(p.text),
                )
                .child(
                    text(if form.kind.is_rust() {
                        "Rust, nginx and the project's crates are downloaded automatically. Conite writes a small web app, builds it with cargo, registers the site and starts it. No terminal or separate installer is needed."
                            .to_owned()
                    } else {
                        "Composer and Node.js already installed on this PC are reused. PHP and nginx are set up automatically, and Conite downloads only what it cannot use from your system. Conite creates the app, runs npm install/build when needed, configures SQLite, runs the first migrations and starts the site. No terminal or separate installer is needed."
                            .to_owned()
                    })
                    .font(UI_SMALL)
                    .color(p.muted)
                    .wrap(),
                ),
        );
    if let Some(error) = &form.error {
        body = body.child(text(error.clone()).font(UI_SMALL).color(p.danger).wrap());
    }
    body = body.child(footer(
        k,
        "Cancel",
        "Create project",
        |s: &mut ConiteApp, _tx| s.modal = None,
        |s: &mut ConiteApp, tx| s.submit_project(tx),
        false,
    ));

    base_dialog("new-project", "Create a project")
        .description("Pick a stack, name it, and Conite does the rest.")
        .width(560.0)
        .child(body)
        .build(k, layers);
}

fn project_creation(
    s: &ConiteApp,
    p: &Pal,
    k: &Kit,
    project: &crate::app::ProjectCreation,
    layers: &mut Vec<El>,
) {
    let done = project.outcome.is_some();
    let mut body = col().w_full().padding(16.0).gap(12.0);
    body = body.child(
        row()
            .w_full()
            .items_center()
            .gap(9.0)
            .child(if done {
                icon(&ic::CIRCLE_CHECK_BOLD, 16.0).color(p.success)
            } else if project.error.is_some() {
                icon(&ic::WARNING_BOLD, 16.0).color(p.danger)
            } else {
                Spinner::new().size(15.0).color(p.accent).build(k)
            })
            .child(
                text(project.stage.clone())
                    .font(UI_MED)
                    .color(if project.error.is_some() {
                        p.danger
                    } else {
                        p.text
                    })
                    .grow(1.0)
                    .wrap(),
            ),
    );
    if !done && project.error.is_none() {
        body = body.child(Progress::new(project.progress).show_value().build(k));
    }
    if !project.lines.is_empty() {
        let mut log = col()
            .w_full()
            .gap(2.0)
            .padding(10.0)
            .radius(8.0)
            .fill(p.layer2);
        for line in project.lines.iter().rev().take(8).rev() {
            log = log.child(text(line.clone()).font(CODE_SMALL).color(p.muted));
        }
        body = body.child(log);
    }
    if let Some(outcome) = &project.outcome
        && let Some(url) = &outcome.url
    {
        body = body
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .padding(11.0)
                    .radius(8.0)
                    .fill(p.success.alpha(0.08))
                    .border(1.0, p.success.alpha(0.30))
                    .child(
                        text("Your project is live".to_owned())
                            .font(UI_MED)
                            .color(p.success),
                    )
                    .child(text(url.clone()).font(CODE).color(p.text).selectable(true)),
            )
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .child(
                        Button::new("Open project")
                            .variant(ButtonVariant::Submit)
                            .on_press_tx({
                                let url = url.clone();
                                move |_s: &mut ConiteApp, tx| {
                                    let _ = tx.open_url(&url);
                                }
                            })
                            .build(k),
                    )
                    .child(
                        Button::new("Open folder")
                            .variant(ButtonVariant::Outline)
                            .on_press_tx({
                                let path = outcome.site.path.clone();
                                move |s: &mut ConiteApp, tx| s.open_path(tx, &path)
                            })
                            .build(k),
                    )
                    .child(el().grow(1.0))
                    .child(
                        Button::new("Close")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut ConiteApp| s.modal = None)
                            .build(k),
                    ),
            );
    }
    if let Some(error) = &project.error {
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .padding(11.0)
                .radius(8.0)
                .fill(p.danger.alpha(0.08))
                .border(1.0, p.danger.alpha(0.30))
                .child(text(error.clone()).font(UI_SMALL).color(p.danger).wrap()),
        );
    }
    if !done && project.error.is_none() {
        body = body.child(
            text("This can take a few minutes on the first project while PHP and Laravel's dependencies download.".to_owned())
                .font(UI_SMALL)
                .color(p.faint)
                .wrap(),
        );
    }
    if !done && project.error.is_some() {
        body = body.child(
            row().gap(6.0).child(
                Button::new("Close")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut ConiteApp| s.modal = None)
                    .build(k),
            ),
        );
    }
    if done
        && project
            .outcome
            .as_ref()
            .and_then(|o| o.url.as_ref())
            .is_none()
    {
        body = body.child(
            row()
                .gap(6.0)
                .child(
                    Button::new("Open folder")
                        .variant(ButtonVariant::Outline)
                        .on_press_tx({
                            let path = project
                                .outcome
                                .as_ref()
                                .map(|o| o.site.path.clone())
                                .unwrap_or_default();
                            move |s: &mut ConiteApp, tx| s.open_path(tx, &path)
                        })
                        .build(k),
                )
                .child(
                    Button::new("Close")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut ConiteApp| s.modal = None)
                        .build(k),
                ),
        );
    }

    let mut dialog = Dialog::new("project-creation", format!("Creating {}", project.name))
        .open(true)
        .width(560.0)
        .fit()
        .click_outside(done || project.error.is_some())
        .child(body);
    if done || project.error.is_some() {
        dialog = dialog.on_close(|s: &mut ConiteApp| s.modal = None);
    }
    dialog.build(k, layers);
    let _ = s;
}

fn service(s: &ConiteApp, p: &Pal, k: &Kit, form: &crate::app::ServiceForm, layers: &mut Vec<El>) {
    let kind = form.kind;
    let Some(snap) = s.service(kind) else { return };
    let (glyph, id) = service_brand(kind);
    let color = brands::brand_color(id, p.dark);
    let installed = snap.installed();
    let running = snap.running() || snap.busy();

    let port_input = TextInput::new(&form.port)
        .width(Some(120.0))
        .on_edit(|s: &mut ConiteApp| match &mut s.modal {
            Some(Modal::Service(form)) => &mut form.port,
            _ => unreachable!(),
        })
        .build(k);
    let binary_input = TextInput::new(&form.binary)
        .placeholder(
            snap.binary
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| "Auto-detect from managed folder, then PATH".to_owned()),
        )
        .leading_icon(&ic::TERMINAL)
        .width(None)
        .on_edit(|s: &mut ConiteApp| match &mut s.modal {
            Some(Modal::Service(form)) => &mut form.binary,
            _ => unreachable!(),
        })
        .build(k);

    let mut body = col().w_full().padding(16.0).gap(16.0);
    let status_label = if installed {
        snap.status.label()
    } else {
        "Not installed"
    };
    body = body.child(
        row()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                el().size(40.0, 40.0)
                    .radius(10.0)
                    .center()
                    .fill(conite_ui::palette::over(
                        p.layer1,
                        color,
                        if p.dark { 0.16 } else { 0.10 },
                    ))
                    .child(icon(glyph, 23.0).color(color)),
            )
            .child(
                text(snap.description.to_owned())
                    .font(UI_SMALL)
                    .color(p.muted)
                    .wrap()
                    .grow(1.0),
            )
            .child(
                row()
                    .gap(6.0)
                    .items_center()
                    .child(status_widget(p, k, &snap.status))
                    .child(text(status_label.to_owned()).font(UI_SMALL).color(p.muted)),
            ),
    );

    if !installed {
        body = body.child(
            row()
                .w_full()
                .gap(9.0)
                .padding(10.0)
                .radius(8.0)
                .fill(p.warning.alpha(0.10))
                .border(1.0, p.warning.alpha(0.35))
                .child(icon(&ic::WARNING, 15.0).color(p.warning))
                .child(
                    text("No executable was found. Install the service or point Conite at a binary below.".to_owned())
                        .font(UI_SMALL)
                        .color(p.text)
                        .wrap()
                        .grow(1.0),
                )
                .child(Button::new("How to install").variant(ButtonVariant::Ghost).control_size(ControlSize::Small).on_press(move |s: &mut ConiteApp| {
                    s.open_install(kind)
                }).build(k)),
        );
    }

    body = body
        .child(field(p, "Port", port_input))
        .child(field(
            p,
            "Executable",
            row()
                .w_full()
                .gap(8.0)
                .child(el().grow(1.0).child(binary_input))
                .child(
                    Button::new("Browse")
                        .variant(ButtonVariant::Outline)
                        .on_press_tx(|s: &mut ConiteApp, tx| s.browse_binary(tx))
                        .build(k),
                ),
        ))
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
                            text("Start with Conite".to_owned())
                                .font(UI_MED)
                                .color(p.text),
                        )
                        .child(
                            text("Launch this service whenever Conite opens.".to_owned())
                                .font(UI_SMALL)
                                .color(p.muted),
                        ),
                )
                .child(
                    Switch::new(form.autostart)
                        .label("Start with Conite")
                        .hide_label()
                        .on_toggle(|s: &mut ConiteApp| {
                            if let Some(Modal::Service(form)) = &mut s.modal {
                                form.autostart = !form.autostart;
                            }
                        })
                        .build(k),
                ),
        )
        .child(el().w_full().h(1.0).fill(p.border));

    if cfg!(windows) && installed {
        body = body.child(
            row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Official build".to_owned()).font(UI_MED).color(p.text))
                        .child(
                            text("Replace the detected executable with the vendor's portable build. Useful when a system package cannot initialize its data directory.".to_owned())
                                .font(UI_SMALL)
                                .color(p.muted)
                                .wrap(),
                        ),
                )
                .child(
                    Button::new("Install")
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Small)
                        .disabled(running)
                        .on_press_tx(move |s: &mut ConiteApp, tx| {
                            s.open_install(kind);
                            s.install_official(kind, tx);
                        })
                        .build(k),
                ),
        );
    }

    body = body.child(
        row()
            .w_full()
            .items_center()
            .gap(10.0)
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(2.0)
                    .child(text("Data folder".to_owned()).font(UI_SMALL).color(p.muted))
                    .child(
                        text(snap.data_dir.to_string_lossy().to_string())
                            .font(CODE_SMALL)
                            .color(p.faint)
                            .truncate(),
                    ),
            )
            .child(icon_action(
                k,
                &ic::FOLDER,
                "Reveal data folder",
                rune_kit::IconButtonVariant::Ghost,
                {
                    let path = snap.data_dir.clone();
                    move |s, tx| s.reveal(tx, &path)
                },
            ))
            .child(if kind.needs_init() && installed && !snap.data_ready {
                Button::new("Initialize")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .on_press_tx(move |s: &mut ConiteApp, tx| s.initialize(kind, tx))
                    .build(k)
            } else if snap.data_ready && kind.needs_init() {
                badge(k, "Initialized")
            } else {
                el()
            }),
    );

    if let ServiceStatus::Failed { message } = &snap.status {
        body = body.child(text(message.clone()).font(UI_SMALL).color(p.danger).wrap());
    }
    if running {
        body = body.child(
            text("Stop the service before changing its port or executable.".to_owned())
                .font(UI_SMALL)
                .color(p.faint),
        );
    }
    if let Some(error) = &form.error {
        body = body.child(text(error.clone()).font(UI_SMALL).color(p.danger).wrap());
    }
    body = body.child(footer(
        k,
        "Cancel",
        "Save",
        |s: &mut ConiteApp, _tx| s.modal = None,
        |s: &mut ConiteApp, tx| s.save_service(tx),
        false,
    ));

    base_dialog("service-config", &format!("{} settings", snap.name))
        .child(body)
        .build(k, layers);
}

fn install(s: &ConiteApp, p: &Pal, k: &Kit, kind: ServiceKind, layers: &mut Vec<El>) {
    let plan = conite_core::install_plan(kind);
    let state = s.core.install_state(kind);
    let log = s.core.install_log(kind, 18);
    let (glyph, brand) = service_brand(kind);
    let color = brands::brand_color(brand, p.dark);

    let mut body = col().w_full().padding(16.0).gap(14.0).child(
        row()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(tile(p, glyph, color, 40.0))
            .child(
                col()
                    .grow(1.0)
                    .gap(2.0)
                    .child(text(kind.name().to_owned()).font(H2).color(p.text))
                    .child(
                        text("Conite installs it, then detects the new executable.".to_owned())
                            .font(UI_SMALL)
                            .color(p.muted)
                            .wrap(),
                    ),
            ),
    );

    match &plan {
        Ok(plan) => {
            body = body
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(badge(k, plan.manager.clone()))
                        .child(
                            text(plan.packages.join(", "))
                                .font(CODE_SMALL)
                                .color(p.muted),
                        )
                        .child(el().grow(1.0))
                        .child(if plan.admin {
                            badge(k, "Administrator")
                        } else {
                            badge(k, "No admin needed")
                        }),
                )
                .child(
                    col()
                        .w_full()
                        .gap(5.0)
                        .child(
                            text(
                                if plan.method == InstallMethod::Download {
                                    "Download"
                                } else {
                                    "Command"
                                }
                                .to_owned(),
                            )
                            .font(MICRO)
                            .color(p.faint)
                            .text_case(rune::TextCase::Uppercase),
                        )
                        .child(code_block(p, &plan.display)),
                )
                .child(text(plan.note.clone()).font(UI_SMALL).color(p.muted).wrap());

            if plan.method == InstallMethod::Terminal && state == InstallState::Idle {
                body = body.child(
                    text("The terminal stays open after the package manager finishes; press Enter there to close it.".to_owned())
                        .font(UI_SMALL)
                        .color(p.faint)
                        .wrap(),
                );
            }

            match &state {
                InstallState::Idle => {
                    body = body.child(footer(
                        k,
                        "Close",
                        "Install now",
                        |s: &mut ConiteApp, _tx| s.modal = None,
                        move |s: &mut ConiteApp, tx| s.install(kind, tx),
                        false,
                    ));
                }
                InstallState::Running => {
                    body = body
                        .child(
                            row()
                                .w_full()
                                .gap(9.0)
                                .padding(10.0)
                                .radius(8.0)
                                .fill(p.layer2)
                                .items_center()
                                .child(
                                    rune_kit::Spinner::new()
                                        .size(14.0)
                                        .color(p.warning)
                                        .build(k),
                                )
                                .child(
                                    text(format!("Installing {}…", kind.name()))
                                        .font(UI_MED)
                                        .color(p.text),
                                )
                                .child(el().grow(1.0))
                                .child(
                                    text("You can close this window".to_owned())
                                        .font(UI_SMALL)
                                        .color(p.faint),
                                ),
                        )
                        .child(install_log(p, &log))
                        .child(
                            row().w_full().justify_end().child(
                                Button::new("Close")
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(|s: &mut ConiteApp| s.modal = None)
                                    .build(k),
                            ),
                        );
                }
                InstallState::Done => {
                    body = body
                        .child(
                            row()
                                .w_full()
                                .gap(9.0)
                                .padding(10.0)
                                .radius(8.0)
                                .fill(p.success.alpha(0.10))
                                .border(1.0, p.success.alpha(0.35))
                                .child(icon(&ic::CIRCLE_CHECK, 15.0).color(p.success))
                                .child(
                                    text(format!("{} is installed.", kind.name()))
                                        .font(UI_MED)
                                        .color(p.text),
                                )
                                .child(el().grow(1.0)),
                        )
                        .child(install_log(p, &log));
                    if kind.needs_init() {
                        body = body.child(
                            text("You can start it now; the first start initializes its data directory automatically.".to_owned())
                                .font(UI_SMALL)
                                .color(p.muted)
                                .wrap(),
                        );
                    }
                    body = body.child(
                        text("Some distributions start the service automatically. If Conite reports the port in use, stop the system service or choose a different port.".to_owned())
                            .font(UI_SMALL)
                            .color(p.faint)
                            .wrap(),
                    );
                    body = body.child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .justify_end()
                            .child(
                                Button::new("Close")
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(|s: &mut ConiteApp| s.modal = None)
                                    .build(k),
                            )
                            .child(
                                Button::new("Open settings")
                                    .variant(ButtonVariant::Submit)
                                    .on_press(move |s: &mut ConiteApp| s.open_service(kind))
                                    .build(k),
                            ),
                    );
                }
                InstallState::Failed { message } => {
                    body = body
                        .child(
                            row()
                                .w_full()
                                .gap(9.0)
                                .padding(10.0)
                                .radius(8.0)
                                .fill(p.danger.alpha(0.10))
                                .border(1.0, p.danger.alpha(0.35))
                                .child(icon(&ic::WARNING, 15.0).color(p.danger))
                                .child(
                                    text(message.clone())
                                        .font(UI_SMALL)
                                        .color(p.text)
                                        .wrap()
                                        .grow(1.0),
                                ),
                        )
                        .child(install_log(p, &log))
                        .child(footer(
                            k,
                            "Close",
                            "Retry",
                            |s: &mut ConiteApp, _tx| s.modal = None,
                            move |s: &mut ConiteApp, tx| s.install(kind, tx),
                            false,
                        ));
                }
            }
        }
        Err(err) => {
            body = body
                .child(
                    row()
                        .w_full()
                        .gap(9.0)
                        .padding(10.0)
                        .radius(8.0)
                        .fill(p.warning.alpha(0.10))
                        .border(1.0, p.warning.alpha(0.35))
                        .child(icon(&ic::INFO, 15.0).color(p.warning))
                        .child(text(err.clone()).font(UI_SMALL).color(p.text).wrap().grow(1.0)),
                )
                .child(
                    text("Install it manually with one of these commands, or choose a portable binary.".to_owned())
                        .font(UI_SMALL)
                        .color(p.muted)
                        .wrap(),
                );
            for (manager, command) in conite_core::service::install_commands(kind) {
                body = body.child(
                    col()
                        .w_full()
                        .gap(5.0)
                        .padding(10.0)
                        .radius(8.0)
                        .fill(p.layer2)
                        .child(
                            text(manager.to_owned())
                                .font(MICRO)
                                .color(p.faint)
                                .text_case(rune::TextCase::Uppercase),
                        )
                        .child(
                            text(command.to_owned())
                                .font(CODE)
                                .color(p.text)
                                .selectable(true),
                        ),
                );
            }
            body = body.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .justify_end()
                    .child(
                        Button::new("Close")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut ConiteApp| s.modal = None)
                            .build(k),
                    )
                    .child(
                        Button::new("Download page")
                            .variant(ButtonVariant::Ghost)
                            .on_press_tx(move |_s: &mut ConiteApp, tx| {
                                let _ = tx.open_url(kind.docs());
                            })
                            .build(k),
                    )
                    .child(
                        Button::new("Set binary path")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut ConiteApp| s.open_service(kind))
                            .build(k),
                    ),
            );
        }
    }

    Dialog::new("install-service", format!("Install {}", kind.name()))
        .open(true)
        .description(
            "Nothing installs until you press Install now, and the exact command is shown first.",
        )
        .width(620.0)
        .fit()
        .click_outside(true)
        .on_close(|s: &mut ConiteApp| s.modal = None)
        .child(body)
        .build(k, layers);
}

fn code_block(p: &Pal, code: &str) -> El {
    col()
        .w_full()
        .padding(10.0)
        .radius(8.0)
        .fill(p.bg_deep)
        .border(1.0, p.border)
        .child(
            text(code.to_owned())
                .font(CODE)
                .color(p.text)
                .wrap()
                .selectable(true),
        )
}

fn install_log(p: &Pal, log: &[String]) -> El {
    let mut panel = col()
        .w_full()
        .h(148.0)
        .padding(10.0)
        .gap(2.0)
        .radius(8.0)
        .fill(p.bg_deep)
        .border(1.0, p.border)
        .scroll(ScrollSpec::stick_bottom());
    if log.is_empty() {
        panel = panel.child(
            text("Waiting for output…".to_owned())
                .font(CODE_SMALL)
                .color(p.faint),
        );
    } else {
        for (index, line) in log.iter().enumerate() {
            panel = panel.child(
                text(line.clone())
                    .key(format!("install-log-{index}"))
                    .font(CODE_SMALL)
                    .color(p.muted)
                    .wrap(),
            );
        }
    }
    panel
}

fn theme(s: &ConiteApp, p: &Pal, k: &Kit, dark: bool, layers: &mut Vec<El>) {
    let current = s.settings.theme.clone();
    let all = themes::all();
    let mut rows = Vec::new();
    for chunk in all.chunks(3) {
        let mut line = row().w_full().gap(10.0).items_stretch();
        for info in chunk {
            themes::set_active(&info.id);
            let palette = pal(dark);
            line = line.child(theme_card(
                p,
                palette,
                &info.id,
                &info.name,
                info.id == current,
            ));
        }
        for _ in chunk.len()..3 {
            line = line.child(el().grow(1.0));
        }
        rows.push(line);
    }
    themes::set_active(&current);

    let grid = col()
        .w_full()
        .h(430.0)
        .gap(10.0)
        .scroll(ScrollSpec::default())
        .child(col().w_full().gap(10.0).children(rows));
    let body = col().w_full().padding(16.0).gap(12.0).child(grid);

    Dialog::new("theme-picker", "Appearance")
        .open(true)
        .description("All of OpenCode's themes, resolved from the shipped theme files.")
        .width(760.0)
        .fit()
        .click_outside(true)
        .on_close(|s: &mut ConiteApp| s.modal = None)
        .child(body)
        .build(k, layers);
}

fn theme_card(chrome: &Pal, palette: &Pal, id: &str, name: &str, active: bool) -> El {
    let preview = row()
        .w_full()
        .h(66.0)
        .radius(7.0)
        .clip_rounded(7.0)
        .fill(palette.bg_base)
        .border(1.0, palette.border)
        .child(
            col()
                .w(68.0)
                .h_full()
                .padding(8.0)
                .gap(5.0)
                .fill(palette.bg_deep)
                .child(
                    el().w_full()
                        .h(5.0)
                        .radius(3.0)
                        .fill(palette.accent.alpha(0.9)),
                )
                .child(
                    el().w(38.0)
                        .h(4.0)
                        .radius(2.0)
                        .fill(palette.muted.alpha(0.5)),
                )
                .child(
                    el().w(30.0)
                        .h(4.0)
                        .radius(2.0)
                        .fill(palette.muted.alpha(0.35)),
                )
                .child(
                    el().w(34.0)
                        .h(4.0)
                        .radius(2.0)
                        .fill(palette.muted.alpha(0.35)),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .padding(9.0)
                .gap(6.0)
                .child(
                    el().w(52.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(palette.text.alpha(0.8)),
                )
                .child(
                    row()
                        .w_full()
                        .gap(5.0)
                        .child(
                            el().grow(1.0)
                                .h(18.0)
                                .radius(4.0)
                                .fill(palette.layer2)
                                .border(1.0, palette.border),
                        )
                        .child(
                            el().grow(1.0)
                                .h(18.0)
                                .radius(4.0)
                                .fill(palette.layer2)
                                .border(1.0, palette.border),
                        ),
                )
                .child(
                    el().w(70.0)
                        .h(4.0)
                        .radius(2.0)
                        .fill(palette.muted.alpha(0.4)),
                ),
        );

    let id = id.to_owned();
    col()
        .key(format!("theme-{id}"))
        .grow(1.0)
        .padding(8.0)
        .gap(8.0)
        .radius(10.0)
        .cursor(rune::Cursor::Pointer)
        .hover_fill(chrome.hover)
        .border(1.0, if active { chrome.accent } else { chrome.border })
        .on_press_tx(move |s: &mut ConiteApp, tx| s.choose_theme(&id, tx))
        .child(preview)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(text(name.to_owned()).font(UI_SMALL).color(chrome.text))
                .child(el().grow(1.0))
                .child(if active {
                    icon(&ic::CHECK, 13.0).color(chrome.accent)
                } else {
                    el()
                }),
        )
}

fn remove(p: &Pal, k: &Kit, id: u64, name: &str, layers: &mut Vec<El>) {
    let body = col()
        .w_full()
        .padding(16.0)
        .gap(14.0)
        .child(
            text(format!("Remove {name} from Conite? The project folder and its files stay exactly where they are."))
                .font(UI)
                .color(p.muted)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(|s: &mut ConiteApp| s.modal = None).build(k))
                .child(
                    Button::new("Remove site")
                        .variant(ButtonVariant::Danger)
                        .on_press_tx(move |s: &mut ConiteApp, tx| s.remove_site(id, tx))
                        .build(k),
                ),
        );

    base_dialog("remove-site", "Remove site")
        .child(body)
        .build(k, layers);
}

fn field(p: &Pal, label: &str, control: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(label.to_owned()).font(UI_SMALL).color(p.muted))
        .child(control)
}

fn footer(
    k: &Kit,
    cancel: &str,
    confirm: &str,
    on_cancel: impl Fn(&mut ConiteApp, &mut Tx) + 'static,
    on_confirm: impl Fn(&mut ConiteApp, &mut Tx) + 'static,
    danger: bool,
) -> El {
    row()
        .w_full()
        .gap(8.0)
        .justify_end()
        .child(
            Button::new(cancel)
                .variant(ButtonVariant::Ghost)
                .on_press_tx(on_cancel)
                .build(k),
        )
        .child(
            Button::new(confirm)
                .variant(if danger {
                    ButtonVariant::Danger
                } else {
                    ButtonVariant::Submit
                })
                .on_press_tx(on_confirm)
                .build(k),
        )
}
