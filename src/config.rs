use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default = "root")]
    pub root: PathBuf,
    pub entries: BTreeMap<String, Entry>,
    #[serde(default)]
    pub resolve: Resolve,
    /// Additional candidates shared by every entry, including dynamic choices.
    #[serde(default)]
    pub candidates: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: PathBuf,
    #[serde(default = "exports")]
    pub exports: Vec<String>,
    #[serde(default)]
    pub candidates: Vec<String>,
    /// Extra source globs relative to root; useful for dynamic imports and templates.
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Resolve {
    pub aliases: BTreeMap<String, String>,
    pub tsconfig: Option<PathBuf>,
    /// Glob patterns for modules intentionally supplied by another styling layer.
    pub external: Vec<String>,
    /// Named exports whose candidates are supplied by the consumer at runtime.
    pub external_exports: BTreeMap<String, Vec<String>>,
    pub conditions: Vec<String>,
    pub extensions: Vec<String>,
    /// Replace a resolved source with a matching file beneath another root.
    pub overrides: Vec<SourceOverride>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceOverride {
    pub from: PathBuf,
    pub to: PathBuf,
    #[serde(default)]
    pub imported_from: Option<PathBuf>,
    #[serde(default)]
    pub exclude_importers: Vec<String>,
}

impl Default for Resolve {
    fn default() -> Self {
        Self {
            aliases: BTreeMap::new(),
            tsconfig: None,
            overrides: vec![],
            external: vec![],
            external_exports: BTreeMap::new(),
            conditions: vec!["import".into(), "default".into()],
            extensions: [
                ".tsx", ".ts", ".jsx", ".js", ".mts", ".mjs", ".cts", ".cjs", ".json", ".astro",
                ".svelte", ".vue",
            ]
            .map(String::from)
            .to_vec(),
        }
    }
}

fn version() -> u32 {
    1
}
fn root() -> PathBuf {
    ".".into()
}
fn exports() -> Vec<String> {
    vec!["*".into()]
}

impl Config {
    pub fn load(path: &Path) -> Result<(Self, PathBuf)> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let config: Self =
            serde_json::from_slice(&bytes).context("invalid catalog configuration")?;
        config.validate()?;
        let directory = path.parent().unwrap_or(Path::new("."));
        let root =
            dunce::canonicalize(directory.join(&config.root)).context("resolving config root")?;
        Ok((config, root))
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1,
            "unsupported config version {}; expected 1",
            self.version
        );
        ensure!(
            !self.entries.is_empty(),
            "configure at least one named entry"
        );
        for mapping in &self.resolve.overrides {
            for pattern in &mapping.exclude_importers {
                globset::Glob::new(pattern)
                    .with_context(|| format!("invalid override importer glob {pattern:?}"))?;
            }
        }
        for candidate in self
            .candidates
            .iter()
            .chain(self.entries.values().flat_map(|entry| &entry.candidates))
        {
            ensure!(
                !candidate.is_empty() && !candidate.chars().any(char::is_whitespace),
                "candidate {candidate:?} must be a complete, nonempty class token without whitespace"
            );
        }
        for (name, entry) in &self.entries {
            ensure!(!name.trim().is_empty(), "entry names must not be empty");
            ensure!(
                !entry.exports.is_empty(),
                "entry {name} must request at least one export"
            );
            ensure!(
                !entry.exports.iter().any(String::is_empty),
                "entry {name} contains an empty export"
            );
        }
        Ok(())
    }
}
