//! Colours for nicknames and message styles, for the light and dark styles.

use chat_app::irc::format::Color;
use chat_app::model::nick_color_index;
use gtk::gdk;

/// Number of distinct nickname colours.
pub const NICK_COLORS: usize = 16;

/// Text colours that depend on the light or dark style.
pub struct Theme {
    pub foreground: gdk::RGBA,
    pub background: gdk::RGBA,
    pub dim: gdk::RGBA,
    pub own_nick: gdk::RGBA,
    pub link: gdk::RGBA,
    pub notice: gdk::RGBA,
    pub error: gdk::RGBA,
    pub mention: gdk::RGBA,
}

pub fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            foreground: hex(0xffffff),
            background: hex(0x1e1e1e),
            dim: gdk::RGBA::new(1.0, 1.0, 1.0, 0.5),
            own_nick: hex(0x99c1f1),
            link: hex(0x78aeed),
            notice: hex(0xdc8add),
            error: hex(0xff7b63),
            mention: gdk::RGBA::new(0.21, 0.52, 0.89, 0.24),
        }
    } else {
        Theme {
            foreground: gdk::RGBA::new(0.0, 0.0, 0.024, 0.85),
            background: hex(0xffffff),
            dim: gdk::RGBA::new(0.0, 0.0, 0.024, 0.5),
            own_nick: hex(0x1a5fb4),
            link: hex(0x1c71d8),
            notice: hex(0x813d9c),
            error: hex(0xc01c28),
            mention: gdk::RGBA::new(0.21, 0.52, 0.89, 0.14),
        }
    }
}

/// The colour of slot `index`, readable on the light or dark background.
pub fn nick_color(index: usize, dark: bool) -> gdk::RGBA {
    let hue = ((index % NICK_COLORS) as f32 * 360.0 / NICK_COLORS as f32 + 10.0) % 360.0;
    let (saturation, lightness) = if dark { (0.62, 0.72) } else { (0.72, 0.38) };
    let (red, green, blue) = hsl_to_rgb(hue, saturation, lightness);
    gdk::RGBA::new(red, green, blue, 1.0)
}

/// The colour for a nickname.
pub fn for_nick(nick: &str, dark: bool) -> gdk::RGBA {
    nick_color(nick_color_index(nick, NICK_COLORS), dark)
}

/// `#rrggbb` for Pango markup.
pub fn css_hex(color: &gdk::RGBA) -> String {
    to_color(color).to_hex()
}

pub fn to_color(color: &gdk::RGBA) -> Color {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color(
        channel(color.red()),
        channel(color.green()),
        channel(color.blue()),
    )
}

pub fn from_color(color: Color) -> gdk::RGBA {
    gdk::RGBA::new(
        f32::from(color.0) / 255.0,
        f32::from(color.1) / 255.0,
        f32::from(color.2) / 255.0,
        1.0,
    )
}

fn hex(value: u32) -> gdk::RGBA {
    from_color(Color((value >> 16) as u8, (value >> 8) as u8, value as u8))
}

fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> (f32, f32, f32) {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (red, green, blue) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let offset = lightness - chroma / 2.0;
    (red + offset, green + offset, blue + offset)
}
