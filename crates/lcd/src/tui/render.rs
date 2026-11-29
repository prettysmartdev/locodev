use super::{
    chrome, palette,
    state::{Confirmation, Modal, State},
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph},
};

pub fn draw(frame: &mut Frame, s: &mut State) {
    let area = frame.area();
    let areas = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(if area.width < 90 && area.height >= 18 {
            6
        } else {
            3
        }),
    ])
    .spacing(if area.height >= 18 { 1 } else { 0 })
    .split(area);
    chrome::tabs(frame, s, areas[0]);
    s.pane_areas = [Rect::default(); 3];
    if area.height >= 26 && area.width >= 80 {
        let panels = Layout::vertical([
            Constraint::Length(6),
            Constraint::Percentage(if s.output_large { 25 } else { 75 }),
            Constraint::Percentage(if s.output_large { 75 } else { 25 }),
        ])
        .spacing(1)
        .split(areas[1]);
        for (pane, rect) in panels.iter().enumerate() {
            pane_view(frame, s, pane, *rect);
        }
    } else {
        pane_view(frame, s, s.pane, areas[1]);
    }
    frame.render_widget(
        Paragraph::new(
            "Ctrl+P palette · Ctrl+A/D tabs · Ctrl+S resize · Ctrl+G git · Ctrl+U start · Ctrl+O URLs · Ctrl+C shutdown · Ctrl+Q detach",
        )
        .style(chrome::tint(chrome::MUTED)),
        areas[2],
    );
    chrome::footer(frame, s, areas[3]);
    match &s.modal {
        Modal::None => {}
        Modal::GitMenu(_) | Modal::Urls(_) | Modal::GitResult => super::dialogs::draw(frame, s),
        Modal::Palette { index, query } => {
            let rect = chrome::centered(area, 64, 18);
            frame.render_widget(Clear, rect);
            let block = chrome::block("Commands · Esc close".into(), true);
            let inner = block.inner(rect);
            frame.render_widget(block, rect);
            let parts = Layout::vertical([
                Constraint::Length(2),
                Constraint::Min(1),
                Constraint::Length(1),
            ])
            .split(inner);
            frame.render_widget(
                Paragraph::new(format!("› {query}▏")).style(chrome::tint(chrome::ACCENT)),
                parts[0],
            );
            let names = palette::matches(query);
            let items: Vec<_> = names
                .iter()
                .map(|name| {
                    let why = if s.busy() && !matches!(*name, "down" | "cancel") {
                        " · busy"
                    } else if *name == "apply" && s.preview.is_none() {
                        " · preview first"
                    } else {
                        ""
                    };
                    ListItem::new(format!(" {name}{why}"))
                })
                .collect();
            if items.is_empty() {
                frame.render_widget(Paragraph::new("No matching commands"), parts[1]);
            }
            let mut state = ListState::default().with_selected(Some(*index));
            frame.render_stateful_widget(
                List::new(items).highlight_symbol("› ").highlight_style(
                    chrome::tint(chrome::ACCENT).add_modifier(ratatui::style::Modifier::REVERSED),
                ),
                parts[1],
                &mut state,
            );
            frame.render_widget(
                Paragraph::new("Type to search · ↑/↓ select · Enter run")
                    .style(chrome::tint(chrome::MUTED)),
                parts[2],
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
            let area = chrome::centered(area, 72, 8);
            frame.render_widget(Clear, area);
            let field = match action.as_str() {
                "git" if fields.is_empty() => {
                    "action: inspect/prepare/show/edit/save/commit/push/pr/links"
                }
                "git" if fields.len() == 1 && fields[0] == "inspect" => "repository name",
                "git" if fields.len() == 1 => "group ID",
                "git" if fields[0] == "prepare" => "shared branch name (creates a draft plan only)",
                "git" => "reviewed revision number (shown by show/save; review follows)",
                "open" if fields.is_empty() => "repository",
                "open" => "URL name",
                "logs" => "repository (empty = supervisor)",
                "variant" => "profile variant",
                "search" => "search retained content",
                _ => "value",
            };
            let choices = if action == "git" {
                super::dialogs::GIT
                    .iter()
                    .find(|(name, _)| fields.first().is_some_and(|f| f == name))
                    .map_or(String::new(), |(name, help)| format!("Git {name}\n{help}"))
            } else if action == "variant" {
                s.view.as_ref().map_or(String::new(), |v| {
                    format!("Available: {}", v.variants.join(", "))
                })
            } else {
                String::new()
            };
            frame.render_widget(
                Paragraph::new(format!(
                    "{field}: {text}\n{choices}\nEnter accepts · Esc cancels · Ctrl+Q confirms detach"
                ))
                .block(Block::bordered().title(action.as_str())),
                area,
            );
        }
    }
    if let Some(confirmation) = s.confirmation {
        let (title, message) = match confirmation {
            Confirmation::Up => (
                "Confirm start",
                "Start services for the current profile variant?\n\nEnter to start · Esc to cancel",
            ),
            Confirmation::Shutdown | Confirmation::Down => (
                "Confirm shutdown",
                "Stop services and cancel work?\n\nEnter: stop and stay\nCtrl+C: stop and exit · Esc: cancel",
            ),
            Confirmation::Detach => (
                "Confirm detach",
                "Detach and leave services running?\n\nCtrl+Q again to confirm · Esc to cancel",
            ),
        };
        let rect = chrome::centered(area, 60, 7);
        frame.render_widget(Clear, rect);
        frame.render_widget(
            Paragraph::new(message)
                .wrap(ratatui::widgets::Wrap { trim: false })
                .block(chrome::block(title.into(), true))
                .style(chrome::tint(chrome::YELLOW)),
            rect,
        );
    }
}
fn pane_view(frame: &mut Frame, s: &mut State, pane: usize, rect: Rect) {
    s.pane_areas[pane] = rect;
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
    let title = format!("{label} · {}", b.hint());
    let block = chrome::block(title, s.pane == pane);
    let inner = block.inner(rect);
    b.resize(inner.height, inner.width);
    let text = b.visible(inner.height as usize);
    frame.render_widget(block, rect);
    frame.render_widget(Paragraph::new(text).scroll((0, b.horizontal)), inner);
}
#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    #[test]
    fn expanded_output_gets_more_space_and_dialogs_fit() {
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        let mut state = State::default();
        terminal.draw(|f| draw(f, &mut state)).unwrap();
        assert!(state.pane_areas[1].height > state.pane_areas[2].height);
        state.output_large = true;
        terminal.draw(|f| draw(f, &mut state)).unwrap();
        assert!(state.pane_areas[2].height > state.pane_areas[1].height);
        for modal in [Modal::GitMenu(7), Modal::Urls(0), Modal::GitResult] {
            state.modal = modal;
            terminal.draw(|f| draw(f, &mut state)).unwrap();
        }
    }
    #[test]
    fn resize_small_and_palette_keep_controls_and_views_accessible() {
        for (w, h) in [(160, 40), (40, 12), (20, 6), (1, 1)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            let mut state = State::default();
            state.logs.append("log entry\n");
            terminal.draw(|f| draw(f, &mut state)).unwrap();
            state.modal = Modal::Palette {
                index: 0,
                query: "variant".into(),
            };
            terminal.draw(|f| draw(f, &mut state)).unwrap();
            if w >= 40 {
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
