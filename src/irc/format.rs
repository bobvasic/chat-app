//! Text formatting codes used on IRC (bold, colours and so on) and web links.

use std::ops::Range;

/// An RGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub u8, pub u8, pub u8);

impl Color {
    fn from_hex(value: u32) -> Self {
        Self((value >> 16) as u8, (value >> 8) as u8, value as u8)
    }

    /// Relative luminance between 0 (black) and 1 (white).
    pub fn luminance(self) -> f64 {
        fn channel(value: u8) -> f64 {
            let c = f64::from(value) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// WCAG contrast ratio between two colours, from 1 to 21.
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        let (light, dark) = if a > b { (a, b) } else { (b, a) };
        (light + 0.05) / (dark + 0.05)
    }

    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// The text style in effect for a span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub monospace: bool,
    pub reverse: bool,
    pub foreground: Option<Color>,
    pub background: Option<Color>,
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

const BOLD: char = '\u{2}';
const COLOR: char = '\u{3}';
const HEX_COLOR: char = '\u{4}';
const RESET: char = '\u{f}';
const MONOSPACE: char = '\u{11}';
const REVERSE: char = '\u{16}';
const ITALIC: char = '\u{1d}';
const STRIKETHROUGH: char = '\u{1e}';
const UNDERLINE: char = '\u{1f}';

/// The 99 colours of the extended mIRC palette; 99 means "default".
const PALETTE: [u32; 99] = [
    0xffffff, 0x000000, 0x00007f, 0x009300, 0xff0000, 0x7f0000, 0x9c009c, 0xfc7f00, 0xffff00,
    0x00fc00, 0x009393, 0x00ffff, 0x0000fc, 0xff00ff, 0x7f7f7f, 0xd2d2d2, 0x470000, 0x472100,
    0x474700, 0x324700, 0x004700, 0x00472c, 0x004747, 0x002747, 0x000047, 0x2e0047, 0x470047,
    0x47002a, 0x740000, 0x743a00, 0x747400, 0x517400, 0x007400, 0x007449, 0x007474, 0x004074,
    0x000074, 0x4b0074, 0x740074, 0x740045, 0xb50000, 0xb56300, 0xb5b500, 0x7db500, 0x00b500,
    0x00b571, 0x00b5b5, 0x0063b5, 0x0000b5, 0x7500b5, 0xb500b5, 0xb5006b, 0xff0000, 0xff8c00,
    0xffff00, 0xb2ff00, 0x00ff00, 0x00ffa0, 0x00ffff, 0x008cff, 0x0000ff, 0xa500ff, 0xff00ff,
    0xff0098, 0xff5959, 0xffb459, 0xffff71, 0xcfff60, 0x6fff6f, 0x65ffc9, 0x6dffff, 0x59b4ff,
    0x5959ff, 0xc459ff, 0xff66ff, 0xff59bc, 0xff9c9c, 0xffd39c, 0xffff9c, 0xe2ff9c, 0x9cff9c,
    0x9cffdb, 0x9cffff, 0x9cd3ff, 0x9c9cff, 0xdc9cff, 0xff9cff, 0xff94d3, 0x000000, 0x131313,
    0x282828, 0x363636, 0x4d4d4d, 0x656565, 0x818181, 0x9f9f9f, 0xbcbcbc, 0xe2e2e2, 0xffffff,
];

/// The colour for a palette index, or `None` for the default colour (99) and
/// out-of-range values.
pub fn palette(index: u8) -> Option<Color> {
    PALETTE
        .get(usize::from(index))
        .map(|value| Color::from_hex(*value))
}

/// Splits text into styled spans, interpreting the formatting codes.
pub fn parse(input: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut style = Style::default();
    let mut text = String::new();
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        let before = style;
        match c {
            BOLD => style.bold = !style.bold,
            ITALIC => style.italic = !style.italic,
            UNDERLINE => style.underline = !style.underline,
            STRIKETHROUGH => style.strikethrough = !style.strikethrough,
            MONOSPACE => style.monospace = !style.monospace,
            REVERSE => style.reverse = !style.reverse,
            RESET => style = Style::default(),
            COLOR => match take_digits(&mut chars) {
                None => {
                    style.foreground = None;
                    style.background = None;
                }
                Some(foreground) => {
                    style.foreground = palette(foreground);
                    if comma_then(&mut chars, |c| c.is_ascii_digit()) {
                        style.background = take_digits(&mut chars).and_then(palette);
                    }
                }
            },
            HEX_COLOR => match take_hex(&mut chars) {
                None => {
                    style.foreground = None;
                    style.background = None;
                }
                Some(foreground) => {
                    style.foreground = Some(foreground);
                    if comma_then(&mut chars, |c| c.is_ascii_hexdigit()) {
                        style.background = take_hex(&mut chars);
                    }
                }
            },
            other => {
                text.push(other);
                continue;
            }
        }
        if style != before && !text.is_empty() {
            spans.push(Span {
                text: std::mem::take(&mut text),
                style: before,
            });
        }
    }
    if !text.is_empty() {
        spans.push(Span { text, style });
    }
    spans
}

/// The text with every formatting code removed.
pub fn strip(input: &str) -> String {
    parse(input).into_iter().map(|span| span.text).collect()
}

type Chars<'a> = std::iter::Peekable<std::str::Chars<'a>>;

/// Reads up to two decimal digits.
fn take_digits(chars: &mut Chars) -> Option<u8> {
    let mut value: Option<u8> = None;
    for _ in 0..2 {
        match chars.peek().and_then(|c| c.to_digit(10)) {
            Some(digit) => {
                chars.next();
                value = Some(value.unwrap_or(0) * 10 + digit as u8);
            }
            None => break,
        }
    }
    value
}

/// Reads exactly six hexadecimal digits.
fn take_hex(chars: &mut Chars) -> Option<Color> {
    let mut lookahead = chars.clone();
    let mut value = 0u32;
    for _ in 0..6 {
        value = value * 16 + lookahead.next()?.to_digit(16)?;
    }
    *chars = lookahead;
    Some(Color::from_hex(value))
}

/// Consumes a comma when the character after it satisfies `next_ok`.
fn comma_then(chars: &mut Chars, next_ok: impl Fn(char) -> bool) -> bool {
    if chars.peek() != Some(&',') {
        return false;
    }
    let mut lookahead = chars.clone();
    lookahead.next();
    if lookahead.peek().is_some_and(|c| next_ok(*c)) {
        chars.next();
        true
    } else {
        false
    }
}

/// Byte ranges of web links (`http://`, `https://` and `www.`) in plain text.
pub fn find_urls(text: &str) -> Vec<Range<usize>> {
    const STARTS: [&str; 3] = ["https://", "http://", "www."];
    // ASCII lower-casing keeps every byte offset unchanged.
    let lower = text.to_ascii_lowercase();
    let mut urls = Vec::new();
    let mut from = 0;
    while from < text.len() {
        let Some((start, prefix)) = STARTS
            .iter()
            .filter_map(|prefix| lower[from..].find(prefix).map(|i| (from + i, *prefix)))
            .min_by_key(|(start, _)| *start)
        else {
            break;
        };
        // A link starts a word: "xhttp://" is not one.
        if text[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
        {
            from = start + 1;
            continue;
        }
        let mut end = text[start..]
            .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"'))
            .map_or(text.len(), |len| start + len);
        // Trailing punctuation usually belongs to the sentence, and a closing
        // bracket only belongs to the link when the link opened one.
        while let Some(last) = text[start..end].chars().next_back() {
            let url = &text[start..end];
            let trim = match last {
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' => true,
                ')' => url.matches('(').count() < url.matches(')').count(),
                ']' => url.matches('[').count() < url.matches(']').count(),
                _ => false,
            };
            if !trim {
                break;
            }
            end -= last.len_utf8();
        }
        if end > start + prefix.len() {
            urls.push(start..end);
        }
        from = end.max(start + 1);
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> Span {
        Span {
            text: text.to_string(),
            style: Style::default(),
        }
    }

    #[test]
    fn plain_text_is_one_span() {
        assert_eq!(parse("hello"), vec![plain("hello")]);
        assert!(parse("").is_empty());
    }

    #[test]
    fn toggles_bold_and_resets() {
        let spans = parse("a\u{2}b\u{2}c\u{2}\u{1d}d\u{f}e");
        assert_eq!(spans.len(), 5);
        assert_eq!(spans[0], plain("a"));
        assert!(spans[1].style.bold && spans[1].text == "b");
        assert_eq!(spans[2], plain("c"));
        assert!(spans[3].style.bold && spans[3].style.italic);
        assert_eq!(spans[4], plain("e"));
    }

    #[test]
    fn reads_colours_with_background() {
        let spans = parse("\u{3}4,12red on blue\u{3} plain");
        assert_eq!(spans[0].style.foreground, Some(Color(0xff, 0, 0)));
        assert_eq!(spans[0].style.background, Some(Color(0, 0, 0xfc)));
        assert_eq!(spans[0].text, "red on blue");
        assert_eq!(spans[1], plain(" plain"));
    }

    #[test]
    fn comma_without_digit_is_text() {
        let spans = parse("\u{3}3,text");
        assert_eq!(spans[0].text, ",text");
        assert_eq!(spans[0].style.foreground, Some(Color(0, 0x93, 0)));
        assert_eq!(spans[0].style.background, None);
    }

    #[test]
    fn colour_reads_at_most_two_digits() {
        let spans = parse("\u{3}0412");
        assert_eq!(spans[0].text, "12");
        assert_eq!(spans[0].style.foreground, Some(Color(0xff, 0, 0)));
    }

    #[test]
    fn colour_99_means_default() {
        let spans = parse("\u{3}99x");
        assert_eq!(spans[0], plain("x"));
    }

    #[test]
    fn reads_hex_colours() {
        let spans = parse("\u{4}ff8800,000000orange\u{4}x");
        assert_eq!(spans[0].style.foreground, Some(Color(0xff, 0x88, 0)));
        assert_eq!(spans[0].style.background, Some(Color(0, 0, 0)));
        assert_eq!(spans[1], plain("x"));
    }

    #[test]
    fn strips_every_code() {
        assert_eq!(
            strip("\u{2}bold\u{2} \u{3}4,1red\u{3} \u{1f}under\u{f}"),
            "bold red under"
        );
    }

    #[test]
    fn measures_contrast() {
        let white = Color(255, 255, 255);
        let black = Color(0, 0, 0);
        assert!((white.contrast(black) - 21.0).abs() < 0.01);
        assert!((white.contrast(white) - 1.0).abs() < 0.01);
        assert_eq!(Color(0x1c, 0x71, 0xd8).to_hex(), "#1c71d8");
    }

    fn links(text: &str) -> Vec<&str> {
        find_urls(text)
            .into_iter()
            .map(|range| &text[range])
            .collect()
    }

    #[test]
    fn finds_links_and_trims_punctuation() {
        assert_eq!(
            links("see https://example.com/a_(b) and http://x.y."),
            ["https://example.com/a_(b)", "http://x.y"]
        );
        assert_eq!(
            links("(visit www.rust-lang.org, now)"),
            ["www.rust-lang.org"]
        );
        assert_eq!(
            links("HTTPS://EXAMPLE.COM/Path?q=1!"),
            ["HTTPS://EXAMPLE.COM/Path?q=1"]
        );
    }

    #[test]
    fn ignores_non_links() {
        assert!(links("nohttp://x").is_empty());
        assert!(links("http://").is_empty());
        assert!(links("just text").is_empty());
    }

    #[test]
    fn handles_multibyte_text_around_links() {
        assert_eq!(
            links("čćž https://hr.example/š ok"),
            ["https://hr.example/š"]
        );
    }
}
