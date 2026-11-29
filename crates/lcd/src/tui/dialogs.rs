use super::state::{Modal, State};
use ratatui::{
    Frame,
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph},
};

pub const GIT: &[(&str, &str)] = &[
    (
        "inspect",
        "Inspect changed files in a selected repository (read only)",
    ),
    (
        "prepare",
        "New change — choose a branch, repositories and files",
    ),
    (
        "show",
        "Review change — files, destinations and per-repository progress",
    ),
    (
        "edit",
        "Edit change — file checkboxes and commit / PR forms",
    ),
    ("commit", "Review and commit selected files"),
    (
        "push",
        "Review change, then push reviewed commits; partial successes are retained",
    ),
    (
        "pr",
        "Review change, then create draft PRs in dependency order",
    ),
    (
        "links",
        "Review change, then refresh sibling links in PR bodies",
    ),
];

pub fn urls(s: &State) -> Vec<(String, String, String)> {
    s.view
        .iter()
        .flat_map(|v| &v.repos)
        .flat_map(|r| {
            r.urls
                .iter()
                .map(move |(name, url)| (r.name.clone(), name.clone(), url.clone()))
        })
        .collect()
}
fn style(color: Color) -> Style {
    if std::env::var_os("NO_COLOR").is_some() {
        Style::default().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(color)
    }
}
pub fn draw(frame: &mut Frame, s: &mut State) {
    let area = frame.area();
    frame.render_widget(Clear, area);
    let (title, items, selected) = match &s.modal {
        Modal::GitMenu(index) => (
            "Git operations · ↑/↓ select · Enter choose · Esc close",
            GIT.iter()
                .map(|(_, help)| ListItem::new(*help))
                .collect::<Vec<_>>(),
            *index,
        ),
        Modal::Urls(index) => {
            let urls = urls(s);
            let items = if urls.is_empty() {
                vec![ListItem::new(
                    "No URLs available for the current profile variant.",
                )]
            } else {
                urls.iter()
                    .map(|(repo, name, url)| {
                        ListItem::new(crate::safe_text(&format!("{repo} · {name}  {url}")))
                    })
                    .collect()
            };
            (
                "Profile URLs · ↑/↓ select · Enter open browser · Esc close",
                items,
                *index,
            )
        }
        Modal::GitResult => {
            let title = "Git result · ↑/↓ scroll · E: edit change · Esc: operations";
            let text = s
                .git_output
                .visible(area.height.saturating_sub(2) as usize)
                .to_string();
            let lines = text
                .lines()
                .map(|line| {
                    let color = if line.starts_with("ERROR")
                        || line.starts_with("error =")
                        || line.starts_with("worker_error =")
                    {
                        Color::Red
                    } else if line.starts_with("[[")
                        || line.starts_with("SUCCESS")
                        || line.starts_with("GROUP")
                        || line.starts_with("CHANGE")
                        || line.starts_with("REPOSITORY")
                    {
                        Color::Cyan
                    } else if line.starts_with("revision")
                        || line.starts_with("branch")
                        || line.starts_with("files")
                        || line.starts_with("RUNNING")
                    {
                        Color::Yellow
                    } else {
                        Color::Reset
                    };
                    Line::styled(line.to_string(), style(color))
                })
                .collect::<Vec<_>>();
            frame.render_widget(
                Paragraph::new(lines)
                    .scroll((0, s.git_output.horizontal))
                    .block(Block::bordered().title(crate::safe_text(title))),
                area,
            );
            return;
        }
        _ => return,
    };
    let mut state =
        ListState::default().with_selected(Some(selected.min(items.len().saturating_sub(1))));
    frame.render_stateful_widget(
        List::new(items)
            .highlight_style(style(Color::Cyan).add_modifier(Modifier::REVERSED))
            .block(Block::bordered().title(title)),
        area,
        &mut state,
    );
}
