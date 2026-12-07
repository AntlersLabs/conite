//! The small set of Conite controls every page shares.

use rune::{Color, El, Icon, col, el, icon, row, text};
use rune_kit::{Badge, BadgeVariant, Kit};

use crate::palette::{Pal, over};
use crate::style::{BODY, H2, H3, MICRO, UI, UI_MED, UI_SMALL};

/// A raised surface: layer 1, a hairline edge and the app's card radius.
pub fn card(p: &Pal) -> El {
    col()
        .fill(p.layer1)
        .border(1.0, p.border)
        .radius(crate::style::CARD_RADIUS)
}

/// A flat inset surface for rows nested inside a card.
pub fn inset(p: &Pal) -> El {
    col().fill(p.layer2).radius(8.0)
}

/// A brand or service mark on a tinted rounded tile.
pub fn tile(p: &Pal, glyph: &'static Icon, color: Color, size: f32) -> El {
    let tinted = over(p.layer1, color, if p.dark { 0.16 } else { 0.10 });
    el().size(size, size)
        .radius(size * 0.28)
        .center()
        .fill(tinted)
        .border(1.0, p.border_muted)
        .child(icon(glyph, size * 0.58).color(color))
}

/// A small status light with a soft halo.
pub fn dot(color: Color, size: f32) -> El {
    el().size(size, size)
        .radius(size / 2.0)
        .center()
        .fill(color.alpha(0.18))
        .child(
            el().size((size * 0.46).max(3.0), (size * 0.46).max(3.0))
                .radius(size)
                .fill(color),
        )
}

pub fn badge(k: &Kit, label: impl Into<String>) -> El {
    Badge::new(label).build(k)
}

pub fn badge_accent(k: &Kit, label: impl Into<String>) -> El {
    Badge::new(label).variant(BadgeVariant::Accent).build(k)
}

/// A section heading with an optional caption and trailing control.
pub fn section(p: &Pal, title: &str, caption: Option<&str>, action: Option<El>) -> El {
    let mut head = row().w_full().gap(10.0).items_center();
    head = head.child(text(title.to_owned()).font(H2).color(p.text));
    if let Some(caption) = caption {
        head = head.child(text(caption.to_owned()).font(UI_SMALL).color(p.faint));
    }
    head = head.child(el().grow(1.0));
    if let Some(action) = action {
        head = head.child(action);
    }
    head
}

/// One navigation row in the sidebar.
pub fn nav_item<S: 'static>(
    p: &Pal,
    glyph: &'static Icon,
    label: &str,
    active: bool,
    count: Option<usize>,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let mut item = row()
        .key(format!("nav-{}", label.to_lowercase().replace(' ', "-")))
        .w_full()
        .h(32.0)
        .px(9.0)
        .gap(10.0)
        .center_y()
        .radius(7.0)
        .cursor(rune::Cursor::Pointer)
        .on_press(on_press);
    item = if active {
        item.fill(p.layer2)
    } else {
        item.fill(Color::TRANSPARENT).hover_fill(p.hover)
    };
    item = item
        .child(icon(glyph, 16.0).color(if active { p.icon } else { p.icon_muted }))
        .child(
            text(label.to_owned())
                .font(if active { UI_MED } else { UI })
                .color(if active { p.text } else { p.muted })
                .grow(1.0),
        );
    if let Some(count) = count {
        item = item.child(
            text(count.to_string())
                .font(UI_SMALL)
                .color(if active { p.muted } else { p.faint })
                .fill(if active { p.layer3 } else { Color::TRANSPARENT })
                .px(6.0)
                .py(2.0)
                .radius(4.0),
        );
    }
    item
}

/// A compact label/value pair for settings and service details.
pub fn kv(p: &Pal, label: &str, value: &str) -> El {
    row()
        .w_full()
        .gap(16.0)
        .items_start()
        .child(
            text(label.to_owned())
                .font(UI)
                .color(p.faint)
                .w(132.0)
                .shrink(),
        )
        .child(
            text(value.to_owned())
                .font(UI)
                .color(p.text)
                .wrap()
                .grow(1.0),
        )
}

/// A label above a value, used in stat cards and dialogs.
pub fn field_label(p: &Pal, label: &str) -> El {
    text(label.to_owned())
        .font(MICRO)
        .color(p.faint)
        .text_case(rune::TextCase::Uppercase)
}

/// A one-line empty state with an icon, a title, a description and an optional action.
pub fn empty(p: &Pal, glyph: &'static Icon, title: &str, body: &str, action: Option<El>) -> El {
    let mut panel = col().w_full().center().gap(10.0).py(36.0).px(24.0);
    panel = panel
        .child(
            el().size(44.0, 44.0)
                .radius(12.0)
                .center()
                .fill(p.layer2)
                .border(1.0, p.border)
                .child(icon(glyph, 20.0).color(p.icon_muted)),
        )
        .child(text(title.to_owned()).font(H3).color(p.text))
        .child(
            text(body.to_owned())
                .font(BODY)
                .color(p.muted)
                .max_w(360.0)
                .wrap(),
        );
    if let Some(action) = action {
        panel = panel.child(el().h(4.0)).child(action);
    }
    panel
}

/// A coloured framework chip: brand mark, name, and a quiet version.
pub fn framework_chip(p: &Pal, glyph: Option<&'static Icon>, name: &str, color: Color) -> El {
    let mut chip = row()
        .h(22.0)
        .px(7.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .fill(over(p.layer1, color, if p.dark { 0.14 } else { 0.08 }));
    if let Some(glyph) = glyph {
        chip = chip.child(icon(glyph, 12.0).color(color));
    }
    chip.child(text(name.to_owned()).font(UI_SMALL).color(p.text))
}

/// A quiet raised button label for the page header: 28 tall, ghost with a hairline.
pub fn quiet_button<S: 'static>(
    k: &Kit,
    label: &str,
    glyph: Option<&'static Icon>,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    let mut button = rune_kit::Button::new(label).variant(rune_kit::ButtonVariant::Ghost);
    if let Some(glyph) = glyph {
        button = button.icon(glyph);
    }
    button.on_press_tx(on_press).build(k)
}
