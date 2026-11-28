use super::*;
pub(super) fn validate(path: &Path, repo: &Repo) -> Result<()> {
    ensure!(
        !repo.remote.starts_with('-') && !repo.remote.is_empty(),
        "invalid remote"
    );
    ensure!(
        repo.files.is_empty() || !repo.message.trim().is_empty(),
        "author a commit message"
    );
    Repository::new(path).check_branch(&repo.branch)?;
    lcd_engine::git::validate_selection(path, &repo.files)
}
pub(super) fn links(body: &str, id: &str, siblings: &str) -> Result<String> {
    let start = format!("<!-- locodev:{id}:start -->");
    let end = format!("<!-- locodev:{id}:end -->");
    let section = format!("{start}\nRelated changes ({id}):\n{siblings}\n{end}");
    match (body.find(&start), body.find(&end)) {
        (None, None) => Ok(format!("{body}\n\n{section}")),
        (Some(a), Some(b)) if a < b => Ok(format!(
            "{}{}{}",
            &body[..a],
            section,
            &body[b + end.len()..]
        )),
        _ => anyhow::bail!("malformed coordination section; repair manually before retry"),
    }
}

pub(super) fn validate_origin(origin: &str) -> Result<()> {
    ensure!(
        !origin.starts_with('-') && !origin.contains('\n'),
        "invalid origin"
    );
    if let Some((_, rest)) = origin.split_once("://") {
        ensure!(
            !rest.split('/').next().unwrap_or("").contains('@'),
            "credential-bearing origin URLs cannot be journaled; use a credential helper or SSH alias"
        );
    }
    Ok(())
}
