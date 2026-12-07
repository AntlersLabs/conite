//! Conite's type scale and layout constants, carried over from OpenCode's design system.

use rune::{Anim, Curve, Easing, TextStyle};

/// Shared easing for a hover-revealed control, matching OpenCode Desktop's 0.15s fade.
pub const HOVER_FADE: Anim = Anim::new(Curve::tween(0.15, Easing::EASE));

/// Inter at the app's body size: 13 on 16 at weight 440.
pub const UI: TextStyle = TextStyle::new(13.0, 440.0).lh(16.0).tracking(-0.04);
pub const UI_MED: TextStyle = TextStyle::new(13.0, 530.0).lh(16.0).tracking(-0.04);
pub const UI_SMALL: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
/// Body copy: 13 on 20 at 440, tracking -0.04.
pub const BODY: TextStyle = TextStyle::new(13.0, 440.0).lh(20.0).tracking(-0.04);
pub const BODY_MED: TextStyle = TextStyle::new(13.0, 530.0).lh(20.0).tracking(-0.04);
pub const H1: TextStyle = TextStyle::new(20.0, 600.0).lh(26.0).tracking(-0.3);
pub const H2: TextStyle = TextStyle::new(15.0, 600.0).lh(22.0).tracking(-0.1);
pub const H3: TextStyle = TextStyle::new(13.0, 600.0).lh(20.0);
/// A dashboard figure: large enough to scan, small enough to stay dense.
pub const FIGURE: TextStyle = TextStyle::new(24.0, 600.0).lh(28.0).tracking(-0.7);
/// Section eyebrows and table headers.
pub const MICRO: TextStyle = TextStyle::new(11.0, 530.0).lh(14.0).tracking(0.3);
pub const CODE: TextStyle = TextStyle::new(12.0, 440.0).mono().lh(19.0).tracking(-0.04);
pub const CODE_SMALL: TextStyle = TextStyle::new(11.0, 440.0).mono().lh(17.0).tracking(-0.02);

pub const SIDEBAR_W: f32 = 224.0;
pub const HEADER_H: f32 = 64.0;
pub const PAGE_PAD: f32 = 28.0;
pub const CARD_RADIUS: f32 = 12.0;
