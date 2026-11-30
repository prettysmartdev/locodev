//! Typed read models for interactive Git authoring; frontends never read SQLite or run Git.
use super::*;
#[derive(Clone, Debug)]
pub struct GitFile {
    pub path: String,
    pub note: String,
    pub selectable: bool,
}
#[derive(Clone, Debug)]
pub struct GitEdit {
    pub id: String,
    pub group: Group,
    pub files: Vec<Vec<GitFile>>,
    pub included: Vec<bool>,
}
impl Application {
    /// Repositories available to Git in the selected profile, before live status arrives.
    pub fn git_repositories(&self) -> Result<Vec<String>> {
        let engine = self.context.engine();
        Ok(lcd_plan::plan(&engine.profile, &engine.variant)?
            .into_iter()
            .map(|step| step.repo)
            .collect())
    }

    pub fn git_groups(&self) -> Result<Vec<(String, Group)>> {
        Ok(self.git_db()?.git_groups(&self.context.engine().key)?)
    }
    pub fn git_group(&self, id: &str) -> Result<Group> {
        self.group(id)
    }
    pub fn new_git_group(&self, branch: String) -> Command {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        Command::Git {
            action: "prepare".into(),
            group: format!("change-{}-{stamp}", std::process::id()),
            input: branch,
        }
    }
    pub fn git_files(&self, repo: &str) -> Result<Vec<GitFile>> {
        let path = self.git_path(repo)?;
        let paths = |args: &[&str]| -> Result<BTreeSet<String>> {
            lcd_engine::git::run(&path, args)?
                .split(|b| *b == 0)
                .filter(|p| !p.is_empty())
                .map(|p| {
                    String::from_utf8(p.to_vec())
                        .context("A filename is not UTF-8; handle it with Git before continuing")
                })
                .collect()
        };
        let staged = paths(&["diff", "--cached", "--no-renames", "--name-only", "-z"])?;
        let unstaged = paths(&["diff", "--no-renames", "--name-only", "-z"])?;
        let untracked = paths(&["ls-files", "--others", "--exclude-standard", "-z"])?;
        Ok(staged
            .union(&unstaged)
            .cloned()
            .chain(untracked.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|path| {
                let (note, selectable) = if untracked.contains(&path) {
                    ("untracked — add in Working files first", false)
                } else if staged.contains(&path) && unstaged.contains(&path) {
                    (
                        "partially staged — stage or unstage in Working files",
                        false,
                    )
                } else if staged.contains(&path) {
                    ("staged", true)
                } else {
                    ("modified", true)
                };
                GitFile {
                    path,
                    note: note.into(),
                    selectable,
                }
            })
            .collect())
    }
    pub fn git_edit(&self, id: &str) -> Result<GitEdit> {
        let current = self.group(id)?;
        ensure!(
            !current.started,
            "This change has already started. Review its progress or create a new change."
        );
        let mut group: Group = toml::from_str(&self.git_draft(id)?).context("The saved draft cannot be restored. Repair the legacy draft with the CLI before reopening it.")?;
        ensure!(
            group.revision == current.revision,
            "This draft is out of date; review the current change before editing."
        );
        let mut included = vec![true; group.repos.len()];
        for repo in current.repos {
            if !group.repos.iter().any(|r| r.repo == repo.repo) {
                group.repos.push(repo);
                included.push(false);
            }
        }
        ensure!(
            !group.repos.is_empty(),
            "This change has no repositories. Select a profile variant with repositories before creating a change."
        );
        let mut files = Vec::new();
        for repo in &group.repos {
            let mut choices = self.git_files(&repo.repo)?;
            for path in &repo.files {
                if !choices.iter().any(|f| &f.path == path) {
                    choices.push(GitFile {
                        path: path.clone(),
                        note: "previously selected".into(),
                        selectable: true,
                    });
                }
            }
            files.push(choices);
        }
        Ok(GitEdit {
            id: id.into(),
            group,
            files,
            included,
        })
    }
}
