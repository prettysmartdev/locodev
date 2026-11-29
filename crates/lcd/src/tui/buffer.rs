use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
};
use std::num::NonZeroU16;
const HISTORY: usize = 512;
pub struct Buffer {
    parser: vt100::Parser,
    lines: Vec<Line<'static>>,
    dirty: bool,
    pub top: usize,
    pub horizontal: u16,
    pub follow: bool,
    pub query: String,
    pub gap: bool,
}
impl Default for Buffer {
    fn default() -> Self {
        Self {
            parser: vt100::Parser::new(
                NonZeroU16::new(24).unwrap(),
                NonZeroU16::new(120).unwrap(),
                HISTORY,
            ),
            lines: vec![],
            dirty: true,
            top: 0,
            horizontal: 0,
            follow: false,
            query: String::new(),
            gap: false,
        }
    }
}
impl Buffer {
    pub fn following() -> Self {
        Self {
            follow: true,
            ..Self::default()
        }
    }
    pub fn append(&mut self, text: &str) {
        // Captured pipes have LF rather than a PTY's ONLCR output processing.
        // NEL supplies the same newline semantics without forwarding host controls.
        self.parser.process(text.replace('\n', "\r\n").as_bytes());
        self.dirty = true;
    }
    pub fn replace(&mut self, text: &str) {
        let (rows, cols) = self.parser.screen().size();
        self.parser = vt100::Parser::new(rows, cols, HISTORY);
        self.append(text);
    }
    pub fn resize(&mut self, height: u16, width: u16) {
        let size = (
            NonZeroU16::new(height.clamp(1, 100)).unwrap(),
            NonZeroU16::new(width.clamp(1, 500)).unwrap(),
        );
        if self.parser.screen().size() != size {
            self.parser.set_size(size.0, size.1);
            self.dirty = true;
        }
    }
    fn refresh(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.lines.clear();
        let (rows, cols) = self.parser.screen().size();
        let cursor = self.parser.screen().cursor_position().0 as usize;
        self.parser.screen_mut().set_scrollback(HISTORY);
        let history = self.parser.screen().scrollback();
        self.gap |= history == HISTORY;
        let colors = std::env::var_os("NO_COLOR").is_none();
        for start in (0..history + rows.get() as usize).step_by(rows.get() as usize) {
            let offset = history.saturating_sub(start);
            self.parser.screen_mut().set_scrollback(offset);
            let screen = self.parser.screen();
            let first = start.saturating_sub(history);
            for row in first..rows.get() as usize {
                let mut spans = Vec::new();
                for col in 0..cols.get() {
                    let Some(cell) = screen.cell(row as u16, col) else {
                        continue;
                    };
                    if cell.is_wide_continuation() {
                        continue;
                    }
                    let mut style = Style::default();
                    if colors {
                        style = style.fg(color(cell.fgcolor())).bg(color(cell.bgcolor()));
                    }
                    for (on, modifier) in [
                        (cell.bold(), Modifier::BOLD),
                        (cell.italic(), Modifier::ITALIC),
                        (cell.underline(), Modifier::UNDERLINED),
                        (cell.inverse(), Modifier::REVERSED),
                    ] {
                        if on {
                            style = style.add_modifier(modifier);
                        }
                    }
                    let contents = cell.contents().to_owned();
                    spans.push(Span::styled(
                        if contents.is_empty() {
                            " ".into()
                        } else {
                            contents
                        },
                        style,
                    ));
                }
                self.lines.push(Line::from(spans));
            }
        }
        self.parser.screen_mut().set_scrollback(0);
        while self.lines.len() > history + cursor + 1
            && self
                .lines
                .last()
                .is_some_and(|l| l.to_string().trim().is_empty())
        {
            self.lines.pop();
        }
        // A trailing LF leaves an empty cursor row, not another log entry.
        if self.lines.len() > 1
            && self
                .lines
                .last()
                .is_some_and(|l| l.to_string().trim().is_empty())
        {
            self.lines.pop();
        }
        self.top = self.top.min(self.lines.len().saturating_sub(1));
    }
    pub fn scroll(&mut self, delta: isize) {
        self.refresh();
        self.follow = false;
        self.top = self
            .top
            .saturating_add_signed(delta)
            .min(self.lines.len().saturating_sub(1));
    }
    pub fn search_next(&mut self) {
        self.refresh();
        if self.query.is_empty() || self.lines.is_empty() {
            return;
        }
        let needle = self.query.to_lowercase();
        for offset in 1..=self.lines.len() {
            let pos = (self.top + offset) % self.lines.len();
            if self.lines[pos].to_string().to_lowercase().contains(&needle) {
                self.top = pos;
                self.follow = false;
                break;
            }
        }
    }
    pub fn visible(&mut self, height: usize) -> Text<'static> {
        self.refresh();
        if self.follow {
            self.top = self.lines.len().saturating_sub(height.max(1));
        }
        Text::from(
            self.lines
                .iter()
                .skip(self.top)
                .take(height)
                .cloned()
                .collect::<Vec<_>>(),
        )
    }
    pub fn hint(&self) -> String {
        format!(
            "{}{}{}",
            if self.follow { "follow" } else { "paused" },
            if self.gap { " · history gap" } else { "" },
            if self.query.is_empty() {
                String::new()
            } else {
                format!(" · search retained: {}", self.query)
            }
        )
    }
}
fn color(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_controls_colors_and_split_sequences() {
        let mut b = Buffer::following();
        b.resize(4, 30);
        b.append("old progress\r\x1b[2K\x1b[38;2;12;");
        b.append("34;56mready\x1b[0m\n界!\x1b]52;c;secret\x07");
        let text = b.visible(4);
        assert!(text.to_string().contains("ready"));
        assert!(!text.to_string().contains("old progress"));
        assert!(!text.to_string().contains("secret"));
        assert_eq!(
            text.lines[0].spans[0].style.fg,
            if std::env::var_os("NO_COLOR").is_none() {
                Some(Color::Rgb(12, 34, 56))
            } else {
                None
            }
        );
        assert!(text.to_string().contains("界!"));
    }
    #[test]
    fn scroll_search_and_retention() {
        let mut b = Buffer::following();
        b.resize(4, 30);
        b.append("one\ntwo\nneedle\nfour\n");
        b.visible(2);
        b.scroll(-2);
        b.append("five\n");
        assert!(b.visible(2).to_string().starts_with("one"));
        b.query = "needle".into();
        b.search_next();
        assert!(b.visible(1).to_string().starts_with("needle"));
        for _ in 0..600 {
            b.append("line\n");
        }
        b.visible(4);
        assert!(b.gap);
        assert!(b.lines.len() <= HISTORY + 4);
    }
}
