//! Private immutable runtime snapshots preserve control when a source profile disappears.
use crate::*;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
struct Snapshot {
    profile_path: PathBuf,
    root: PathBuf,
    variant: String,
    source: String,
}
impl Engine {
    pub fn save_generation(&self) -> Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        let snapshot = Snapshot {
            profile_path: self.profile_path.clone(),
            root: self.root.clone(),
            variant: self.variant.clone(),
            source: toml::to_string(&self.profile)?,
        };
        let path = self
            .home
            .join("data")
            .join(format!("{}.generation.toml", self.key));
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(toml::to_string(&snapshot)?.as_bytes())?;
        file.sync_all()?;
        let archive = self.home.join("data").join(format!(
            "{}-{}.snapshot.toml",
            self.key,
            self.generation()
        ));
        if !archive.exists() {
            fs::copy(&temporary, archive)?;
        }
        fs::rename(temporary, path)?;
        Ok(())
    }
    pub fn saved(home: &Path, key: &str) -> Result<Self> {
        ensure!(
            key.len() == 16 && key.chars().all(|c| c.is_ascii_hexdigit()),
            "invalid environment ID"
        );
        let snapshot: Snapshot = toml::from_str(&fs::read_to_string(
            home.join("data").join(format!("{key}.generation.toml")),
        )?)?;
        let engine = Self::new(
            Profile::parse(&snapshot.source)?,
            snapshot.root,
            home.into(),
            &snapshot.profile_path,
            snapshot.variant,
        )?;
        ensure!(
            engine.key == key,
            "snapshot identity mismatch; preserve files and inspect manually"
        );
        Ok(engine)
    }
    pub fn saved_source(&self) -> Result<String> {
        Ok(toml::to_string(&self.profile)?)
    }
    pub fn drift(&self) -> bool {
        Profile::read(&self.profile_path)
            .ok()
            .and_then(|p| {
                Self::new(
                    p,
                    self.root.clone(),
                    self.home.clone(),
                    &self.profile_path,
                    self.variant.clone(),
                )
                .ok()
            })
            .is_none_or(|e| e.generation() != self.generation())
    }
}
