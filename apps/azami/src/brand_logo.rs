//! Shared terminal artwork for the Herdr popup and interactive setup.

use crossterm::style::{Colored, available_color_count};
use unicode_width::UnicodeWidthStr;

const WORDMARK: &str = "Azami";
const RESET_FOREGROUND: &str = "\x1b[39m";
type Rgb = [u8; 3];

// Bottom, 65% stop, and top from assets/brand/azami-icon.svg.
const PETAL_STOPS: [[Rgb; 3]; 3] = [
    [[0x70, 0x14, 0x87], [0xa9, 0x22, 0xac], [0xcb, 0x45, 0xc6]],
    [[0x95, 0x11, 0x8e], [0xd5, 0x2c, 0xbe], [0xe8, 0x6b, 0xd6]],
    [[0xbd, 0x15, 0x9e], [0xe8, 0x3f, 0xca], [0xf3, 0x97, 0xe6]],
];
const CENTER: Rgb = [0xd9, 0x2b, 0xb7];

#[derive(Clone, Copy)]
pub enum Layout {
    Horizontal,
    Stacked,
}

#[derive(Clone, Copy)]
pub enum Surface {
    Setup,
    Picker,
}

#[derive(Clone, Copy)]
pub enum Background {
    /// Let the terminal choose a readable foreground when the background is unknown.
    Terminal,
    Light,
    Dark,
}

impl Background {
    fn wordmark(self) -> Option<Rgb> {
        match self {
            Self::Terminal => None,
            Self::Light => Some([0x1f, 0x24, 0x30]),
            Self::Dark => Some([0xf0, 0xf6, 0xfc]),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Depth {
    Plain,
    Ansi16,
    Ansi256,
    Truecolor,
}

#[derive(Clone, Copy)]
pub struct Style {
    depth: Depth,
    background: Background,
}

impl Style {
    pub const PLAIN: Self = Self {
        depth: Depth::Plain,
        background: Background::Terminal,
    };

    #[cfg(feature = "bundled-herdr")]
    pub(crate) const fn color_count(self) -> u16 {
        match self.depth {
            Depth::Plain => 0,
            Depth::Ansi16 => 16,
            Depth::Ansi256 => 256,
            Depth::Truecolor => u16::MAX,
        }
    }

    /// Use the output stream's TTY state and crossterm's existing color policy.
    pub fn detect(is_terminal: bool, background: Background) -> Self {
        if !is_terminal || Colored::ansi_color_disabled_memoized() {
            Self::PLAIN
        } else {
            Self::with_colors(available_color_count(), background)
        }
    }

    fn with_colors(count: u16, background: Background) -> Self {
        let depth = match count {
            u16::MAX => Depth::Truecolor,
            256.. => Depth::Ansi256,
            1.. => Depth::Ansi16,
            0 => Depth::Plain,
        };
        Self { depth, background }
    }

    fn ink(self, rgb: Rgb) -> String {
        match self.depth {
            Depth::Plain => String::new(),
            Depth::Ansi16 => "\x1b[35m".into(),
            Depth::Ansi256 => format!("\x1b[38;5;{}m", xterm_color(rgb)),
            Depth::Truecolor => {
                let [red, green, blue] = rgb;
                format!("\x1b[38;2;{red};{green};{blue}m")
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Logo {
    asset: &'static str,
}

impl Logo {
    pub const fn new(layout: Layout, surface: Surface) -> Self {
        let asset = match (layout, surface) {
            (Layout::Horizontal, Surface::Setup) => {
                include_str!("../../../assets/brand/terminal-horizontal-setup.txt")
            }
            (Layout::Horizontal, Surface::Picker) => {
                include_str!("../../../assets/brand/terminal-horizontal-picker.txt")
            }
            (Layout::Stacked, Surface::Setup) => {
                include_str!("../../../assets/brand/terminal-stacked-setup.txt")
            }
            (Layout::Stacked, Surface::Picker) => {
                include_str!("../../../assets/brand/terminal-stacked-picker.txt")
            }
        };
        Self { asset }
    }

    fn rows(self) -> impl Iterator<Item = (&'static str, &'static str)> {
        self.asset.lines().map(|row| {
            row.split_once('|')
                .expect("terminal logo rows contain artwork and a paint mask")
        })
    }

    pub fn width(self) -> usize {
        self.rows().map(|(text, _)| text.width()).max().unwrap_or(0)
    }

    pub fn height(self) -> usize {
        self.asset.lines().count()
    }

    /// Return display lines without newlines or cursor movement.
    ///
    /// A narrow surface gets the literal wordmark when it fits.
    pub fn render(self, columns: usize, rows: usize, style: Style) -> Vec<String> {
        if self.width() > columns || self.height() > rows {
            return (rows > 0 && columns >= WORDMARK.width())
                .then(|| WORDMARK.to_owned())
                .into_iter()
                .collect();
        }
        if style.depth == Depth::Plain {
            return self.rows().map(|(text, _)| text.into()).collect();
        }

        let mut bounds: [Option<(usize, usize)>; 3] = [None; 3];
        for (row, (_, mask)) in self.rows().enumerate() {
            for layer in mask.bytes().filter_map(layer) {
                bounds[layer] = Some(bounds[layer].map_or((row, row), |(top, _)| (top, row)));
            }
        }
        let center = style.ink(CENTER);
        let wordmark = if style.depth == Depth::Ansi16 {
            None
        } else {
            style.background.wordmark().map(|color| style.ink(color))
        };
        self.rows()
            .enumerate()
            .map(|(row, (text, mask))| {
                let shades: [Option<String>; 3] = std::array::from_fn(|index| {
                    bounds[index]
                        .map(|(top, bottom)| style.ink(petal_color(index, top, bottom, row)))
                });
                let mut line = String::with_capacity(text.len());
                let mut active = None;
                for (glyph, marker) in text.chars().zip(mask.bytes()) {
                    let ink = match marker {
                        b'c' => Some(center.as_str()),
                        b'w' => wordmark.as_deref(),
                        _ => layer(marker).and_then(|index| shades[index].as_deref()),
                    };
                    if active != ink {
                        line.push_str(ink.unwrap_or(RESET_FOREGROUND));
                        active = ink;
                    }
                    line.push(glyph);
                }
                if active.is_some() {
                    line.push_str(RESET_FOREGROUND);
                }
                line
            })
            .collect()
    }
}

fn layer(marker: u8) -> Option<usize> {
    match marker {
        b'o' => Some(0),
        b'm' => Some(1),
        b'i' => Some(2),
        _ => None,
    }
}

fn petal_color(layer: usize, top: usize, bottom: usize, row: usize) -> Rgb {
    let [base, middle, tip] = PETAL_STOPS[layer];
    if top == bottom {
        return middle;
    }
    let span = bottom - top;
    let position = bottom.saturating_sub(row.clamp(top, bottom)) * 100;
    let split = 65 * span;
    let (from, to, offset, length) = if position <= split {
        (base, middle, position, split)
    } else {
        (middle, tip, position - split, 35 * span)
    };
    std::array::from_fn(|channel| {
        let weighted =
            usize::from(from[channel]) * (length - offset) + usize::from(to[channel]) * offset;
        ((weighted + length / 2) / length) as u8
    })
}

fn xterm_color(rgb: Rgb) -> u8 {
    const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

    fn distance(a: Rgb, b: Rgb) -> u32 {
        a.into_iter()
            .zip(b)
            .map(|(left, right)| u32::from(left.abs_diff(right)).pow(2))
            .sum()
    }

    let [r, g, b] = rgb.map(|channel| {
        (0..6)
            .min_by_key(|&index| CUBE[index].abs_diff(channel))
            .expect("the xterm color cube is nonempty")
    });
    let (gray_index, gray_distance) = (0..24)
        .map(|index| (232 + index, distance(rgb, [8 + 10 * index; 3])))
        .min_by_key(|&(_, difference)| difference)
        .expect("the xterm gray ramp is nonempty");
    if gray_distance < distance(rgb, [CUBE[r], CUBE[g], CUBE[b]]) {
        gray_index
    } else {
        (16 + 36 * r + 6 * g + b) as u8
    }
}

#[cfg(test)]
mod tests {
    use unicode_width::UnicodeWidthChar;

    use super::*;

    fn plain_text(line: &str) -> String {
        let mut parts = line.split("\x1b[");
        let mut text = parts.next().unwrap().to_owned();
        for part in parts {
            let (sequence, printed) = part.split_once('m').unwrap();
            assert!(
                sequence
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b';')
            );
            text.push_str(printed);
        }
        text
    }

    #[test]
    fn both_layouts_preserve_braille_columns_at_every_color_depth() {
        for (layout, surface, width, height) in [
            (Layout::Horizontal, Surface::Setup, 24, 8),
            (Layout::Stacked, Surface::Setup, 24, 14),
            (Layout::Horizontal, Surface::Picker, 13, 3),
            (Layout::Stacked, Surface::Picker, 5, 3),
        ] {
            let logo = Logo::new(layout, surface);
            let plain = logo.render(width, height, Style::PLAIN);
            assert_eq!(logo.width(), width);
            assert_eq!(plain.len(), height);
            assert_eq!(plain.join("\n").matches("Azami").count(), 1);
            for (text, mask) in logo.rows() {
                assert_eq!(text.chars().count(), mask.len());
                for (glyph, marker) in text.chars().zip(mask.bytes()) {
                    assert_eq!(glyph.width(), Some(1));
                    assert_eq!(glyph.width_cjk(), Some(1));
                    match marker {
                        b'.' => assert_eq!(glyph, ' '),
                        b'w' => assert!(glyph.is_ascii_alphabetic()),
                        b'o' | b'm' | b'i' | b'c' => {
                            assert!(matches!(glyph, '\u{2801}'..='\u{28ff}'));
                        }
                        _ => panic!("unknown paint marker"),
                    }
                }
            }
            for (count, color) in [
                (8, "\x1b[35m"),
                (256, "\x1b[38;5;"),
                (u16::MAX, "\x1b[38;2;"),
            ] {
                for background in [Background::Terminal, Background::Light, Background::Dark] {
                    let rendered =
                        logo.render(width, height, Style::with_colors(count, background));
                    assert!(rendered.iter().any(|line| line.contains(color)));
                    assert_eq!(
                        rendered
                            .iter()
                            .map(|line| plain_text(line))
                            .collect::<Vec<_>>(),
                        plain
                    );
                }
            }
        }
    }

    #[test]
    fn truecolor_uses_the_wordmark_from_the_matching_svg() {
        let logo = Logo::new(Layout::Horizontal, Surface::Picker);
        for (background, wordmark) in [
            (Background::Light, "\x1b[38;2;31;36;48mAzami"),
            (Background::Dark, "\x1b[38;2;240;246;252mAzami"),
            (Background::Terminal, "  Azami"),
        ] {
            let rendered = logo
                .render(80, 3, Style::with_colors(u16::MAX, background))
                .join("\n");
            assert!(rendered.contains(wordmark), "{rendered:?}");
            assert!(rendered.contains("\x1b[38;2;217;43;183m"));
        }
        for (index, stops) in PETAL_STOPS.iter().enumerate() {
            assert_eq!(petal_color(index, 0, 20, 20), stops[0]);
            assert_eq!(petal_color(index, 0, 20, 7), stops[1]);
            assert_eq!(petal_color(index, 0, 20, 0), stops[2]);
        }
    }

    #[test]
    fn narrow_or_short_surfaces_fall_back_to_the_wordmark() {
        let logo = Logo::new(Layout::Horizontal, Surface::Picker);
        let style = Style::with_colors(u16::MAX, Background::Dark);
        assert_eq!(logo.render(12, 3, style), ["Azami"]);
        assert_eq!(logo.render(80, 2, style), ["Azami"]);
        assert!(logo.render(4, 3, style).is_empty());
        assert!(logo.render(13, 0, style).is_empty());
    }

    #[test]
    fn color_policy_uses_crossterm_and_requires_a_terminal() {
        let logo = Logo::new(Layout::Horizontal, Surface::Setup);
        let plain = logo.render(80, 8, Style::PLAIN);
        assert_eq!(
            logo.render(80, 8, Style::detect(false, Background::Dark)),
            plain
        );
        let terminal = logo.render(80, 8, Style::detect(true, Background::Dark));
        if Colored::ansi_color_disabled_memoized() {
            assert_eq!(terminal, plain);
        } else {
            assert_ne!(terminal, plain);
        }
    }
}
