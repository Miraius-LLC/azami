//! Shared alternate-screen and terminal text helpers for the interactive CLI.

use std::io::{self, Write};

use crossterm::{
    cursor::{Hide, Show},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use unicode_width::UnicodeWidthChar;

pub(super) struct Screen<W: Write>(W);

impl<W: Write> Screen<W> {
    pub(super) fn open(output: W) -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut screen = Self(output);
        execute!(screen.0, EnterAlternateScreen, Hide)?;
        Ok(screen)
    }

    pub(super) fn output(&mut self) -> &mut W {
        &mut self.0
    }
}

impl<W: Write> Drop for Screen<W> {
    fn drop(&mut self) {
        let _ = execute!(self.0, Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

pub(super) fn plain(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                '�'
            } else {
                character
            }
        })
        .collect()
}

pub(super) fn clip(value: &str, max: u16) -> String {
    let mut columns = 0;
    plain(value)
        .chars()
        .take_while(|character| {
            columns += character.width().unwrap_or(0);
            columns <= usize::from(max)
        })
        .collect()
}

pub(super) fn wrap(value: &str, width: u16) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut columns = 0;
    for word in value.split_whitespace() {
        let length: usize = word.chars().filter_map(UnicodeWidthChar::width).sum();
        if !line.is_empty() && columns + 1 + length > usize::from(width) {
            lines.push(std::mem::take(&mut line));
            columns = 0;
        }
        if !line.is_empty() {
            line.push(' ');
            columns += 1;
        }
        for character in plain(word).chars() {
            let size = character.width().unwrap_or(0);
            if columns + size > usize::from(width) && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                columns = 0;
            }
            if size <= usize::from(width) {
                line.push(character);
                columns += size;
            }
        }
    }
    lines.push(line);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_labels_strip_terminal_controls_and_bidi_overrides() {
        assert_eq!(plain("Editor\x1b]52;value\u{202e}"), "Editor�]52;value�");
        assert_eq!(clip("Editor\x1b]52;value", 7), "Editor�");
    }
}
