use super::super::chrome;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    widgets::{Clear, Paragraph},
};

pub struct Dialog<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub scope: &'a str,
    pub actions: &'a str,
    pub size: (u16, u16),
}
impl Dialog<'_> {
    pub fn draw(&self, frame: &mut Frame) -> Rect {
        let viewport = frame.area();
        let area = chrome::centered(
            viewport,
            self.size.0.min(viewport.width.saturating_sub(4)),
            self.size.1.min(viewport.height.saturating_sub(2)),
        );
        let block = chrome::block(crate::safe_text(self.title), true);
        let inner = block.inner(area);
        frame.render_widget(Clear, area);
        frame.render_widget(block, area);
        let wrap = |text: &str| {
            let mut editor = super::Editor::new(crate::safe_text(text));
            editor.width = inner.width.max(2) as usize;
            editor
                .rows()
                .iter()
                .map(|r| editor.text[r.start..r.end].to_owned())
                .collect::<Vec<_>>()
        };
        let subtitle = wrap(self.subtitle);
        let scope = wrap(self.scope);
        let actions = wrap(self.actions);
        let compact = inner.height < 12;
        let parts = Layout::vertical([
            Constraint::Length(if compact { 1 } else { 2 }),
            Constraint::Length(scope.len().clamp(1, if compact { 2 } else { 4 }) as u16),
            Constraint::Min(1),
            Constraint::Length(actions.len().clamp(1, 4) as u16),
        ])
        .split(inner);
        frame.render_widget(
            Paragraph::new(subtitle.join("\n")).style(chrome::tint(chrome::MUTED)),
            parts[0],
        );
        frame.render_widget(
            Paragraph::new(scope.join("\n")).style(chrome::tint(chrome::ACCENT)),
            parts[1],
        );
        frame.render_widget(Paragraph::new(actions.join("\n")), parts[3]);
        parts[2]
    }
}
