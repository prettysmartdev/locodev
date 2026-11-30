use super::chrome;
use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::Line,
    widgets::{Clear, Paragraph, Wrap},
};

pub const ACTIONS: &[(&str, &str, &str)] = &[
    (
        "inspect",
        "Inspect files",
        "See what changed in a repository",
    ),
    ("prepare", "New change", "Choose a branch and files"),
    ("show", "Review change", "Check files and progress"),
    (
        "edit",
        "Edit change",
        "Update files, commits and PR details",
    ),
    ("commit", "Commit", "Review and commit selected files"),
    ("push", "Push", "Review and upload commits"),
    ("pr", "Create PRs", "Review and open draft pull requests"),
    ("links", "Update links", "Refresh links between related PRs"),
];

pub fn navigate(index: usize, key: KeyCode, columns: usize) -> usize {
    let columns = columns.max(1);
    match key {
        KeyCode::Left if !index.is_multiple_of(columns) => index - 1,
        KeyCode::Right if index % columns + 1 < columns && index + 1 < ACTIONS.len() => index + 1,
        KeyCode::Up if index >= columns => index - columns,
        KeyCode::Down if index + columns < ACTIONS.len() => index + columns,
        KeyCode::Home => 0,
        KeyCode::End => ACTIONS.len() - 1,
        _ => index,
    }
}

fn modal_area(area: Rect) -> Rect {
    // Leave the underlying TUI visible, even on compact terminals.
    chrome::centered(
        area,
        area.width.saturating_sub(4).min(100),
        area.height.saturating_sub(2).min(28),
    )
}

pub fn draw(frame: &mut Frame, selected: usize) -> usize {
    let area = modal_area(frame.area());
    let block = chrome::block("Git operations".into(), true);
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let columns = if inner.width >= 64 { 2 } else { 1 };
    let parts = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).split(inner);
    let grid = parts[0];
    let card_height = 5.min(grid.height);
    let visible_rows = (grid.height / 6).max(1) as usize;
    let selected_row = selected / columns;
    let first_row = selected_row.saturating_sub(visible_rows - 1);
    for row in first_row..(first_row + visible_rows).min(ACTIONS.len().div_ceil(columns)) {
        let row_area = Rect::new(
            grid.x,
            grid.y + ((row - first_row) * 6) as u16,
            grid.width,
            card_height,
        );
        let cards = Layout::horizontal(vec![Constraint::Fill(1); columns])
            .spacing(1)
            .split(row_area);
        for (col, &card) in cards.iter().enumerate() {
            let index = row * columns + col;
            let Some((_, title, subtitle)) = ACTIONS.get(index) else {
                continue;
            };
            let active = index == selected;
            let title = if active {
                format!("› {title}")
            } else {
                (*title).into()
            };
            let lines = vec![
                Line::styled(
                    title,
                    chrome::tint(chrome::ACCENT).add_modifier(if active {
                        Modifier::BOLD | Modifier::REVERSED
                    } else {
                        Modifier::BOLD
                    }),
                ),
                Line::styled(*subtitle, chrome::tint(chrome::MUTED)),
            ];
            frame.render_widget(
                Paragraph::new(lines)
                    .wrap(Wrap { trim: false })
                    .block(chrome::block(String::new(), active)),
                card,
            );
        }
    }
    frame.render_widget(
        Paragraph::new(format!(
            "↑↓←→ move · Enter · Esc  {}/{}",
            selected + 1,
            ACTIONS.len()
        ))
        .style(chrome::tint(chrome::MUTED)),
        parts[1],
    );
    columns
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn arrows_follow_grid_rows_and_columns_without_wrapping() {
        assert_eq!(navigate(0, KeyCode::Right, 2), 1);
        assert_eq!(navigate(1, KeyCode::Down, 2), 3);
        assert_eq!(navigate(3, KeyCode::Left, 2), 2);
        assert_eq!(navigate(2, KeyCode::Up, 2), 0);
        for (index, key) in [
            (0, KeyCode::Up),
            (0, KeyCode::Left),
            (1, KeyCode::Right),
            (7, KeyCode::Down),
        ] {
            assert_eq!(navigate(index, key, 2), index);
        }
        for index in 0..ACTIONS.len() {
            assert_eq!(navigate(index, KeyCode::Left, 1), index);
            assert_eq!(navigate(index, KeyCode::Right, 1), index);
            assert_eq!(navigate(index, KeyCode::Down, 1), (index + 1).min(7));
            assert_eq!(navigate(index, KeyCode::Up, 1), index.saturating_sub(1));
        }
    }

    #[test]
    fn modal_preserves_background_and_shows_all_cards_on_large_terminals() {
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget(Paragraph::new("Repository tabs"), frame.area());
                assert_eq!(draw(frame, 0), 2);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let text = buffer
            .content
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        assert!(text.contains("Repository tabs"));
        for (_, title, subtitle) in ACTIONS {
            assert!(text.contains(title), "missing title: {title}");
            assert!(text.contains(subtitle), "missing subtitle: {subtitle}");
        }
        let area = modal_area(buffer.area);
        assert!(area.width < buffer.area.width && area.height < buffer.area.height);
        assert_eq!(buffer[(area.x, area.y)].symbol(), "╭");
        assert_eq!(buffer[(area.right() - 1, area.bottom() - 1)].symbol(), "╯");
    }

    #[test]
    fn resizing_keeps_selected_card_visible_and_handles_tiny_terminals() {
        for (width, height) in [(80, 24), (40, 12), (40, 10), (20, 6), (1, 1)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            for (index, (_, title, _)) in ACTIONS.iter().enumerate() {
                terminal
                    .draw(|frame| {
                        assert_eq!(draw(frame, index), if width >= 80 { 2 } else { 1 });
                    })
                    .unwrap();
                if width >= 40 {
                    let text = terminal
                        .backend()
                        .buffer()
                        .content
                        .iter()
                        .map(|c| c.symbol())
                        .collect::<String>();
                    assert!(
                        text.contains(&format!("› {title}")),
                        "selection lost at {width}x{height}"
                    );
                }
            }
        }
    }
}
