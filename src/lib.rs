mod analyze;
pub mod config;
pub mod explain;

use analyze::{Dependency, Export, Module};
use anyhow::{Context, Result, bail, ensure};
pub use config::{Config, Entry};
pub use explain::explain;
use explain::{Edge, OriginKind, Step, Trace};
use globset::{Glob, GlobSet, GlobSetBuilder};
use oxc_resolver::{
    AliasValue, ResolveError, ResolveOptions, Resolver, TsconfigDiscovery, TsconfigOptions,
    TsconfigReferences,
};
use oxc_span::SourceType;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

enum Target {
    Module(PathBuf),
    External,
    /// A configured `external_exports` member: present, but not analyzed.
    Supplied,
}

fn template_extension(path: &Path) -> Option<&str> {
    path.extension()?
        .to_str()
        .filter(|ext| matches!(*ext, "astro" | "vue" | "svelte"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Diagnostic {
    pub code: String,
    pub file: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub candidates: BTreeSet<String>,
    pub sources: BTreeSet<String>,
    pub assets: BTreeSet<String>,
    pub external: BTreeSet<String>,
    pub diagnostics: BTreeSet<Diagnostic>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub schema_version: u32,
    pub generator: String,
    pub fingerprint: String,
    pub entries: BTreeMap<String, CatalogEntry>,
    /// Content hashes only; source contents are never shipped in a catalog.
    pub sources: BTreeMap<String, String>,
}

impl Catalog {
    pub fn select<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> Result<BTreeSet<String>> {
        ensure!(
            self.schema_version == 1,
            "unsupported catalog schema version {}. Expected 1. Upgrade Tailpack or rebuild the catalog with a compatible version.",
            self.schema_version
        );
        let mut result = BTreeSet::new();
        for name in names {
            let entry = self
                .entries
                .get(name)
                .with_context(|| format!("unknown catalog entry {name:?}"))?;
            result.extend(entry.candidates.iter().cloned());
        }
        Ok(result)
    }
}

// JSON Pointer syntax keeps property names containing dots or slashes unambiguous.
fn selector(value: &str) -> Result<(String, Vec<String>)> {
    if !value.starts_with('/') {
        return Ok((value.to_owned(), vec![]));
    }
    let mut segments = Vec::new();
    for segment in value[1..].split('/') {
        let mut decoded = String::new();
        let mut chars = segment.chars();
        while let Some(character) = chars.next() {
            if character != '~' {
                decoded.push(character);
                continue;
            }
            decoded.push(match chars.next() {
                Some('0') => '~',
                Some('1') => '/',
                _ => bail!("invalid JSON Pointer selector {value:?}"),
            });
        }
        segments.push(decoded);
    }
    let export = segments.remove(0);
    ensure!(!export.is_empty(), "selector must name an export");
    Ok((export, segments))
}

fn with_members(export: &str, members: &[String]) -> String {
    if members.is_empty() {
        return export.to_owned();
    }
    if export == "*" {
        return with_members(&members[0], &members[1..]);
    }
    format!(
        "/{}",
        std::iter::once(export)
            .chain(members.iter().map(String::as_str))
            .map(|part| part.replace('~', "~0").replace('/', "~1"))
            .collect::<Vec<_>>()
            .join("/")
    )
}

struct CachedModule {
    module: Module,
    display: String,
}
type ModuleCell = Arc<OnceLock<std::result::Result<Arc<CachedModule>, String>>>;
type ResolutionCell = Arc<OnceLock<std::result::Result<Option<PathBuf>, String>>>;

struct Override {
    from: PathBuf,
    canonical_from: OnceLock<std::result::Result<PathBuf, String>>,
    to: PathBuf,
    imported_from: Option<PathBuf>,
    exclude_importers: GlobSet,
}

struct Builder<'a> {
    config: &'a Config,
    root: &'a Path,
    candidate: Option<&'a str>,
    resolver: Resolver,
    external: GlobSet,
    overrides: Vec<Override>,
    modules: Mutex<HashMap<PathBuf, ModuleCell>>,
    resolutions: Mutex<HashMap<(PathBuf, String), ResolutionCell>>,
    sources: Mutex<BTreeMap<String, String>>,
}

impl Builder<'_> {
    fn override_path(&self, path: PathBuf, importer: Option<&Path>) -> Result<PathBuf> {
        for mapping in &self.overrides {
            if let Some(required) = &mapping.imported_from
                && importer.is_none_or(|importer| !importer.starts_with(required))
            {
                continue;
            }
            if let Some(importer) = importer
                && !mapping.exclude_importers.is_empty()
                && mapping.exclude_importers.is_match(self.display(importer))
            {
                continue;
            }
            let source = match mapping.canonical_from.get_or_init(|| {
                dunce::canonicalize(&mapping.from).map_err(|error| error.to_string())
            }) {
                Ok(source) => source,
                Err(error) => bail!("{error}"),
            };
            if let Ok(relative) = path.strip_prefix(source) {
                let target = mapping.to.join(relative);
                if target.is_file() {
                    return Ok(dunce::canonicalize(target)?);
                }
            }
        }
        Ok(path)
    }
    fn display(&self, path: &Path) -> String {
        pathdiff::diff_paths(path, self.root)
            .unwrap_or_else(|| path.to_path_buf())
            .to_string_lossy()
            .replace('\\', "/")
    }

    fn load(&self, path: &Path) -> Result<Arc<CachedModule>> {
        let cell = self
            .modules
            .lock()
            .unwrap()
            .entry(path.to_path_buf())
            .or_default()
            .clone();
        let result = cell.get_or_init(|| {
            let source = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
            let hash = blake3::hash(source.as_bytes()).to_hex().to_string();
            let source_type = SourceType::from_path(path).map_err(|error| error.to_string())?;
            let module = analyze::analyze(&source, source_type, self.candidate)
                .map_err(|error| error.to_string())?;
            let display = self.display(path);
            self.sources.lock().unwrap().insert(display.clone(), hash);
            Ok(Arc::new(CachedModule { module, display }))
        });
        match result {
            Ok(module) => Ok(module.clone()),
            Err(error) => bail!("{}: {error}", self.display(path)),
        }
    }

    fn record(&self, path: &Path, bytes: &[u8]) {
        let display = self.display(path);
        let hash = blake3::hash(bytes).to_hex().to_string();
        self.sources.lock().unwrap().insert(display, hash);
    }

    fn record_package(&self, path: &Path) {
        let display = self.display(path);
        if self.sources.lock().unwrap().contains_key(&display) {
            return;
        }
        if let Ok(bytes) = std::fs::read(path) {
            let hash = blake3::hash(&bytes).to_hex().to_string();
            self.sources.lock().unwrap().insert(display, hash);
        }
    }

    fn resolve(&self, from: &Path, dep: &Dependency, entry: &mut CatalogEntry) -> Result<Target> {
        if self.supplied(&dep.specifier, &dep.export, entry) {
            return Ok(Target::Supplied);
        }
        if self.external.is_match(&dep.specifier) {
            entry.external.insert(dep.specifier.clone());
            return Ok(Target::External);
        }
        // The importer file is part of the key: same-directory `_internal`
        // imports can intentionally have different override behavior.
        let cell = self
            .resolutions
            .lock()
            .unwrap()
            .entry((from.to_path_buf(), dep.specifier.clone()))
            .or_default()
            .clone();
        match cell.get_or_init(|| {
            self.resolve_path(from, &dep.specifier)
                .map_err(|error| format!("{error:#}"))
        }) {
            // Keys can also name the resolved root-relative file, which covers
            // every relative specifier and re-export path that reaches it.
            Ok(Some(path)) if self.supplied(&self.display(path), &dep.export, entry) => {
                Ok(Target::Supplied)
            }
            Ok(Some(path)) => Ok(Target::Module(path.clone())),
            Ok(None) => {
                entry.external.insert(dep.specifier.clone());
                Ok(Target::External)
            }
            Err(error) => bail!("{error}"),
        }
    }

    fn supplied(&self, module: &str, export: &str, entry: &mut CatalogEntry) -> bool {
        let supplied = self
            .config
            .resolve
            .external_exports
            .get(module)
            .is_some_and(|exports| exports.iter().any(|name| name == export));
        if supplied {
            entry.external.insert(format!("{module}#{export}"));
        }
        supplied
    }

    fn resolve_path(&self, from: &Path, specifier: &str) -> Result<Option<PathBuf>> {
        match self.resolver.resolve(from.parent().unwrap(), specifier) {
            Ok(resolution) => {
                let path = resolution.path().to_path_buf();
                // Resolver inputs affect fingerprints too (exports, imports, paths).
                if let Some(package) = resolution.package_json() {
                    self.record_package(package.path());
                }
                Ok(Some(self.override_path(path, Some(from))?))
            }
            Err(ResolveError::Builtin { .. }) => Ok(None),
            Err(error) => bail!(
                "{}: cannot resolve {:?}: {error}; configure resolve.external for intentionally external modules",
                self.display(from),
                specifier
            ),
        }
    }

    fn trace(
        &self,
        path: &Path,
        export: &str,
        entry: &mut CatalogEntry,
        seen: &mut BTreeMap<(PathBuf, String), bool>,
        mut trace: Option<&mut Trace<'_>>,
        via: Edge,
    ) -> Result<bool> {
        let key = (path.to_path_buf(), export.to_owned());
        if let Some(found) = seen.get(&key) {
            return Ok(*found);
        }
        seen.insert(key.clone(), false);
        if let Some(trace) = trace.as_deref_mut() {
            trace.chain.push(Step {
                via,
                file: self.display(path),
                export: export.to_owned(),
            });
        }
        if path.extension().is_some_and(|ext| {
            !matches!(
                ext.to_str(),
                Some("ts" | "tsx" | "js" | "jsx" | "mjs" | "mts" | "cjs" | "cts")
            )
        }) {
            let display = self.display(path);
            let bytes = std::fs::read(path).with_context(|| format!("reading asset {display}"))?;
            self.record(path, &bytes);
            if let Some(extension) = template_extension(path) {
                let source = std::str::from_utf8(&bytes)
                    .with_context(|| format!("template {display} must be UTF-8"))?;
                let input =
                    tailwindcss_oxide::scanner::pre_process_input(source.as_bytes(), extension);
                let candidates = analyze::extract(&input);
                if let Some(trace) = trace.as_deref_mut() {
                    trace.file(source, &input, &candidates);
                }
                entry.candidates.extend(candidates);
                entry.sources.insert(display);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                entry.sources.insert(display);
                let source = std::str::from_utf8(&bytes).context("JSON module must be UTF-8")?;
                let candidates = analyze::extract(source);
                if let Some(trace) = trace.as_deref_mut() {
                    trace.file(source, &bytes, &candidates);
                }
                entry.candidates.extend(candidates);
            } else {
                entry.assets.insert(display);
            }
            seen.insert(key, true);
            if let Some(trace) = trace {
                trace.chain.pop();
            }
            return Ok(true);
        }
        let cached = self.load(path)?;
        let module = &cached.module;
        let display = &cached.display;
        let (export_name, members) = if module.exports.contains_key(export) {
            (export.to_owned(), vec![])
        } else {
            selector(export)?
        };
        entry.sources.insert(display.clone());
        let mut units: Vec<usize> = module.side_effects.clone();
        let mut deps: BTreeMap<Dependency, Edge> = module
            .side_imports
            .iter()
            .map(|specifier| {
                (
                    Dependency {
                        specifier: specifier.clone(),
                        export: "*".into(),
                    },
                    Edge::SideEffectImport,
                )
            })
            .collect();
        let mut locals = Vec::new();
        let mut member_units = Vec::new();
        let mut found = export == "*";
        let exports: Vec<&Export> = if export == "*" {
            module.exports.values().collect()
        } else {
            module.exports.get(&export_name).into_iter().collect()
        };
        found |= !exports.is_empty();
        for target in exports {
            match target {
                Export::Local(name) => {
                    if members.is_empty() {
                        locals.push(name.clone());
                    } else if let Some(unit) = module.members.get(&(name.clone(), members.clone()))
                    {
                        member_units.push(unit);
                    } else if let Some(import) = module.imports.get(name) {
                        deps.insert(
                            Dependency {
                                specifier: import.specifier.clone(),
                                export: with_members(&import.export, &members),
                            },
                            Edge::Import,
                        );
                    } else {
                        for depth in 0..members.len() {
                            if module
                                .complete_objects
                                .contains(&(name.clone(), members[..depth].to_vec()))
                                && !module
                                    .members
                                    .contains_key(&(name.clone(), members[..=depth].to_vec()))
                            {
                                bail!("{display}: object member selector {export:?} was not found");
                            }
                        }
                        locals.push(name.clone());
                        entry.diagnostics.insert(Diagnostic {
                            code: "property-fallback".into(),
                            file: display.clone(),
                            message: format!(
                                "selector {export:?} requires whole-declaration analysis"
                            ),
                        });
                    }
                }
                Export::Unit(index) => {
                    units.push(*index);
                    if !members.is_empty() {
                        entry.diagnostics.insert(Diagnostic {
                            code: "property-fallback".into(),
                            file: display.clone(),
                            message: format!(
                                "selector {export:?} requires whole-declaration analysis"
                            ),
                        });
                    }
                }
                Export::Remote(dep) => {
                    deps.insert(
                        Dependency {
                            specifier: dep.specifier.clone(),
                            export: with_members(&dep.export, &members),
                        },
                        Edge::ReExport,
                    );
                }
            }
        }
        let whole_file = module.commonjs
            || (export == "*" && module.exports.is_empty() && module.stars.is_empty());
        if whole_file {
            units.extend(0..module.units.len());
            found = true;
            if module.commonjs {
                entry.diagnostics.insert(Diagnostic {
                    code: "commonjs-fallback".into(),
                    file: display.clone(),
                    message: "CommonJS modules are scanned conservatively as a whole".into(),
                });
            }
        }
        // Named exports take precedence over star re-exports. A barrel's unused
        // re-exports are never followed for an explicitly requested named export.
        seen.insert(key.clone(), found);
        if export == "*" || (!found && export_name != "default") {
            for specifier in &module.stars {
                let dep = Dependency {
                    specifier: specifier.clone(),
                    export: export.into(),
                };
                match self.resolve(path, &dep, entry)? {
                    Target::Module(target) => {
                        found |= self.trace(
                            &target,
                            export,
                            entry,
                            seen,
                            trace.as_deref_mut(),
                            Edge::StarReExport,
                        )?
                    }
                    Target::Supplied => found = true,
                    Target::External => {}
                }
            }
        }
        seen.insert(key.clone(), found);
        let mut visited_units = BTreeSet::new();
        let mut visited_locals = BTreeSet::new();
        loop {
            while let Some(name) = locals.pop() {
                if !visited_locals.insert(name.clone()) {
                    continue;
                }
                if let Some(dep) = module.imports.get(&name) {
                    deps.insert(dep.clone(), Edge::Import);
                }
                if let Some(indices) = module.locals.get(&name) {
                    units.extend(indices);
                }
            }
            let (unit, index) = if let Some(index) = units.pop() {
                if !visited_units.insert(index) {
                    continue;
                }
                (&module.units[index], Some(index))
            } else if let Some(unit) = member_units.pop() {
                (unit, None)
            } else {
                break;
            };
            if let Some(trace) = trace.as_deref_mut() {
                trace.unit(module, unit, index, whole_file);
            }
            entry.candidates.extend(unit.candidates.iter().cloned());
            locals.extend(unit.locals.iter().cloned());
            deps.extend(
                unit.dependencies
                    .iter()
                    .map(|(dep, via)| (dep.clone(), *via)),
            );
            for (code, message) in &unit.notices {
                entry.diagnostics.insert(Diagnostic {
                    code: code.clone(),
                    file: display.clone(),
                    message: message.clone(),
                });
            }
        }
        for (dep, edge) in deps {
            if let Target::Module(target) = self.resolve(path, &dep, entry)? {
                let resolved = self.trace(
                    &target,
                    &dep.export,
                    entry,
                    seen,
                    trace.as_deref_mut(),
                    edge,
                )?;
                if !resolved && dep.export != "*" {
                    bail!("{}: missing export {:?}", self.display(&target), dep.export);
                }
            }
        }
        if let Some(trace) = trace {
            trace.chain.pop();
        }
        Ok(found)
    }

    fn entry(&self, entry: &Entry, mut trace: Option<&mut Trace<'_>>) -> Result<CatalogEntry> {
        let path = dunce::canonicalize(self.root.join(&entry.path))
            .with_context(|| format!("resolving entry {}", entry.path.display()))?;
        let path = self.override_path(path, None)?;
        let mut result = CatalogEntry {
            candidates: self
                .config
                .candidates
                .iter()
                .chain(&entry.candidates)
                .cloned()
                .collect(),
            sources: BTreeSet::new(),
            assets: BTreeSet::new(),
            external: BTreeSet::new(),
            diagnostics: BTreeSet::new(),
        };
        let mut seen = BTreeMap::new();
        if let Some(trace) = trace.as_deref_mut() {
            trace.explicit(OriginKind::GlobalCandidate, &self.config.candidates);
            trace.explicit(OriginKind::EntryCandidate, &entry.candidates);
        }
        for export in &entry.exports {
            ensure!(
                self.trace(
                    &path,
                    export,
                    &mut result,
                    &mut seen,
                    trace.as_deref_mut(),
                    Edge::Entry
                )?,
                "{}: export {export:?} was not found",
                self.display(&path)
            );
        }
        for pattern in &entry.sources {
            let full_pattern = self.root.join(pattern).to_string_lossy().to_string();
            let paths = glob::glob(&full_pattern)
                .with_context(|| format!("invalid source glob {pattern:?}"))?;
            let mut matched = false;
            for path in paths {
                let path = dunce::canonicalize(path?)?;
                if !path.is_file() {
                    continue;
                }
                matched = true;
                if template_extension(&path).is_some() || SourceType::from_path(&path).is_ok() {
                    self.trace(
                        &path,
                        "*",
                        &mut result,
                        &mut seen,
                        trace.as_deref_mut(),
                        Edge::ExplicitSource,
                    )?;
                } else {
                    let source = std::fs::read_to_string(&path)?;
                    self.record(&path, source.as_bytes());
                    result.sources.insert(self.display(&path));
                    let candidates = analyze::extract(&source);
                    if let Some(trace) = trace.as_deref_mut() {
                        trace.chain.push(Step {
                            via: Edge::ExplicitSource,
                            file: self.display(&path),
                            export: "*".into(),
                        });
                        trace.file(&source, source.as_bytes(), &candidates);
                        trace.chain.pop();
                    }
                    result.candidates.extend(candidates);
                }
            }
            ensure!(matched, "source glob {pattern:?} did not match any files");
        }
        if result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "dynamic-import")
            && entry.sources.is_empty()
        {
            bail!(
                "{} contains a non-literal import; configure entry.sources to cover its targets",
                entry.path.display()
            );
        }
        Ok(result)
    }
}

fn builder<'a>(
    config: &'a Config,
    root: &'a Path,
    candidate: Option<&'a str>,
) -> Result<Builder<'a>> {
    config.validate()?;
    let mut globs = GlobSetBuilder::new();
    for pattern in &config.resolve.external {
        globs.add(Glob::new(pattern)?);
    }
    let mut aliases: Vec<_> = config
        .resolve
        .aliases
        .iter()
        .map(|(name, path)| {
            (
                name.clone(),
                vec![AliasValue::Path(
                    root.join(path).to_string_lossy().to_string(),
                )],
            )
        })
        .collect();
    aliases.sort_by(|(left, _), (right, _)| right.len().cmp(&left.len()).then(left.cmp(right)));
    let options = ResolveOptions {
        alias: aliases,
        extensions: config.resolve.extensions.clone(),
        extension_alias: vec![
            (
                ".js".into(),
                vec![".ts".into(), ".tsx".into(), ".js".into()],
            ),
            (".mjs".into(), vec![".mts".into(), ".mjs".into()]),
        ],
        condition_names: config.resolve.conditions.clone(),
        tsconfig: config.resolve.tsconfig.as_ref().map(|path| {
            TsconfigDiscovery::Manual(TsconfigOptions {
                config_file: root.join(path),
                references: TsconfigReferences::Auto,
            })
        }),
        builtin_modules: true,
        ..ResolveOptions::default()
    };
    let overrides: Result<Vec<_>> = config
        .resolve
        .overrides
        .iter()
        .map(|mapping| {
            let mut excluded = GlobSetBuilder::new();
            for pattern in &mapping.exclude_importers {
                excluded.add(Glob::new(pattern)?);
            }
            Ok(Override {
                from: root.join(&mapping.from),
                canonical_from: OnceLock::new(),
                to: root.join(&mapping.to),
                imported_from: mapping.imported_from.as_ref().map(|path| root.join(path)),
                exclude_importers: excluded.build()?,
            })
        })
        .collect();
    let builder = Builder {
        config,
        root,
        candidate,
        resolver: Resolver::new(options),
        external: globs.build()?,
        overrides: overrides?,
        modules: Mutex::default(),
        resolutions: Mutex::default(),
        sources: Mutex::default(),
    };
    if let Some(path) = &config.resolve.tsconfig {
        let path = root.join(path);
        builder.record(&path, &std::fs::read(&path)?);
    }
    Ok(builder)
}

/// Build with paths interpreted relative to `root`, independently of process cwd.
pub fn build(config: &Config, root: &Path) -> Result<Catalog> {
    // Match the resolver's path representation even on Windows UNC paths.
    let root = dunce::canonicalize(root)?;
    let builder = builder(config, &root, None)?;
    let entries: Result<BTreeMap<_, _>> = config
        .entries
        .par_iter()
        .map(|(name, entry)| {
            Ok((
                name.clone(),
                builder
                    .entry(entry, None)
                    .with_context(|| format!("entry {name:?}"))?,
            ))
        })
        .collect();
    let mut catalog = Catalog {
        schema_version: 1,
        generator: format!("tailpack/{}", env!("CARGO_PKG_VERSION")),
        fingerprint: String::new(),
        entries: entries?,
        sources: builder.sources.into_inner().unwrap(),
    };
    catalog.fingerprint = blake3::hash(&serde_json::to_vec(&catalog)?)
        .to_hex()
        .to_string();
    Ok(catalog)
}
