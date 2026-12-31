//! Local, candidate-specific evidence. This metadata never enters the catalog.
use crate::{
    Config, Diagnostic,
    analyze::{self, Module, Unit},
    builder,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Debug, Serialize)]
pub struct Explanation {
    pub candidate: String,
    pub entries: BTreeMap<String, EntryExplanation>,
}

impl Explanation {
    pub fn found(&self) -> bool {
        self.entries.values().any(|entry| !entry.origins.is_empty())
    }
}

#[derive(Debug, Default, Serialize)]
pub struct EntryExplanation {
    pub origins: BTreeSet<Origin>,
    pub diagnostics: BTreeSet<Diagnostic>,
    pub external: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Origin {
    pub kind: OriginKind,
    /// One deterministic path to the owning declaration, including the entry.
    pub chain: Vec<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<SourceSpan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginKind {
    Declaration,
    SideEffect,
    WholeFile,
    EntryCandidate,
    GlobalCandidate,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Step {
    pub via: Edge,
    pub file: String,
    pub export: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Entry,
    Import,
    ReExport,
    StarReExport,
    SideEffectImport,
    DynamicImport,
    Require,
    ExplicitSource,
}

/// Zero-based byte range [start, end), one-based line and UTF-8 byte column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct SourceSpan {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
}

/// Only index lines and compute spans for the requested token in explain mode.
pub(crate) struct Query<'a> {
    pub candidate: &'a str,
    lines: Vec<usize>,
}

impl<'a> Query<'a> {
    pub fn new(candidate: &'a str, source: &str) -> Self {
        Self {
            candidate,
            lines: std::iter::once(0)
                .chain(source.match_indices('\n').map(|(offset, _)| offset + 1))
                .collect(),
        }
    }

    pub fn spans(&self, input: &[u8], base: usize) -> Vec<SourceSpan> {
        // Oxide returns borrowed subslices. Use their exact offsets so a comment,
        // arbitrary variant or longer token cannot be confused with a match.
        analyze::candidate_slices(input)
            .filter(|token| *token == self.candidate.as_bytes())
            .map(|token| {
                let start = base + (token.as_ptr().addr() - input.as_ptr().addr());
                let line = self.lines.partition_point(|offset| *offset <= start);
                SourceSpan {
                    start,
                    end: start + token.len(),
                    line,
                    column: start - self.lines[line - 1] + 1,
                }
            })
            .collect()
    }
}

pub(crate) struct Trace<'a> {
    candidate: &'a str,
    pub chain: Vec<Step>,
    origins: BTreeSet<Origin>,
}

/// Index owners once, even for a token repeated throughout a large variant map.
pub(crate) fn index_bindings(module: &mut Module) {
    let mut bindings = BTreeMap::new();
    for (name, indices) in &module.locals {
        for &index in indices {
            if module.units[index].matches.is_some() {
                // A destructuring declaration cannot be attributed to one local.
                bindings
                    .entry(index)
                    .and_modify(|binding| *binding = None)
                    .or_insert(Some(name));
            }
        }
    }
    for (index, binding) in bindings {
        if let Some(name) = binding {
            for span in module.units[index].matches.iter().flatten() {
                module.match_bindings.insert(*span, name.clone());
            }
        }
    }
    // Ordered member paths visit a parent before its more specific descendants.
    for ((name, path), unit) in &module.members {
        for span in unit.matches.iter().flatten() {
            module
                .match_bindings
                .insert(*span, format!("{name}.{}", path.join(".")));
        }
    }
}

impl Trace<'_> {
    fn record(&mut self, kind: OriginKind, binding: Option<String>, span: Option<SourceSpan>) {
        self.origins.insert(Origin {
            kind,
            chain: self.chain.clone(),
            binding,
            span,
        });
    }

    pub fn explicit(&mut self, kind: OriginKind, values: &[String]) {
        if values.iter().any(|token| token == self.candidate) {
            self.record(kind, None, None);
        }
    }

    pub fn file(&mut self, source: &str, processed: &[u8], candidates: &BTreeSet<String>) {
        if !candidates.contains(self.candidate) {
            return;
        }
        if source.as_bytes() != processed {
            // A template preprocessor may rewrite the file. Never print a guessed offset.
            self.record(OriginKind::WholeFile, None, None);
            return;
        }
        for span in Query::new(self.candidate, source).spans(processed, 0) {
            self.record(OriginKind::WholeFile, None, Some(span));
        }
    }

    pub fn unit(&mut self, module: &Module, unit: &Unit, index: Option<usize>, whole_file: bool) {
        let Some(spans) = &unit.matches else { return };
        let kind = if whole_file {
            OriginKind::WholeFile
        } else if index.is_some_and(|i| module.side_effects.contains(&i)) {
            OriginKind::SideEffect
        } else {
            OriginKind::Declaration
        };
        for &span in spans.iter() {
            let binding = module.match_bindings.get(&span).cloned();
            self.record(kind, binding, Some(span));
        }
    }
}

/// Analyze the selected entries for one candidate. All entries are included by
/// default. Unknown entry names and incomplete dynamic imports remain errors.
pub fn explain(
    config: &Config,
    root: &Path,
    candidate: &str,
    names: &[String],
) -> Result<Explanation> {
    ensure!(
        !candidate.is_empty() && !candidate.chars().any(char::is_whitespace),
        "provide one complete candidate without whitespace"
    );
    let root = dunce::canonicalize(root)?;
    let builder = builder(config, &root, Some(candidate))?;
    let mut entries = BTreeMap::new();
    let selected: BTreeSet<_> = if names.is_empty() {
        config.entries.keys().collect()
    } else {
        names.iter().collect()
    };
    for name in selected {
        let input = config
            .entries
            .get(name)
            .with_context(|| format!("unknown catalog entry {name:?}"))?;
        let mut trace = Trace {
            candidate,
            chain: vec![],
            origins: BTreeSet::new(),
        };
        let entry = builder
            .entry(input, Some(&mut trace))
            .with_context(|| format!("entry {name:?}"))?;
        debug_assert_eq!(
            entry.candidates.contains(candidate),
            !trace.origins.is_empty()
        );
        entries.insert(
            name.clone(),
            EntryExplanation {
                origins: trace.origins,
                diagnostics: entry.diagnostics,
                external: entry.external,
            },
        );
    }
    Ok(Explanation {
        candidate: candidate.into(),
        entries,
    })
}
