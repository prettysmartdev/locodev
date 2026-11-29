use super::{Editor, Screen};
use lcd_app::GitGroup;
use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Text},
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Wrap},
};
const LABELS: [&str; 7] = [
    "Include repository",
    "Branch",
    "Remote",
    "Base branch",
    "Commit message",
    "PR title",
    "PR body",
];
pub fn draw(frame: &mut Frame, screen: &mut Screen, draft_status: &str) {
    let area = frame.area();
    frame.render_widget(Clear, area);
    let (title, items, index) = match screen {
        Screen::Loading => {
            frame.render_widget(
                Paragraph::new("Loading repository evidence…")
                    .block(Block::bordered().title("Git · Esc back")),
                area,
            );
            return;
        }
        Screen::Error(error) => {
            frame.render_widget(
                Paragraph::new(crate::safe_text(error))
                    .wrap(Wrap { trim: false })
                    .style(Style::default().fg(Color::Red))
                    .block(Block::bordered().title("Git needs attention · Esc back")),
                area,
            );
            return;
        }
        Screen::New(editor) => {
            draw_editor(
                frame,
                editor,
                "New change · shared branch name",
                "Enter: create draft and choose files · Esc: back",
            );
            return;
        }
        Screen::Repos { names, index } => (
            "Inspect · choose repository · Enter · Esc back".into(),
            names.clone(),
            *index,
        ),
        Screen::Inspect { repo, files, index } => (
            format!("Changes in {repo} · ↑/↓ scroll · Esc back"),
            files
                .iter()
                .map(|f| format!("{}   {}", f.note, f.path))
                .collect(),
            *index,
        ),
        Screen::Groups {
            action,
            groups,
            index,
        } => (
            format!("Choose change to {action} · ↑/↓ Enter · Esc back"),
            groups
                .iter()
                .map(|(_, g)| {
                    format!(
                        "{} · {} · {}",
                        g.branch,
                        g.phase,
                        g.repos
                            .iter()
                            .map(|r| r.repo.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })
                .collect(),
            *index,
        ),
        Screen::Review {
            group, action, top, ..
        } => {
            let title = if action == "show" {
                "Change overview · ↑/↓ PgUp/PgDn · Esc back".into()
            } else {
                format!("Review {action} · Enter: execute · Esc: cancel")
            };
            frame.render_widget(
                Paragraph::new(colored_summary(group))
                    .wrap(Wrap { trim: false })
                    .scroll((*top, 0))
                    .block(Block::bordered().title(title)),
                area,
            );
            return;
        }
        Screen::Edit(form) => {
            if let Some(editor) = &mut form.field {
                draw_editor(
                    frame,
                    editor,
                    LABELS[form.row],
                    "Arrow keys: move · Esc / Ctrl+S: back to form · edits saved automatically",
                );
                return;
            }
            let repo = &form.data.group.repos[form.repo];
            let mut items = vec![format!(
                "[{}] Include {}",
                if form.included[form.repo] { "x" } else { " " },
                repo.repo
            )];
            items.extend(
                [
                    &repo.branch,
                    &repo.remote,
                    &repo.base,
                    &repo.message,
                    &repo.title,
                    &repo.body,
                ]
                .iter()
                .enumerate()
                .map(|(i, v)| format!("{}: {}", LABELS[i + 1], v.replace('\n', " ↵ "))),
            );
            items.extend(form.data.files[form.repo].iter().map(|f| {
                format!(
                    "[{}] {} · {}",
                    if repo.files.contains(&f.path) {
                        "x"
                    } else if f.selectable {
                        " "
                    } else {
                        "−"
                    },
                    f.path,
                    f.note
                )
            }));
            (
                format!(
                    "{}{} · Tab: repo · ↑/↓ Enter: edit/toggle · Ctrl+S: review · Esc: back · draft {draft_status}",
                    form.notice, repo.repo
                ),
                items,
                form.row,
            )
        }
    };
    let items = if items.is_empty() {
        vec!["Nothing here yet. Choose New change from Git operations to begin.".into()]
    } else {
        items
    };
    let mut state = ListState::default().with_selected(Some(index.min(items.len() - 1)));
    frame.render_stateful_widget(
        List::new(
            items
                .into_iter()
                .map(|s| ListItem::new(crate::safe_text(&s))),
        )
        .highlight_symbol("› ")
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .block(Block::bordered().title(crate::safe_text(&title))),
        area,
        &mut state,
    );
}
fn draw_editor(frame: &mut Frame, editor: &mut Editor, title: &str, hint: &str) {
    let areas = Layout::vertical([Constraint::Min(1), Constraint::Length(2)]).split(frame.area());
    let block = Block::bordered().title(title);
    let inner = block.inner(areas[0]);
    // Reserve one cell so the cursor at end-of-line remains inside the editor.
    editor.width = inner.width.saturating_sub(1).max(2) as usize;
    let rows = editor.rows();
    let (row, col) = editor.position(&rows);
    let top = row.saturating_sub(inner.height.saturating_sub(1) as usize);
    let lines = rows
        .iter()
        .skip(top)
        .take(inner.height as usize)
        .map(|r| crate::safe_text(&editor.text[r.start..r.end]))
        .collect::<Vec<_>>()
        .join("\n");
    frame.render_widget(Paragraph::new(lines).block(block), areas[0]);
    frame.render_widget(Paragraph::new(hint).wrap(Wrap { trim: false }), areas[1]);
    if inner.width > 0 && inner.height > 0 {
        frame.set_cursor_position((
            inner.x + (col as u16).min(inner.width - 1),
            inner.y + (row - top) as u16,
        ));
    }
}
pub fn summary(group: &GitGroup) -> String {
    let mut text = format!(
        "CHANGE · {}\nStatus: {}\n{}\n",
        group.branch, group.phase, group.worker_error
    );
    for repo in &group.repos {
        text += &format!(
            "\nREPOSITORY {}\nBranch: {} → {}\nDestination: {} ({}) · base {}\nFiles:\n{}\nCommit message:\n{}\nPR title: {}\nPR body:\n{}\nProgress: {} · {}\n{}\n{}\n",
            repo.repo,
            repo.source_branch,
            repo.branch,
            repo.origin,
            repo.remote,
            repo.base,
            if repo.files.is_empty() {
                "  No new files selected".into()
            } else {
                repo.files
                    .iter()
                    .map(|f| format!("  • {f}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            },
            repo.message,
            repo.title,
            repo.body,
            if repo.commit.is_empty() {
                "Not committed"
            } else {
                "Committed"
            },
            if repo.pushed { "Pushed" } else { "Not pushed" },
            repo.pr,
            if repo.error.is_empty() {
                String::new()
            } else {
                format!("ERROR: {}", repo.error)
            }
        );
    }
    text
}

fn colored_summary(group: &GitGroup) -> Text<'static> {
    let colors = std::env::var_os("NO_COLOR").is_none();
    Text::from(
        crate::safe_text(&summary(group))
            .lines()
            .map(|line| {
                let color = if line.starts_with("CHANGE") || line.starts_with("REPOSITORY") {
                    Color::Cyan
                } else if line.starts_with("Status:") || line.starts_with("Progress:") {
                    Color::Yellow
                } else if line.starts_with("ERROR") {
                    Color::Red
                } else {
                    Color::Reset
                };
                Line::styled(
                    line.to_owned(),
                    if colors {
                        Style::default().fg(color)
                    } else {
                        Style::default()
                    },
                )
            })
            .collect::<Vec<_>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    #[test]
    fn editor_resizes_and_keeps_cursor_inside_visible_wrapped_text() {
        for (width, height) in [(80, 24), (24, 8), (1, 1)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut editor=Editor::new("A long commit message that wraps at words.\n\nA second paragraph with 界 and e\u{301}.".into());
            terminal
                .draw(|f| draw_editor(f, &mut editor, "Commit message", "Esc: back"))
                .unwrap();
            let rows = editor.rows();
            let (row, _) = editor.position(&rows);
            assert!(row < rows.len());
            assert_eq!(rows.last().unwrap().end, editor.text.len());
        }
    }
}
