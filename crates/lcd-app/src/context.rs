use anyhow::Result;
use lcd_engine::Engine;
use lcd_profile::Profile;
use lcd_store::Generation;
use std::path::{Path, PathBuf};
/// The validated snapshot and identity are private and cannot drift during a request.
pub struct EnvironmentContext {
    engine: Engine,
    generation: Generation,
    source: String,
}
impl EnvironmentContext {
    pub fn resolve(path: &Path, cwd: &Path, home: PathBuf, variant: Option<&str>) -> Result<Self> {
        let path = path.canonicalize()?;
        let source = std::fs::read_to_string(&path)?;
        let profile = Profile::parse(&source)?;
        let variant = variant.unwrap_or(&profile.default_variant).to_owned();
        lcd_plan::plan(&profile, &variant)?;
        let root = profile.locate(cwd)?.canonicalize()?;
        Self::from_snapshot(&path, root, home, variant, source)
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
        lcd_plan::plan(&profile, &variant)?;
        let engine = Engine::new(profile, root, home, path, variant)?;
        let hash = format!("{}\0{}\0{}", engine.key, engine.variant, source)
            .bytes()
            .fold(0xcbf29ce484222325u64, |h, b| {
                (h ^ b as u64).wrapping_mul(0x100000001b3)
            });
        let generation = Generation {
            id: format!("{hash:016x}"),
            environment: engine.key.clone(),
            profile: path.to_string_lossy().into(),
            root: engine.root.to_string_lossy().into(),
            variant: engine.variant.clone(),
            configuration: format!("fingerprint:{hash:016x}"),
        };
        Ok(Self {
            engine,
            generation,
            source,
        })
    }
    pub(crate) fn source(&self) -> &str {
        &self.source
    }
    pub fn engine(&self) -> &Engine {
        &self.engine
    }
    pub fn generation(&self) -> &Generation {
        &self.generation
    }
}
