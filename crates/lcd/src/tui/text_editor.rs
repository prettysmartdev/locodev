//! One layout drives both rendering and cursor movement, including soft wraps.
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Default)]
pub struct Editor {
    pub text: String,
    pub cursor: usize,
    pub width: usize,
    pub preferred: Option<usize>,
}
#[derive(Debug)]
pub struct Row {
    pub start: usize,
    pub end: usize,
    pub stops: Vec<(usize, usize)>,
}
impl Editor {
    pub fn new(text: String) -> Self {
        let text = text.replace("\r\n", "\n").replace('\t', "    ");
        Self {
            cursor: text.len(),
            text,
            width: 60,
            preferred: None,
        }
    }
    pub fn rows(&self) -> Vec<Row> {
        let width = self.width.max(2);
        let mut rows = Vec::new();
        let mut start = 0;
        loop {
            let mut end = start;
            let mut cols = 0;
            let mut space = None;
            let mut hard = false;
            for (offset, ch) in self.text[start..].grapheme_indices(true) {
                let pos = start + offset;
                if ch == "\n" {
                    end = pos;
                    hard = true;
                    break;
                }
                if cols + ch.width().max(1) > width {
                    end = space.filter(|p| *p > start).unwrap_or(pos);
                    break;
                }
                cols += ch.width().max(1);
                end = pos + ch.len();
                if ch.chars().all(char::is_whitespace) {
                    space = Some(end);
                }
            }
            let mut col = 0;
            let mut stops = Vec::new();
            for (i, ch) in self.text[start..end].grapheme_indices(true) {
                stops.push((start + i, col));
                col += ch.width().max(1);
            }
            if hard || end == self.text.len() {
                stops.push((end, col));
            }
            if stops.is_empty() {
                stops.push((start, 0));
            }
            rows.push(Row { start, end, stops });
            if end == self.text.len() {
                break;
            }
            start = if hard { end + 1 } else { end };
        }
        rows
    }
    pub fn position(&self, rows: &[Row]) -> (usize, usize) {
        for (r, row) in rows.iter().enumerate() {
            if let Some((_, col)) = row.stops.iter().find(|(p, _)| *p == self.cursor) {
                return (r, *col);
            }
        }
        (rows.len().saturating_sub(1), 0)
    }
    pub fn key(&mut self, key: KeyEvent, multiline: bool) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let boundaries: Vec<_> = self
            .text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain([self.text.len()])
            .collect();
        let previous = boundaries
            .iter()
            .copied()
            .rfind(|i| *i < self.cursor)
            .unwrap_or(0);
        let next = boundaries
            .iter()
            .copied()
            .find(|i| *i > self.cursor)
            .unwrap_or(self.text.len());
        if matches!(key.code, KeyCode::Up | KeyCode::Down) {
            let rows = self.rows();
            let (row, col) = self.position(&rows);
            let goal = *self.preferred.get_or_insert(col);
            let target = if key.code == KeyCode::Up {
                row.saturating_sub(1)
            } else {
                (row + 1).min(rows.len() - 1)
            };
            self.cursor = rows[target]
                .stops
                .iter()
                .rfind(|(_, c)| *c <= goal)
                .unwrap_or(&rows[target].stops[0])
                .0;
            return;
        }
        self.preferred = None;
        match key.code {
            KeyCode::Left => self.cursor = previous,
            KeyCode::Right => self.cursor = next,
            KeyCode::Home | KeyCode::End => {
                let rows = self.rows();
                let (row, _) = self.position(&rows);
                self.cursor = if key.code == KeyCode::Home {
                    rows[row].stops[0].0
                } else {
                    rows[row].stops.last().unwrap().0
                };
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.text.drain(previous..self.cursor);
                self.cursor = previous;
            }
            KeyCode::Delete if self.cursor < self.text.len() => {
                self.text.drain(self.cursor..next);
            }
            KeyCode::Enter if multiline && self.text.len() < 65536 => {
                self.text.insert(self.cursor, '\n');
                self.cursor += 1;
            }
            KeyCode::Char(c) if !ctrl && !c.is_control() && self.text.len() < 65536 => {
                self.text.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }
    #[test]
    fn wraps_at_words_and_moves_in_visual_rows() {
        let mut e = Editor::new("one two three four".into());
        e.width = 9;
        e.cursor = 2;
        let rows = e.rows();
        assert_eq!(&e.text[rows[0].start..rows[0].end], "one two ");
        e.key(key(KeyCode::Down), true);
        assert_eq!(e.cursor, 10);
        e.key(key(KeyCode::Up), true);
        assert_eq!(e.cursor, 2);
        e.cursor = 7;
        e.key(key(KeyCode::Right), true);
        assert_eq!(e.position(&e.rows()), (1, 0));
        e.key(key(KeyCode::Left), true);
        assert_eq!(e.cursor, 7);
    }
    #[test]
    fn unicode_blank_lines_and_long_words_remain_editable() {
        let mut e = Editor::new("界e\u{301}\n\nabcdefghij".into());
        e.width = 4;
        e.cursor = 0;
        e.key(key(KeyCode::Right), true);
        assert_eq!(e.cursor, 3);
        e.key(key(KeyCode::Right), true);
        assert_eq!(e.cursor, 6);
        e.key(key(KeyCode::Down), true);
        assert_eq!(e.cursor, 7);
        e.key(key(KeyCode::Down), true);
        assert_eq!(e.position(&e.rows()).0, 2);
        e.key(key(KeyCode::Backspace), true);
        assert!(e.text.is_char_boundary(e.cursor));
        e.width = 2;
        assert!(e.rows().len() > 4);
    }
}
