//! Export-aware declaration slicing. ASTs and arenas never escape a parse task.
use crate::explain::{Edge, Query, SourceSpan, index_bindings};
use anyhow::{Result, bail};
use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::{GetSpan, SourceType, Span};
use std::collections::{BTreeMap, BTreeSet};
use tailwindcss_oxide::extractor::{Extracted, Extractor};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dependency {
    pub specifier: String,
    pub export: String,
}

#[derive(Debug, Default, Clone)]
pub struct Unit {
    pub matches: Option<Box<[SourceSpan]>>,
    pub candidates: BTreeSet<String>,
    pub locals: BTreeSet<String>,
    pub dependencies: BTreeMap<Dependency, Edge>,
    pub notices: BTreeSet<(String, String)>,
}

#[derive(Debug, Clone)]
pub enum Export {
    Local(String),
    Unit(usize),
    Remote(Dependency),
}

#[derive(Debug, Default)]
pub struct Module {
    pub units: Vec<Unit>,
    pub locals: BTreeMap<String, Vec<usize>>,
    pub imports: BTreeMap<String, Dependency>,
    pub exports: BTreeMap<String, Export>,
    pub stars: Vec<String>,
    pub side_effects: Vec<usize>,
    pub side_imports: Vec<String>,
    pub commonjs: bool,
    pub members: BTreeMap<(String, Vec<String>), Unit>,
    pub complete_objects: BTreeSet<(String, Vec<String>)>,
    pub match_bindings: BTreeMap<SourceSpan, String>,
}

pub fn candidate_slices(source: &[u8]) -> impl Iterator<Item = &[u8]> {
    Extractor::new(source)
        .extract()
        .into_iter()
        .filter_map(|value| match value {
            Extracted::Candidate(bytes) => Some(bytes),
            _ => None,
        })
}

pub fn extract(source: impl AsRef<[u8]>) -> BTreeSet<String> {
    candidate_slices(source.as_ref())
        .filter_map(|bytes| std::str::from_utf8(bytes).ok().map(String::from))
        .collect()
}

struct Uses<'s> {
    scoping: &'s Scoping,
    unit: Unit,
    commonjs: bool,
}

// A deliberately narrow, side-effect-free selector. Anything more involved
// (destructuring, statements, computed properties, namespace escape) stays broad.
fn selected_dynamic_import<'a>(
    expr: &'a CallExpression<'a>,
    scoping: &Scoping,
) -> Option<(&'a ImportExpression<'a>, String)> {
    let Expression::StaticMemberExpression(member) = &expr.callee else {
        return None;
    };
    if member.property.name != "then"
        || member.optional
        || expr.optional
        || expr.arguments.len() != 1
    {
        return None;
    }
    let Expression::ImportExpression(import) = &member.object else {
        return None;
    };
    let Some(Argument::ArrowFunctionExpression(callback)) = expr.arguments.first() else {
        return None;
    };
    if !callback.expression
        || callback.r#async
        || callback.params.items.len() != 1
        || callback.params.rest.is_some()
    {
        return None;
    }
    let BindingPatternKind::BindingIdentifier(binding) = &callback.params.items[0].pattern.kind
    else {
        return None;
    };
    let [Statement::ExpressionStatement(statement)] = callback.body.statements.as_slice() else {
        return None;
    };
    let Expression::StaticMemberExpression(selected) = &statement.expression else {
        return None;
    };
    let Expression::Identifier(id) = &selected.object else {
        return None;
    };
    if selected.optional
        || id
            .reference_id
            .get()
            .and_then(|r| scoping.get_reference(r).symbol_id())
            != binding.symbol_id.get()
    {
        return None;
    }
    Some((import, selected.property.name.to_string()))
}

impl<'a> Visit<'a> for Uses<'_> {
    fn visit_static_member_expression(&mut self, expr: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(id) = &expr.object
            && id.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
            && (id.name == "exports" || (id.name == "module" && expr.property.name == "exports"))
        {
            self.commonjs = true;
        }
        walk::walk_static_member_expression(self, expr);
    }

    fn visit_computed_member_expression(&mut self, expr: &ComputedMemberExpression<'a>) {
        if let Expression::Identifier(id) = &expr.object
            && id.reference_id.get().is_some_and(|reference| {
                self.scoping.get_reference(reference).symbol_id().is_none()
            })
            && (id.name == "exports"
                || (id.name == "module"
                    && matches!(&expr.expression, Expression::StringLiteral(property) if property.value == "exports")))
        {
            self.commonjs = true;
        }
        walk::walk_computed_member_expression(self, expr);
    }

    fn visit_identifier_reference(&mut self, ident: &IdentifierReference<'a>) {
        let Some(reference_id) = ident.reference_id.get() else {
            return;
        };
        let reference = self.scoping.get_reference(reference_id);
        if reference.is_value()
            && let Some(symbol) = reference.symbol_id()
            && self.scoping.symbol_scope_id(symbol) == self.scoping.root_scope_id()
        {
            self.unit
                .locals
                .insert(self.scoping.symbol_name(symbol).to_owned());
        }
    }

    fn visit_import_expression(&mut self, expr: &ImportExpression<'a>) {
        match &expr.source {
            Expression::StringLiteral(source) => {
                self.unit.dependencies.insert(
                    Dependency {
                        specifier: source.value.to_string(),
                        export: "*".into(),
                    },
                    Edge::DynamicImport,
                );
            }
            _ => {
                self.unit.notices.insert((
                    "dynamic-import".into(),
                    "non-literal import() needs explicit entry.sources coverage".into(),
                ));
            }
        }
        walk::walk_import_expression(self, expr);
    }

    fn visit_call_expression(&mut self, expr: &CallExpression<'a>) {
        if let Some((import, export)) = selected_dynamic_import(expr, self.scoping)
            && let Expression::StringLiteral(source) = &import.source
        {
            self.unit.dependencies.insert(
                Dependency {
                    specifier: source.value.to_string(),
                    export,
                },
                Edge::DynamicImport,
            );
            // Preserve import options/attributes without walking the import a
            // second time and widening its selected export back to `*`.
            if let Some(options) = &import.options {
                self.visit_expression(options);
            }
            return;
        }
        if matches!(&expr.callee, Expression::Identifier(id) if id.name == "require" && id.reference_id.get().is_some_and(|r| self.scoping.get_reference(r).symbol_id().is_none()))
        {
            self.commonjs = true;
            match expr.arguments.first() {
                Some(Argument::StringLiteral(source)) => {
                    self.unit.dependencies.insert(
                        Dependency {
                            specifier: source.value.to_string(),
                            export: "*".into(),
                        },
                        Edge::Require,
                    );
                }
                _ => {
                    self.unit.notices.insert((
                        "dynamic-import".into(),
                        "non-literal require() needs explicit entry.sources coverage".into(),
                    ));
                }
            }
        }
        walk::walk_call_expression(self, expr);
    }

    fn visit_template_literal(&mut self, expr: &TemplateLiteral<'a>) {
        if !expr.expressions.is_empty() {
            self.unit.notices.insert(("dynamic-template".into(), "interpolated strings are not evaluated; provide complete dynamic candidates explicitly".into()));
        }
        walk::walk_template_literal(self, expr);
    }
}

fn name(export: &ModuleExportName<'_>) -> String {
    match export {
        ModuleExportName::IdentifierName(value) => value.name.to_string(),
        ModuleExportName::IdentifierReference(value) => value.name.to_string(),
        ModuleExportName::StringLiteral(value) => value.value.to_string(),
    }
}

struct Input<'a> {
    source: &'a str,
    comments: &'a [Span],
    query: Option<Query<'a>>,
}

fn make_unit(
    scoping: &Scoping,
    input: &Input<'_>,
    span: Span,
    visit: &dyn Fn(&mut Uses<'_>),
) -> (Unit, bool) {
    let mut uses = Uses {
        scoping,
        unit: Unit::default(),
        commonjs: false,
    };
    visit(&mut uses);
    let comments = input.comments;
    let mut text = input.source.as_bytes()[span.start as usize..span.end as usize].to_vec();
    let first_comment = comments.partition_point(|comment| comment.end <= span.start);
    for comment in comments[first_comment..]
        .iter()
        .take_while(|comment| comment.start < span.end)
    {
        let begin = comment.start.max(span.start);
        let end = comment.end.min(span.end);
        if begin < end {
            text[(begin - span.start) as usize..(end - span.start) as usize].fill(b' ');
        }
    }
    uses.unit.candidates = extract(&text);
    if let Some(query) = &input.query
        && uses.unit.candidates.contains(query.candidate)
    {
        uses.unit.matches = Some(query.spans(&text, span.start as usize).into_boxed_slice());
    }
    (uses.unit, uses.commonjs)
}

fn collect_members(
    local: &str,
    path: &[String],
    expr: &Expression<'_>,
    module: &mut Module,
    scoping: &Scoping,
    input: &Input<'_>,
) {
    let Expression::ObjectExpression(object) = expr.get_inner_expression() else {
        return;
    };
    // Spreads, computed keys, duplicate keys, and accessors require whole-object
    // analysis. A selected field must never silently omit possible alternatives.
    let mut keys = BTreeSet::new();
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            return;
        };
        if property.computed || property.method || property.kind != PropertyKind::Init {
            return;
        }
        let Some(key) = property.key.static_name() else {
            return;
        };
        if !keys.insert(key.to_string()) {
            return;
        }
    }
    module
        .complete_objects
        .insert((local.to_owned(), path.to_vec()));
    for property in &object.properties {
        let ObjectPropertyKind::ObjectProperty(property) = property else {
            unreachable!()
        };
        let mut next = path.to_vec();
        next.push(property.key.static_name().unwrap().to_string());
        let (unit, commonjs) = make_unit(scoping, input, property.span, &|uses| {
            uses.visit_object_property(property)
        });
        module.commonjs |= commonjs;
        module
            .members
            .insert((local.to_owned(), next.clone()), unit);
        collect_members(local, &next, &property.value, module, scoping, input);
    }
}

pub fn analyze(source: &str, source_type: SourceType, candidate: Option<&str>) -> Result<Module> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if !parsed.errors.is_empty() {
        bail!("JavaScript/TypeScript parse failed: {:?}", parsed.errors);
    }
    let semantic = SemanticBuilder::new().build(&parsed.program);
    if !semantic.errors.is_empty() {
        bail!("semantic analysis failed: {:?}", semantic.errors);
    }
    let scoping = semantic.semantic.scoping();
    let mut module = Module::default();
    let mut comments: Vec<_> = parsed
        .program
        .comments
        .iter()
        .map(|comment| comment.span)
        .collect();
    comments.sort_unstable_by_key(|span| span.start);
    let input = Input {
        source,
        comments: &comments,
        query: candidate.map(|token| Query::new(token, source)),
    };

    // Index declaration spans once. Scanning every root binding for each unit
    // becomes quadratic in large generated variant maps and barrel modules.
    // Small modules are cheaper to scan directly than to allocate and sort an index.
    let bindings = if scoping.iter_bindings_in(scoping.root_scope_id()).count() >= 64 {
        let mut bindings = Vec::new();
        for symbol in scoping.iter_bindings_in(scoping.root_scope_id()) {
            let name = scoping.symbol_name(symbol);
            bindings.push((scoping.symbol_span(symbol), name));
            for declaration in scoping.symbol_redeclarations(symbol) {
                bindings.push((declaration.span, name));
            }
        }
        bindings.sort_unstable_by_key(|(span, _)| span.start);
        Some(bindings)
    } else {
        None
    };

    // A single declarator is a unit so `export const A = ..., B = ...` can be sliced.
    let add_unit = |span: Span, visit: &dyn Fn(&mut Uses<'_>), module: &mut Module| {
        let (unit, commonjs) = make_unit(scoping, &input, span, visit);
        let index = module.units.len();
        if let Some(bindings) = &bindings {
            let first_binding = bindings.partition_point(|(binding, _)| binding.start < span.start);
            for (binding, name) in bindings[first_binding..]
                .iter()
                .take_while(|(binding, _)| binding.start < span.end)
            {
                if binding.end <= span.end {
                    let indices = module.locals.entry((*name).to_owned()).or_default();
                    if indices.last() != Some(&index) {
                        indices.push(index);
                    }
                }
            }
        } else {
            for symbol in scoping.iter_bindings_in(scoping.root_scope_id()) {
                let in_unit =
                    |binding: Span| binding.start >= span.start && binding.end <= span.end;
                if in_unit(scoping.symbol_span(symbol))
                    || scoping
                        .symbol_redeclarations(symbol)
                        .iter()
                        .any(|declaration| in_unit(declaration.span))
                {
                    module
                        .locals
                        .entry(scoping.symbol_name(symbol).to_owned())
                        .or_default()
                        .push(index);
                }
            }
        }
        module.commonjs |= commonjs;
        module.units.push(unit);
        index
    };

    for statement in &parsed.program.body {
        match statement {
            Statement::ImportDeclaration(import) => {
                if import.import_kind == ImportOrExportKind::Type {
                    continue;
                }
                if import
                    .specifiers
                    .as_ref()
                    .is_none_or(|items| items.is_empty())
                {
                    module.side_imports.push(import.source.value.to_string());
                }
                for specifier in import.specifiers.iter().flatten() {
                    let (local, imported) = match specifier {
                        ImportDeclarationSpecifier::ImportSpecifier(spec)
                            if spec.import_kind != ImportOrExportKind::Type =>
                        {
                            (spec.local.name.to_string(), name(&spec.imported))
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(spec) => {
                            (spec.local.name.to_string(), "default".into())
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(spec) => {
                            (spec.local.name.to_string(), "*".into())
                        }
                        _ => continue,
                    };
                    module.imports.insert(
                        local,
                        Dependency {
                            specifier: import.source.value.to_string(),
                            export: imported,
                        },
                    );
                }
            }
            Statement::ExportAllDeclaration(export)
                if export.export_kind != ImportOrExportKind::Type =>
            {
                if let Some(exported) = &export.exported {
                    module.exports.insert(
                        name(exported),
                        Export::Remote(Dependency {
                            specifier: export.source.value.to_string(),
                            export: "*".into(),
                        }),
                    );
                } else {
                    module.stars.push(export.source.value.to_string());
                }
            }
            Statement::ExportNamedDeclaration(export) => {
                if export.export_kind == ImportOrExportKind::Type {
                    continue;
                }
                if let Some(declaration) = &export.declaration {
                    let spans: Vec<Span> = match declaration {
                        Declaration::VariableDeclaration(decl) => {
                            decl.declarations.iter().map(GetSpan::span).collect()
                        }
                        Declaration::TSInterfaceDeclaration(_)
                        | Declaration::TSTypeAliasDeclaration(_) => continue,
                        _ => vec![declaration.span()],
                    };
                    for span in spans {
                        let index = if let Declaration::VariableDeclaration(decl) = declaration {
                            let declarator = decl
                                .declarations
                                .iter()
                                .find(|item| item.span == span)
                                .unwrap();
                            add_unit(
                                span,
                                &|uses| uses.visit_variable_declarator(declarator),
                                &mut module,
                            )
                        } else {
                            add_unit(
                                span,
                                &|uses| uses.visit_declaration(declaration),
                                &mut module,
                            )
                        };
                        for (local, _) in module
                            .locals
                            .iter()
                            .filter(|(_, units)| units.contains(&index))
                        {
                            module
                                .exports
                                .insert(local.clone(), Export::Local(local.clone()));
                        }
                    }
                }
                for spec in &export.specifiers {
                    if spec.export_kind == ImportOrExportKind::Type {
                        continue;
                    }
                    let target = if let Some(source) = &export.source {
                        Export::Remote(Dependency {
                            specifier: source.value.to_string(),
                            export: name(&spec.local),
                        })
                    } else {
                        Export::Local(name(&spec.local))
                    };
                    module.exports.insert(name(&spec.exported), target);
                }
            }
            Statement::ExportDefaultDeclaration(export) => {
                let index = add_unit(
                    export.span,
                    &|uses| uses.visit_export_default_declaration(export),
                    &mut module,
                );
                module.exports.insert("default".into(), Export::Unit(index));
            }
            Statement::VariableDeclaration(decl) => {
                for declarator in &decl.declarations {
                    add_unit(
                        declarator.span,
                        &|uses| uses.visit_variable_declarator(declarator),
                        &mut module,
                    );
                }
            }
            Statement::TSInterfaceDeclaration(_)
            | Statement::TSTypeAliasDeclaration(_)
            | Statement::ExportAllDeclaration(_) => {}
            _ => {
                let index = add_unit(
                    statement.span(),
                    &|uses| uses.visit_statement(statement),
                    &mut module,
                );
                if !matches!(
                    statement,
                    Statement::FunctionDeclaration(_) | Statement::ClassDeclaration(_)
                ) {
                    module.side_effects.push(index);
                }
            }
        }
    }
    for statement in &parsed.program.body {
        let declaration = match statement {
            Statement::VariableDeclaration(declaration) => Some(declaration.as_ref()),
            Statement::ExportNamedDeclaration(export) => match &export.declaration {
                Some(Declaration::VariableDeclaration(declaration)) => Some(declaration.as_ref()),
                _ => None,
            },
            _ => None,
        };
        for declarator in declaration
            .into_iter()
            .flat_map(|declaration| &declaration.declarations)
        {
            if let BindingPatternKind::BindingIdentifier(binding) = &declarator.id.kind
                && module
                    .locals
                    .get(binding.name.as_str())
                    .is_some_and(|units| units.len() == 1)
                && let Some(initializer) = &declarator.init
            {
                collect_members(
                    binding.name.as_str(),
                    &[],
                    initializer,
                    &mut module,
                    scoping,
                    &input,
                );
            }
        }
    }
    if input.query.is_some() {
        index_bindings(&mut module);
    }
    Ok(module)
}
