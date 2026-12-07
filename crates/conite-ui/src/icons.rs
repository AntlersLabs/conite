//! The handful of glyphs OpenCode's catalog doesn't carry, drawn to match its 16 point grid.

use rune::Icon;

/// A solid play triangle, for starting a service (the catalog's triangle is a dropdown caret).
pub static PLAY: Icon = Icon {
    name: "play",
    view: 16.0,
    body: r##"<path d="M5.4 3.15c0-.57.62-.93 1.12-.65l7.2 4.15c.5.29.5 1.01 0 1.3l-7.2 4.15a.75.75 0 0 1-1.12-.65V3.15Z" fill="currentColor"/>"##,
};
