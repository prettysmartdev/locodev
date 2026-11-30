use super::buffer::Buffer;
use lcd_app::{Command, Preview, View};
use std::collections::BTreeMap;

#[derive(Default)]
pub enum Modal {
    #[default]
    None,
    Palette {
        index: usize,
        query: String,
    },
    GitMenu(usize),
    GitResult,
    Urls(usize),
    Git(Box<super::git_ui::Screen>),
    Input {
        action: String,
        fields: Vec<String>,
        text: String,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirmation {
    Up,
    Down,
    Shutdown,
    Detach,
}
pub struct State {
    pub confirmation: Option<Confirmation>,
    pub output_large: bool,
    pub pane_areas: [ratatui::layout::Rect; 3],
    pub git_output: Buffer,
    pub git_result_text: String,
    pub git_epoch: u64,
    pub git_scope: String,
    pub git_action: String,
    pub git_phase: String,
    pub git_editable: bool,
    pub git_error: bool,
    pub git_poll_error: String,
    pub git_menu_columns: usize,
    pub git_selected: Option<String>,
    pub draft_status: String,
    pub view: Option<View>,
    pub selected: String,
    pub pane: usize,
    pub details: Buffer,
    pub logs: Buffer,
    pub output: Buffer,
    pub modal: Modal,
    pub active: BTreeMap<u64, String>,
    pub revision: u64,
    pub next: u64,
    pub preview: Option<Preview>,
    pub log_repo: Option<String>,
    pub log_cursor: Option<u64>,
    pub stream: String,
    pub event_cursor: i64,
}
impl Default for State {
    fn default() -> Self {
        Self {
            confirmation: None,
            output_large: false,
            pane_areas: [ratatui::layout::Rect::default(); 3],
            git_output: Buffer::default(),
            git_result_text: String::new(),
            git_epoch: 0,
            git_scope: String::new(),
            git_action: String::new(),
            git_phase: String::new(),
            git_editable: true,
            git_error: false,
            git_poll_error: String::new(),
            git_menu_columns: 2,
            git_selected: None,
            draft_status: "saved".into(),
            view: None,
            selected: String::new(),
            pane: 1,
            details: Buffer::default(),
            logs: Buffer::following(),
            output: Buffer::following(),
            modal: Modal::None,
            active: BTreeMap::new(),
            revision: 0,
            next: 0,
            preview: None,
            log_repo: None,
            log_cursor: None,
            stream: String::new(),
            event_cursor: 0,
        }
    }
}
impl State {
    pub fn buffer(&mut self) -> &mut Buffer {
        match self.pane {
            0 => &mut self.details,
            1 => &mut self.logs,
            _ => &mut self.output,
        }
    }
    pub fn accept_view(&mut self, view: View) {
        if self
            .view
            .as_ref()
            .is_some_and(|v| v.generation != view.generation || v.environment != view.environment)
        {
            self.preview = None;
            self.revision += 1;
        }
        if !view.repos.iter().any(|r| r.name == self.selected) {
            self.selected = view.repos.first().map_or(String::new(), |r| r.name.clone());
        }
        if let Some(repo) = view.repos.iter().find(|r| r.name == self.selected) {
            self.details.replace(&format!(
                "{}\n{}\n{}",
                repo.title(),
                repo.details(),
                view.notice
            ));
        }
        self.view = Some(view);
    }
    pub fn select_repo(&mut self, delta: isize) {
        self.revision += 1;
        if let Some(v) = &self.view {
            if v.repos.is_empty() {
                return;
            }
            let index = v
                .repos
                .iter()
                .position(|r| r.name == self.selected)
                .unwrap_or(0);
            self.selected = v.repos
                [(index as isize + delta).rem_euclid(v.repos.len() as isize) as usize]
                .name
                .clone();
            self.log_repo = Some(self.selected.clone());
            self.details.top = 0;
            let v = v.clone();
            self.accept_view(v);
        }
    }
    pub fn begin(&mut self, command: &Command) -> u64 {
        self.next += 1;
        self.revision += 1;
        self.preview = None;
        self.active.insert(self.next, command.name().into());
        self.next
    }
    pub fn finish(&mut self, id: u64, revision: u64, preview: Option<Preview>) {
        self.active.remove(&id);
        if revision == self.revision {
            self.preview = preview;
        }
    }
    pub fn busy(&self) -> bool {
        !self.active.is_empty()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_down_does_not_clear_up_or_install_stale_preview() {
        let mut s = State::default();
        let up = s.begin(&Command::Up);
        let old = s.revision;
        let down = s.begin(&Command::Down);
        s.finish(down, s.revision, None);
        assert!(s.busy());
        s.finish(
            up,
            old,
            Some(Preview {
                token: "old".into(),
                variant: "dev".into(),
                text: "old".into(),
            }),
        );
        assert!(!s.busy());
        assert!(s.preview.is_none());
    }
}
