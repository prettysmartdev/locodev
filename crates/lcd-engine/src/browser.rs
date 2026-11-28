use anyhow::{Context, Result};
pub fn open(url: &str) -> Result<()> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    crate::run(
        &lcd_profile::Command {
            argv: vec![opener.into(), url.into()],
            env: Default::default(),
            timeout_secs: 10,
        },
        std::path::Path::new("/"),
    )
    .with_context(|| format!("cannot launch {opener}; open {url} manually"))?;
    Ok(())
}
