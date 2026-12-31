mod demo;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    io::{self, Write},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    time::Instant,
};
use tailpack::explain::{Edge, Explanation, OriginKind};
use tailpack::{Catalog, Config};

#[derive(Parser)]
#[command(
    version,
    about = "Generate portable build-time className catalogs from selected JS/TS exports"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Try an export-aware selection on the bundled example, even offline.
    Demo {
        /// Save the editable example, catalog.json and used.txt in a new directory.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Write the selection and candidate differences as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Trace a candidate to declarations and explicit inputs in the source tree.
    Explain {
        /// The exact class candidate to look up.
        #[arg(allow_hyphen_values = true)]
        candidate: String,
        #[arg(short, long, default_value = "tailpack.json")]
        config: PathBuf,
        /// Limit analysis to these entries. Repeat to include more than one.
        #[arg(short, long)]
        entry: Vec<String>,
        /// Write matching origins, diagnostics and external modules as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Analyze named entries and emit a deterministic build-time className catalog as JSON.
    Build {
        #[arg(short, long, default_value = "tailpack.json")]
        config: PathBuf,
        #[arg(short, long, default_value = "-")]
        output: PathBuf,
        /// Treat conservative-analysis notices as errors.
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        compact: bool,
        /// Number of analysis threads; defaults to available parallelism.
        #[arg(long)]
        threads: Option<NonZeroUsize>,
    },
    /// Union candidates from chosen build-time catalog entries without accessing source files.
    Select {
        #[arg(short, long)]
        catalog: PathBuf,
        #[arg(short, long, required = true)]
        entry: Vec<String>,
        #[arg(short, long, default_value = "-")]
        output: PathBuf,
        #[arg(long, value_enum, default_value = "lines")]
        format: Format,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Lines,
    Json,
}

fn output(path: &Path, bytes: &[u8]) -> Result<()> {
    if path == Path::new("-") {
        io::stdout().lock().write_all(bytes)?;
    } else {
        let parent = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temporary = tempfile::NamedTempFile::new_in(parent)
            .context("creating atomic output; parent directory must exist")?;
        temporary.write_all(bytes)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(path)
            .with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

fn json_bytes(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn lines(candidates: &BTreeSet<String>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for candidate in candidates {
        bytes.extend_from_slice(candidate.as_bytes());
        bytes.push(b'\n');
    }
    bytes
}

fn print_explanation(report: &Explanation) {
    println!("Candidate {}", report.candidate);
    let found = report.found();
    for (name, result) in &report.entries {
        if result.origins.is_empty()
            && (found || (result.diagnostics.is_empty() && result.external.is_empty()))
        {
            continue;
        }
        println!("\n{name}");
        for origin in &result.origins {
            for step in &origin.chain {
                let via = match step.via {
                    Edge::Entry => "entry",
                    Edge::Import => "import",
                    Edge::ReExport => "re-export",
                    Edge::StarReExport => "export *",
                    Edge::SideEffectImport => "side-effect import",
                    Edge::DynamicImport => "import()",
                    Edge::Require => "require()",
                    Edge::ExplicitSource => "explicit source",
                };
                println!("  {via}  {}  {}", step.file, step.export);
            }
            match origin.kind {
                OriginKind::GlobalCandidate => println!("  explicit  candidates"),
                OriginKind::EntryCandidate => println!("  explicit  entries.{name}.candidates"),
                kind => {
                    let file = &origin.chain.last().expect("source origin has a file").file;
                    let position = origin
                        .span
                        .map(|span| format!(":{}:{}", span.line, span.column))
                        .unwrap_or_default();
                    let kind = match kind {
                        OriginKind::WholeFile => "whole file",
                        OriginKind::SideEffect => "side effect",
                        _ => "declaration",
                    };
                    let binding = origin
                        .binding
                        .as_ref()
                        .map(|name| format!(" {name}"))
                        .unwrap_or_default();
                    println!("  {kind}{binding}  {file}{position}");
                }
            }
        }
        for diagnostic in &result.diagnostics {
            println!(
                "  {}  {}  {}",
                diagnostic.code, diagnostic.file, diagnostic.message
            );
        }
        for module in &result.external {
            println!("  external  {module}");
        }
    }
}

fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Demo { output, json } => demo::run(output.as_deref(), json)?,
        Command::Explain {
            candidate,
            config,
            entry,
            json,
        } => {
            let (config, root) = Config::load(&config)?;
            let report = tailpack::explain(&config, &root, &candidate, &entry)?;
            if json {
                output(Path::new("-"), &json_bytes(&report)?)?;
            } else {
                print_explanation(&report);
            }
            if !report.found() {
                let key = match report.entries.keys().next() {
                    Some(name) if report.entries.len() == 1 => format!("entries[{name:?}]"),
                    _ => "entries[<name>]".to_string(),
                };
                anyhow::bail!(
                    "candidate {candidate:?} missing. Check {key}.sources or add the complete token to {key}.candidates for a runtime value."
                );
            }
        }
        Command::Build {
            config,
            output: path,
            strict,
            compact,
            threads,
        } => {
            let started = Instant::now();
            let (config, root) = Config::load(&config)?;
            let mut pool = rayon::ThreadPoolBuilder::new();
            if let Some(threads) = threads {
                pool = pool.num_threads(threads.get());
            }
            let catalog = pool.build()?.install(|| tailpack::build(&config, &root))?;
            let mut notices = 0;
            for (name, entry) in &catalog.entries {
                for diagnostic in &entry.diagnostics {
                    notices += 1;
                    eprintln!(
                        "{name}: {}: {}: {}",
                        diagnostic.file, diagnostic.code, diagnostic.message
                    );
                }
            }
            ensure!(
                !strict || notices == 0,
                "strict analysis failed with {notices} notices; output was not written"
            );
            let mut bytes = if compact {
                serde_json::to_vec(&catalog)?
            } else {
                serde_json::to_vec_pretty(&catalog)?
            };
            bytes.push(b'\n');
            output(&path, &bytes)?;
            eprintln!(
                "{} entries, {} tracked files, {:.1} ms",
                catalog.entries.len(),
                catalog.sources.len(),
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
        Command::Select {
            catalog,
            entry,
            output: path,
            format,
        } => {
            let bytes = std::fs::read(&catalog)
                .with_context(|| format!("reading catalog {}", catalog.display()))?;
            let data: Catalog = serde_json::from_slice(&bytes).with_context(|| {
                format!("expected a version 1 catalog in {}", catalog.display())
            })?;
            let candidates = data
                .select(entry.iter().map(String::as_str))
                .with_context(|| format!("selecting from {}", catalog.display()))?;
            let bytes = match format {
                Format::Lines => lines(&candidates),
                Format::Json => json_bytes(&candidates)?,
            };
            output(&path, &bytes)?;
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("tailpack: {error:#}");
        std::process::exit(1);
    }
}
