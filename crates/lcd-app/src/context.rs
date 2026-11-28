use crate::runtime::Runtime as Engine;
use anyhow::Result;
use lcd_profile::Profile;
use lcd_store::Generation;
use std::path::{Path, PathBuf};
/// The validated snapshot and identity are private and cannot drift during a request.
pub struct EnvironmentContext {
    engine: Engine,
    generation: Generation,
    source: String,
    pub desired_variant: Option<String>,
}
impl EnvironmentContext {
    pub fn resolve(path: &Path, cwd: &Path, home: PathBuf, variant: Option<&str>) -> Result<Self> {
        let path = path.canonicalize()?;
        let source = std::fs::read_to_string(&path)?;
        let profile = Profile::parse(&source)?;
        let variant = variant.unwrap_or(&profile.default_variant).to_owned();
        lcd_plan::validate_all(&profile)?;
        lcd_plan::plan(&profile, &variant)?;
        let root = profile.locate(cwd)?.canonicalize()?;
        let mut context = Self::from_snapshot(&path, root, home, variant.clone(), source)?;
        context.desired_variant = Some(variant);
        Ok(context)
    }
    /// Internal supervisor handoff: use the already resolved source and root, never rediscover.
    pub fn from_snapshot(
        path: &Path,
        root: PathBuf,
        home: PathBuf,
        variant: String,
        source: String,
    ) -> Result<Self> {
        let profile = Profile::parse(&source)?;
        lcd_plan::validate_all(&profile)?;
        lcd_plan::plan(&profile, &variant)?;
        let engine = Engine::new(profile, root, home, path, variant)?;
        let generation = Generation {
            id: engine.generation(),
            environment: engine.key.clone(),
            profile: path.to_string_lossy().into(),
            root: engine.root.to_string_lossy().into(),
            variant: engine.variant.clone(),
            configuration: format!("fingerprint:{}", engine.generation()),
        };
        Ok(Self {
            engine,
            generation,
            source,
            desired_variant: None,
        })
    }
    pub fn proposed(&self) -> Result<Self> {
        let e = self.engine();
        let source = std::fs::read_to_string(&e.profile_path)?;
        let profile = Profile::parse(&source)?;
        let variant = self
            .desired_variant
            .as_deref()
            .unwrap_or(&profile.default_variant)
            .to_string();
        let root = profile
            .root
            .unwrap_or_else(|| e.root.clone())
            .canonicalize()?;
        Self::from_snapshot(&e.profile_path, root, e.home.clone(), variant, source)
    }
    pub fn saved(home: &Path, key: &str) -> Result<Self> {
        let engine = Engine::saved(home, key)?;
        Self::from_snapshot(
            &engine.profile_path,
            engine.root.clone(),
            home.into(),
            engine.variant.clone(),
            engine.saved_source()?,
        )
    }
    pub fn connect(path: &Path, cwd: &Path, home: PathBuf, variant: Option<&str>) -> Result<Self> {
        // Prefer the live snapshot, even when the desired file is invalid or removed.
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            cwd.join(path)
        };
        let canonical = absolute.canonicalize().unwrap_or(absolute);
        let cwd = cwd.canonicalize()?;
        let mut candidates = Vec::new();
        if let Ok(entries) = std::fs::read_dir(home.join("data")) {
            for entry in entries.flatten() {
                if let Some(key) = entry
                    .file_name()
                    .to_str()
                    .and_then(|s| s.strip_suffix(".generation.toml"))
                {
                    let Ok(mut saved) = Self::saved(&home, key) else {
                        continue;
                    };
                    saved.desired_variant = variant.map(str::to_string);
                    if saved.engine.profile_path == canonical
                        && saved.engine.request("status").is_ok()
                    {
                        candidates.push(saved);
                    }
                }
            }
        }
        let local: Vec<_> = candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                cwd.starts_with(&c.engine.root)
                    && (c.engine.profile.root.is_some()
                        || c.engine
                            .profile
                            .locate(&cwd)
                            .is_ok_and(|root| root == c.engine.root))
            })
            .map(|(i, _)| i)
            .collect();
        anyhow::ensure!(
            local.len() <= 1,
            "multiple live workspaces match this profile; specify --environment"
        );
        if let Some(&index) = local.first() {
            return Ok(candidates.remove(index));
        }
        // A participating checkout takes precedence over an unrelated live workspace.
        // Use frozen profiles too: an invalid/deleted source must not redirect effects.
        let participates = |profile: &Profile| {
            profile.root.is_none()
                && profile.repos.values().any(|repo| {
                    cwd.ancestors()
                        .any(|ancestor| ancestor.ends_with(&repo.path))
                })
        };
        if candidates.iter().any(|c| participates(&c.engine.profile))
            || Profile::read(&canonical).is_ok_and(|profile| participates(&profile))
        {
            return Self::resolve(path, &cwd, home, variant);
        }
        anyhow::ensure!(
            candidates.len() <= 1,
            "multiple live workspaces match this profile; specify --environment"
        );
        // Preserve explicit-profile control from outside any participating checkout.
        if let Some(saved) = candidates.pop() {
            return Ok(saved);
        }
        Self::resolve(path, &cwd, home, variant)
    }
    /// Immutable configuration for private worker IPC; never journal this text.
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn with_operation(mut self, operation: Option<i64>) -> Self {
        self.engine.operation = operation;
        self
    }
    pub fn engine(&self) -> &Engine {
        &self.engine
    }
    pub fn generation(&self) -> &Generation {
        &self.generation
    }
}
