use lcd_app::GitGroup;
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
