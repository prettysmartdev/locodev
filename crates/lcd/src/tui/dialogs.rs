use super::state::{Modal, State};
use ratatui::{
    Frame,
    style::{Color, Modifier, Style},
    widgets::{Block, Clear, List, ListItem, ListState},
};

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
