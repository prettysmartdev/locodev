use super::{
    palette_names,
    state::{Modal, State},
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Tabs},
};

pub fn draw(frame: &mut Frame, s: &mut State) {
    let area = frame.area();
    let areas = Layout::vertical([
        Constraint::Length(if area.height < 16 { 2 } else { 4 }),
        Constraint::Min(1),
        Constraint::Length(2),
    ])
    .split(area);
    let summary = s
        .view
        .as_ref()
        .map_or("Loading environment …".into(), |v| v.summary());
    let header = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).split(areas[0]);
    frame.render_widget(Paragraph::new(crate::safe_text(&summary)), header[0]);
    if let Some(view) = &s.view {
        let index = view
            .repos
            .iter()
            .position(|r| r.name == s.selected)
            .unwrap_or(0);
        frame.render_widget(
            Tabs::new(
                view.repos
                    .iter()
                    .map(|r| crate::safe_text(&r.name))
                    .collect::<Vec<_>>(),
            )
            .select(index)
            .highlight_style(Style::default().add_modifier(ratatui::style::Modifier::REVERSED)),
            header[1],
        );
    }
    if area.height >= 22 && area.width >= 80 {
        let panels = Layout::vertical([
            Constraint::Length(7),
            Constraint::Min(3),
            Constraint::Length(6),
        ])
        .split(areas[1]);
        for (pane, rect) in panels.iter().enumerate() {
            pane_view(frame, s, pane, *rect);
        }
    } else {
        pane_view(frame, s, s.pane, areas[1]);
    }
    frame.render_widget(Paragraph::new("Ctrl+H palette · Ctrl+Q detach · Ctrl+D cancel/down\nTab repo · F6 pane · PgUp/Dn scroll · / search · n next · f follow"),areas[2]);
    match &s.modal {
        Modal::None => {}
        Modal::Palette(index) => {
            let rect = area;
            frame.render_widget(Clear, rect);
            let names = palette_names();
            let items: Vec<_> = names
                .iter()
                .map(|name| {
                    let why = if s.busy() && *name != "down" {
                        " · busy: down remains available"
                    } else if *name == "apply" && s.preview.is_none() {
                        " · preview first"
                    } else {
                        ""
                    };
                    ListItem::new(format!("{name}{why}"))
                })
                .collect();
            let mut state = ListState::default().with_selected(Some(*index));
            frame.render_stateful_widget(
                List::new(items)
                    .highlight_style(if std::env::var_os("NO_COLOR").is_none() {
                        Style::default().fg(Color::Cyan)
                    } else {
                        Style::default().add_modifier(ratatui::style::Modifier::REVERSED)
                    })
                    .block(
                        Block::bordered().title("Commands · ↑/↓ Enter · Esc close · Ctrl+Q detach"),
                    ),
                rect,
                &mut state,
            );
        }
        Modal::GitEditor {
            group,
            text,
            cursor,
        } => {
            frame.render_widget(Clear, area);
            let line = text[..*cursor].bytes().filter(|b| *b == b'\n').count();
            let top = line.saturating_sub(area.height.saturating_sub(5) as usize);
            let mut visible = text.clone();
            visible.insert(*cursor, '▏');
            frame.render_widget(
                Paragraph::new(crate::safe_text(&visible))
                    .scroll((top as u16, 0))
                    .block(Block::bordered().title(format!(
                        "Git {group}: Ctrl+S review · Esc close · draft {}",
                        s.draft_status
                    ))),
                area,
            );
        }
        Modal::Input {
            action,
            fields,
            text,
        } => {
            frame.render_widget(Clear, area);
            let field = match action.as_str() {
                "git" if fields.is_empty() => {
                    "action: inspect/prepare/show/edit/save/commit/push/pr/links"
                }
                "git" if fields.len() == 1 => "group ID (repo for inspect)",
                "git" => "input: branch for prepare, revision for effects, empty for show",
                "open" if fields.is_empty() => "repository",
                "open" => "URL name",
                "logs" => "repository (empty = supervisor)",
                "variant" => "profile variant",
                "search" => "search retained content",
                _ => "value",
            };
            let choices = if action == "variant" {
                s.view.as_ref().map_or(String::new(), |v| {
                    format!("Available: {}", v.variants.join(", "))
                })
            } else {
                String::new()
            };
            frame.render_widget(
                Paragraph::new(format!(
                    "{field}: {text}\n{choices}\nEnter accepts · Esc cancels · Ctrl+Q detaches"
                ))
                .block(Block::bordered().title(action.as_str())),
                area,
            );
        }
    }
}
fn pane_view(frame: &mut Frame, s: &mut State, pane: usize, rect: Rect) {
    let label = match pane {
        0 => format!("Repository {}", s.selected),
        1 => format!(
            "Live logs · {}",
            s.log_repo.as_deref().unwrap_or("supervisor")
        ),
        _ => format!("Operation output · {} active", s.active.len()),
    };
    let b = match pane {
        0 => &mut s.details,
        1 => &mut s.logs,
        _ => &mut s.output,
    };
    let text = b.visible(rect.height.saturating_sub(2) as usize);
    let title = format!(
        "{}{} · {}",
        if s.pane == pane { "> " } else { "" },
        label,
        b.hint()
    );
    frame.render_widget(
        Paragraph::new(text)
            .scroll((0, b.horizontal))
            .block(Block::default().borders(Borders::ALL).title(title)),
        rect,
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    #[test]
    fn resize_small_and_palette_keep_controls_and_views_accessible() {
        for (w, h) in [(160, 40), (40, 12), (20, 6), (1, 1)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            let mut state = State::default();
            state.logs.append("log entry\n");
            terminal.draw(|f| draw(f, &mut state)).unwrap();
            state.modal = Modal::Palette(palette_names().len() - 1);
            terminal.draw(|f| draw(f, &mut state)).unwrap();
            if w >= 20 {
                let text = terminal
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .map(|c| c.symbol())
                    .collect::<String>();
                assert!(text.contains("variant"));
            }
        }
    }
}
