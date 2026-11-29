use super::state::State;
use lcd_app::{RepoState, RepoView};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Padding, Paragraph},
};
pub const ACCENT: Color = Color::Rgb(137, 180, 250);
pub const MUTED: Color = Color::Rgb(127, 137, 160);
pub const GREEN: Color = Color::Rgb(166, 227, 161);
pub const YELLOW: Color = Color::Rgb(249, 226, 175);
pub const RED: Color = Color::Rgb(243, 139, 168);
pub fn tint(color: Color) -> Style {
    if std::env::var_os("NO_COLOR").is_some() {
        Style::default()
    } else {
        Style::default().fg(color)
    }
}
pub fn block(title: String, active: bool) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .title(format!(" {title} "))
        .border_style(tint(if active { ACCENT } else { MUTED }))
        .padding(Padding::horizontal(1))
}
fn repo_status(repo: &RepoView) -> (String, Color) {
    if repo.variant.is_none() && repo.artifact.is_none() {
        return if repo.present {
            ("present".into(), GREEN)
        } else {
            ("missing".into(), RED)
        };
    }
    let color = match repo.progress.state {
        RepoState::Running | RepoState::Built => GREEN,
        RepoState::Degraded => RED,
        _ => YELLOW,
    };
    let label = if repo.progress.state == RepoState::Building {
        format!("building {}/{}", repo.progress.build_step, repo.builds)
    } else {
        format!("{:?}", repo.progress.state).to_lowercase()
    };
    (label, color)
}
pub fn tabs(frame: &mut Frame, s: &State, area: Rect) {
    let Some(v) = &s.view else {
        return;
    };
    if v.repos.is_empty() {
        return;
    }
    let count = (area.width as usize / 24).max(1).min(v.repos.len());
    let selected = v
        .repos
        .iter()
        .position(|r| r.name == s.selected)
        .unwrap_or(0);
    let start = selected.saturating_sub(count - 1);
    let slots = Layout::horizontal(vec![Constraint::Ratio(1, count as u32); count])
        .spacing(1)
        .split(area);
    for (repo, rect) in v.repos.iter().skip(start).zip(slots.iter()) {
        let (status, color) = repo_status(repo);
        let active = repo.name == s.selected;
        let title = format!(
            "{}{}",
            if active { "▸ " } else { "" },
            crate::safe_text(&repo.name)
        );
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("● ", tint(color)),
                Span::raw(status),
            ]))
            .block(block(title, active))
            .style(if active {
                tint(ACCENT).add_modifier(Modifier::BOLD)
            } else {
                tint(MUTED)
            }),
            *rect,
        );
    }
}
pub fn footer(frame: &mut Frame, s: &State, area: Rect) {
    let Some(v) = &s.view else {
        frame.render_widget(
            Paragraph::new("● Connecting to environment …")
                .block(block("Environment".into(), false)),
            area,
        );
        return;
    };
    let phase = v
        .live
        .as_ref()
        .map_or("unknown · supervisor unavailable".into(), |l| {
            format!("{} · #{}", l.phase, l.operation)
        });
    let pills = [
        (
            "Environment",
            format!("{} · {}", v.environment, v.generation),
            if v.live.is_some() { GREEN } else { YELLOW },
        ),
        (
            "Variant",
            format!(
                "{}{}{}",
                v.variant,
                if v.drift { " · drift" } else { "" },
                v.proposed_variant
                    .as_ref()
                    .map_or(String::new(), |p| format!(" → {p}"))
            ),
            if v.drift { YELLOW } else { GREEN },
        ),
        (
            "Runtime",
            phase.clone(),
            if phase.contains("fail") || phase.contains("degraded") {
                RED
            } else if s.busy() || v.live.is_none() {
                YELLOW
            } else {
                GREEN
            },
        ),
        (
            "Notice",
            if v.notice.is_empty() {
                "No notices".into()
            } else {
                v.notice.clone()
            },
            if v.notice.is_empty() { GREEN } else { YELLOW },
        ),
    ];
    let columns = if area.width < 90 && area.height >= 6 {
        2
    } else {
        4
    };
    let rows = Layout::vertical(vec![Constraint::Length(3); 4 / columns]).split(area);
    for (row, chunk) in pills.chunks(columns).enumerate() {
        let slots = Layout::horizontal(vec![Constraint::Ratio(1, columns as u32); columns])
            .spacing(1)
            .split(rows[row]);
        for ((title, value, color), rect) in chunk.iter().zip(slots.iter()) {
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("● ", tint(*color)),
                    Span::raw(crate::safe_text(value)),
                ]))
                .block(block((*title).into(), false)),
                *rect,
            );
        }
    }
}
pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lcd_app::View;
    use lcd_engine::view::RepoProgress;
    use ratatui::{Terminal, backend::TestBackend};
    #[test]
    fn live_tabs_status_footer_and_selected_overflow() {
        let mut s = State::default();
        s.accept_view(View {
            environment: "local".into(),
            generation: "abc123".into(),
            variant: "dev".into(),
            proposed_variant: None,
            variants: vec!["dev".into()],
            live: None,
            drift: false,
            notice: String::new(),
            repos: ["api", "web", "worker", "source"]
                .into_iter()
                .map(|name| RepoView {
                    name: name.into(),
                    artifact: None,
                    variant: Some("dev".into()),
                    path: format!("/workspace/{name}").into(),
                    present: true,
                    progress: RepoProgress {
                        state: RepoState::Running,
                        build_step: 0,
                    },
                    builds: 0,
                    urls: Default::default(),
                    evidence: vec![],
                })
                .collect(),
        });
        s.logs.append("\x1b[32mReady on localhost:3000\x1b[0m\n");
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
        terminal
            .draw(|f| super::super::render::draw(f, &mut s))
            .unwrap();
        let grid = terminal.backend().buffer();
        let text = grid.content.iter().map(|c| c.symbol()).collect::<String>();
        assert!(text.contains("running"));
        assert!(text.contains("Environment"));
        assert!(text.contains("Runtime"));
        assert!(text.contains("╭"));
        assert!(text.contains("Ready on localhost:3000"));
        let v = s.view.as_mut().unwrap();
        v.repos[0].progress.state = RepoState::Degraded;
        assert_eq!(repo_status(&v.repos[0]), ("degraded".into(), RED));
        s.select_repo(-1);
        let mut small = Terminal::new(TestBackend::new(32, 18)).unwrap();
        small
            .draw(|f| super::super::render::draw(f, &mut s))
            .unwrap();
        assert!(
            small
                .backend()
                .buffer()
                .content
                .iter()
                .map(|c| c.symbol())
                .collect::<String>()
                .contains("source")
        );
    }
}
