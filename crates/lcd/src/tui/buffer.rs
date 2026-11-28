use std::collections::VecDeque;
const LIMIT: usize = 32 * 1024;
#[derive(Default)]
pub struct Buffer {
    lines: VecDeque<String>,
    bytes: usize,
    partial: bool,
    pub top: usize,
    pub horizontal: u16,
    pub follow: bool,
    pub query: String,
    pub gap: bool,
}
impl Buffer {
    pub fn following() -> Self {
        Self {
            follow: true,
            ..Self::default()
        }
    }
    pub fn append(&mut self, text: &str) {
        for line in text.split_inclusive('\n') {
            let partial = !line.ends_with('\n');
            let mut line = crate::safe_text(line).trim_end_matches('\n').to_string();
            if self.partial
                && let Some(previous) = self.lines.pop_back()
            {
                self.bytes -= previous.len() + 1;
                line = previous + &line;
            }
            self.partial = partial;
            if line.len() > LIMIT / 2 {
                let mut start = line.len() - LIMIT / 2;
                while !line.is_char_boundary(start) {
                    start += 1;
                }
                line = line[start..].into();
                self.gap = true;
            }
            self.bytes += line.len() + 1;
            self.lines.push_back(line);
        }
        while self.bytes > LIMIT {
            let line = self.lines.pop_front().unwrap();
            self.bytes -= line.len() + 1;
            self.top = self.top.saturating_sub(1);
            self.gap = true;
        }
    }
    pub fn replace(&mut self, text: &str) {
        let top = self.top;
        let horizontal = self.horizontal;
        let query = self.query.clone();
        let follow = self.follow;
        *self = Self::default();
        self.append(text);
        self.top = top.min(self.lines.len().saturating_sub(1));
        self.horizontal = horizontal;
        self.query = query;
        self.follow = follow;
    }
    pub fn scroll(&mut self, delta: isize) {
        self.follow = false;
        self.top = self
            .top
            .saturating_add_signed(delta)
            .min(self.lines.len().saturating_sub(1));
    }
    pub fn search_next(&mut self) {
        if self.query.is_empty() || self.lines.is_empty() {
            return;
        }
        let needle = self.query.to_lowercase();
        for offset in 1..=self.lines.len() {
            let pos = (self.top + offset) % self.lines.len();
            if self.lines[pos].to_lowercase().contains(&needle) {
                self.top = pos;
                self.follow = false;
                break;
            }
        }
    }
    pub fn visible(&mut self, height: usize) -> String {
        if self.follow {
            self.top = self.lines.len().saturating_sub(height.max(1));
        }
        self.lines
            .iter()
            .skip(self.top)
            .take(height)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_pages_preserve_partial_lines() {
        let mut b = Buffer::default();
        b.append("first\npar");
        b.append("tial\nlast");
        assert_eq!(b.visible(10), "first\npartial\nlast");
    }
    #[test]
    fn paused_scrolling_search_and_eviction_are_bounded() {
        let mut b = Buffer::following();
        b.append("one\ntwo\nneedle\nfour\n");
        assert_eq!(b.visible(2), "needle\nfour");
        b.scroll(-2);
        b.append("five\n");
        assert_eq!(b.visible(2), "one\ntwo");
        b.query = "needle".into();
        b.search_next();
        assert_eq!(b.visible(1), "needle");
        for _ in 0..1000 {
            b.append(&"é".repeat(100));
        }
        assert!(b.bytes <= LIMIT && b.gap);
        b.visible(10);
    }
}
