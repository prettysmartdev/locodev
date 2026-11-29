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
        "Prepare a new group and shared branch plan; does not commit",
    ),
    (
        "show",
        "Review group revision, files, destinations and per-repo outcomes",
    ),
    (
        "edit",
        "Edit files, branches, commit messages and PR text; Ctrl+S validates and reviews",
    ),
    (
        "commit",
        "Review group, then commit selected files at the supplied revision",
    ),
    (
        "push",
        "Review group, then push reviewed commits; partial successes are retained",
    ),
    (
        "pr",
        "Review group, then create draft PRs in dependency order",
    ),
    (
        "links",
        "Review group, then refresh sibling links in PR bodies",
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
                .map(|(name, help)| ListItem::new(format!("{name:10} {help}")))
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
            let title = if let Some(lcd_app::Command::Git {
                action,
                group,
                input,
            }) = &s.git_pending
            {
                format!(
                    "Review {action} · {group} · revision {input} · Enter executes · Esc cancels"
                )
            } else {
                "Git result · ↑/↓ PgUp/PgDn scroll · Esc operations".into()
            };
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
                    .block(Block::bordered().title(crate::safe_text(&title))),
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

pub fn overview(text: &str) -> String {
    let Ok(doc) = text.parse::<toml::Value>() else {
        return text.into();
    };
    let Some(repos) = doc.get("repos").and_then(toml::Value::as_array) else {
        return text.into();
    };
    let value = |v: &toml::Value, key: &str| -> String {
        v.get(key)
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
            .unwrap_or_default()
    };
    let mut summary = format!(
        "GROUP OVERVIEW\nRevision: {}   Phase: {}   Branch: {}\n\n",
        value(&doc, "revision"),
        value(&doc, "phase"),
        value(&doc, "branch")
    );
    for repo in repos {
        summary += &format!(
            "REPOSITORY {}\n  Destination: {} / {} → {} (base {})\n  Files: {}\n  Commit message: {}\n  PR title: {}\n  Outcome: commit {} · pushed {} · PR {} · linked {}\n",
            value(repo, "repo"),
            value(repo, "remote"),
            value(repo, "origin"),
            value(repo, "branch"),
            value(repo, "base"),
            value(repo, "files"),
            value(repo, "message"),
            value(repo, "title"),
            value(repo, "commit"),
            value(repo, "pushed"),
            value(repo, "pr"),
            value(repo, "linked")
        );
        let error = value(repo, "error");
        if !error.is_empty() {
            summary += &format!("ERROR: {error}\n");
        }
        summary += "\n";
    }
    summary + "DETAILS · complete group document\n" + text
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn group_summary_retains_review_evidence_and_errors() {
        let document = "revision = 4\nphase = 'reviewed'\nbranch = 'feature'\n[[repos]]\nrepo = 'api'\nfiles = ['main.rs']\nerror = 'push rejected'\n";
        let text = overview(document);
        assert!(text.contains("Revision: 4"));
        assert!(text.contains("REPOSITORY api"));
        assert!(text.contains("ERROR: push rejected"));
        assert!(text.ends_with(document));
        assert_eq!(overview("not a group"), "not a group");
    }
}
