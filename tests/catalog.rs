use std::{collections::BTreeMap, fs};
use tailpack::{Config, Entry, build};
use tempfile::TempDir;

fn fixture(files: &[(&str, &str)]) -> TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (name, content) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    directory
}

fn config(path: &str, exports: &[&str]) -> Config {
    Config {
        version: 1,
        root: ".".into(),
        entries: BTreeMap::from([(
            "selected".into(),
            Entry {
                path: path.into(),
                exports: exports.iter().map(|name| (*name).into()).collect(),
                candidates: vec![],
                sources: vec![],
            },
        )]),
        resolve: Default::default(),
        candidates: vec![],
    }
}

#[test]
fn scans_framework_templates_as_entries_imports_and_explicit_sources() {
    let files = fixture(&[
        (
            "registry.ts",
            "export { default as Hero } from './Hero'; export { default as Unused } from './Unused.astro'",
        ),
        (
            "Hero.astro",
            "<section class:list={['bg-sky-500', { 'md:px-12': wide }]} />",
        ),
        ("Badge.svelte", "<span class:underline={active} />"),
        (
            "Card.vue",
            "<template lang=\"pug\">\n.rounded-xl.font-bold Example\n</template>",
        ),
        ("Unused.astro", "<aside class='p-96' />"),
    ]);
    let mut cfg = config("registry.ts", &["Hero"]);
    cfg.entries.get_mut("selected").unwrap().sources = vec!["Badge.svelte".into()];
    cfg.entries.insert(
        "card".into(),
        config("Card.vue", &["*"])
            .entries
            .remove("selected")
            .unwrap(),
    );
    let catalog = build(&cfg, files.path()).unwrap();
    let selected = &catalog.entries["selected"];
    for class in ["bg-sky-500", "md:px-12", "underline"] {
        assert!(selected.candidates.contains(class), "missing {class}");
    }
    assert!(!selected.candidates.contains("p-96"));
    assert!(!selected.candidates.contains("rounded-xl"));
    assert!(selected.sources.contains("Hero.astro"));
    assert!(selected.sources.contains("Badge.svelte"));
    let card = &catalog.entries["card"];
    assert!(card.sources.contains("Card.vue"));
    assert!(card.candidates.contains("rounded-xl"));
    assert!(card.candidates.contains("font-bold"));
}

#[test]
fn follows_named_reexports_without_scanning_unused_barrel_siblings() {
    let files = fixture(&[
        (
            "entry.tsx",
            "import { Button } from './index'; export const Page = () => <Button className='mt-7' />;",
        ),
        (
            "index.ts",
            "export { Button } from './button'; export { Unused } from './unused';",
        ),
        (
            "button.tsx",
            "export const Button = () => <button className='rounded-xl'/>;",
        ),
        (
            "unused.tsx",
            "export const Unused = () => <div className='grid-cols-17'/>;",
        ),
    ]);
    let catalog = build(&config("entry.tsx", &["Page"]), files.path()).unwrap();
    let entry = &catalog.entries["selected"];
    assert!(entry.candidates.contains("rounded-xl"));
    assert!(entry.candidates.contains("mt-7"));
    assert!(!entry.candidates.contains("grid-cols-17"));
    assert!(!entry.sources.contains("unused.tsx"));
}

#[test]
fn slices_individual_declarators_and_reachable_helpers() {
    let files = fixture(&[(
        "entry.tsx",
        "const helper = 'p-11'; export const Good = () => <div className={helper}/>, Bad = () => <div className='m-72'/>;",
    )]);
    let catalog = build(&config("entry.tsx", &["Good"]), files.path()).unwrap();
    let candidates = &catalog.entries["selected"].candidates;
    assert!(candidates.contains("p-11"));
    assert!(!candidates.contains("m-72"));
}

#[test]
fn redeclared_bindings_keep_all_possible_class_values() {
    let files = fixture(&[(
        "entry.js",
        "var style = 'p-7'; var style = 'p-9'; export const View = () => style;",
    )]);
    let catalog = build(&config("entry.js", &["View"]), files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("p-7"));
    assert!(catalog.entries["selected"].candidates.contains("p-9"));
}

#[test]
fn comments_and_strings_mentioning_commonjs_do_not_expand_exports() {
    let files = fixture(&[(
        "entry.ts",
        "// module.exports\nexport const A = 'p-7'; export const B = 'exports.foo p-9';",
    )]);
    let catalog = build(&config("entry.ts", &["A"]), files.path()).unwrap();
    assert!(!catalog.entries["selected"].candidates.contains("p-9"));
    assert!(catalog.entries["selected"].diagnostics.is_empty());
}

#[test]
fn handles_default_exports_local_aliases_and_import_aliases() {
    let files = fixture(&[
        (
            "entry.tsx",
            "import { Card as Tile } from './barrel'; const Local = () => <Tile/>; export { Local as default };",
        ),
        ("barrel.ts", "export { default as Card } from './card';"),
        (
            "card.tsx",
            "export default function Card(){ return <div className='aspect-square'/>; }",
        ),
    ]);
    let catalog = build(&config("entry.tsx", &["default"]), files.path()).unwrap();
    assert!(
        catalog.entries["selected"]
            .candidates
            .contains("aspect-square")
    );
}

#[test]
fn ignores_type_imports_and_shadowed_identifiers() {
    let files = fixture(&[(
        "entry.tsx",
        "import type { Props } from './missing'; import { Button } from './also-missing'; export function Page(Button: Props){ return <Button className='p-3'/>; }",
    )]);
    let catalog = build(&config("entry.tsx", &["Page"]), files.path()).unwrap();
    assert_eq!(catalog.entries["selected"].sources.len(), 1);
    assert!(catalog.entries["selected"].candidates.contains("p-3"));
}

#[test]
fn ignores_plain_imports_used_only_in_type_positions() {
    let files = fixture(&[(
        "entry.tsx",
        "import { Props, Value } from './not-runtime'; export const View = (props: Props): typeof Value => <div className='p-3'/>;",
    )]);
    let catalog = build(&config("entry.tsx", &["View"]), files.path()).unwrap();
    assert_eq!(catalog.entries["selected"].sources.len(), 1);
}

#[test]
fn overlapping_aliases_prefer_the_most_specific_key() {
    let files = fixture(&[
        ("entry.ts", "export { Button } from 'ui/special';"),
        ("specific.ts", "export const Button = 'p-9';"),
        ("generic/other.ts", "export const Other = 'p-11';"),
    ]);
    let mut configuration = config("entry.ts", &["Button"]);
    configuration
        .resolve
        .aliases
        .insert("ui".into(), "generic".into());
    configuration
        .resolve
        .aliases
        .insert("ui/special$".into(), "specific.ts".into());
    assert!(
        build(&configuration, files.path()).unwrap().entries["selected"]
            .candidates
            .contains("p-9")
    );
}

#[test]
fn keeps_cva_and_conditional_interactive_states() {
    let files = fixture(&[(
        "entry.tsx",
        "const variants = { open: 'opacity-100', closed: 'opacity-0', error: 'border-red-500' }; export const Panel = ({ state }) => <div className={variants[state]}/>;",
    )]);
    let catalog = build(&config("entry.tsx", &["Panel"]), files.path()).unwrap();
    for candidate in ["opacity-100", "opacity-0", "border-red-500"] {
        assert!(catalog.entries["selected"].candidates.contains(candidate));
    }
}

#[test]
fn extracts_arbitrary_values_variants_and_v3_important_syntax() {
    let files = fixture(&[(
        "entry.tsx",
        r#"export const View = () => <div className="!mt-0 dark:md:hover:bg-primary/50 @lg/content:text-2xl [&>a]:underline grid-cols-[1fr_2fr] before:content-['a_b]']"/>;"#,
    )]);
    let catalog = build(&config("entry.tsx", &["View"]), files.path()).unwrap();
    for candidate in [
        "!mt-0",
        "dark:md:hover:bg-primary/50",
        "@lg/content:text-2xl",
        "[&>a]:underline",
        "grid-cols-[1fr_2fr]",
    ] {
        assert!(
            catalog.entries["selected"].candidates.contains(candidate),
            "missing {candidate}"
        );
    }
}

#[test]
fn comments_do_not_safelist_examples() {
    let files = fixture(&[(
        "entry.tsx",
        "export function View(){ /* bg-fuchsia-950 */ return <div className='p-3'/>; }",
    )]);
    let catalog = build(&config("entry.tsx", &["View"]), files.path()).unwrap();
    assert!(
        !catalog.entries["selected"]
            .candidates
            .contains("bg-fuchsia-950")
    );
}

#[test]
fn follows_static_dynamic_imports_and_commonjs_conservatively() {
    let files = fixture(&[
        (
            "entry.ts",
            "export const Lazy = () => import('./legacy.cjs');",
        ),
        (
            "legacy.cjs",
            "const Button = require('./button'); module.exports = Button;",
        ),
        ("button.js", "exports.Button = () => 'bg-indigo-500';"),
    ]);
    let catalog = build(&config("entry.ts", &["Lazy"]), files.path()).unwrap();
    assert!(
        catalog.entries["selected"]
            .candidates
            .contains("bg-indigo-500")
    );
    assert!(
        catalog.entries["selected"]
            .diagnostics
            .iter()
            .any(|notice| notice.code == "commonjs-fallback")
    );
}

#[test]
fn narrows_simple_lazy_import_selectors_and_preserves_side_effects() {
    let files = fixture(&[
        (
            "entry.ts",
            "export const Lazy = () => import('./views').then(module => module.Card);",
        ),
        (
            "views.ts",
            "import './initialize'; export { Card } from './card'; export { Unused } from './unused';",
        ),
        ("card.ts", "export const Card = 'p-7 hover:p-9';"),
        ("unused.ts", "export const Unused = 'm-72';"),
        ("initialize.ts", "register('opacity-80');"),
    ]);
    let catalog = build(&config("entry.ts", &["Lazy"]), files.path()).unwrap();
    let entry = &catalog.entries["selected"];
    assert!(entry.candidates.contains("p-7"));
    assert!(entry.candidates.contains("hover:p-9"));
    assert!(entry.candidates.contains("opacity-80"));
    assert!(!entry.candidates.contains("m-72"));
    assert!(!entry.sources.contains("unused.ts"));
}

#[test]
fn complex_lazy_callbacks_keep_every_possible_export() {
    for callback in [
        "m => choose(m)",
        "m => m[selection]",
        "m => { register(m.Other); return m.Card; }",
        "m => m.Card || m.Other",
    ] {
        let files = fixture(&[
            (
                "entry.ts",
                &format!("export const Lazy = () => import('./views').then({callback});"),
            ),
            (
                "views.ts",
                "export const Card = 'p-7'; export const Other = 'm-72';",
            ),
        ]);
        let catalog = build(&config("entry.ts", &["Lazy"]), files.path()).unwrap();
        assert!(
            catalog.entries["selected"].candidates.contains("m-72"),
            "{callback}"
        );
    }
}

#[test]
fn selects_nested_object_members_through_reexports_without_sibling_dependencies() {
    let files = fixture(&[
        (
            "entry.ts",
            "export { choices as variants } from './config';",
        ),
        (
            "config.ts",
            "import { Grid } from './grid'; import { Slider } from './slider'; export const choices = { grid: { component: Grid, classes: 'gap-7' }, slider: { component: Slider } } satisfies Record<string, unknown>; register('opacity-90');",
        ),
        ("grid.ts", "export const Grid = 'grid-cols-3';"),
        ("slider.ts", "export const Slider = 'translate-x-72';"),
    ]);
    let catalog = build(&config("entry.ts", &["/variants/grid"]), files.path()).unwrap();
    let entry = &catalog.entries["selected"];
    assert!(entry.candidates.contains("grid-cols-3"));
    assert!(entry.candidates.contains("gap-7"));
    assert!(entry.candidates.contains("opacity-90"));
    assert!(!entry.candidates.contains("translate-x-72"));
    assert!(!entry.sources.contains("slider.ts"));
    assert!(build(&config("entry.ts", &["/variants/typo"]), files.path()).is_err());
}

#[test]
fn member_selectors_escape_keys_and_keep_spreads_computed_keys_and_mutations_safe() {
    let files = fixture(&[(
        "entry.ts",
        "export const choices = { 'a/b': { '~key': 'p-7' }, other: 'm-72' }; choices['a/b'] = { '~key': 'p-9' }; export const spread = { ...dynamic, chosen: 'p-11', other: 'm-80' }; export const computed = { [key]: 'm-96', chosen: 'p-5' };",
    )]);
    let catalog = build(
        &config(
            "entry.ts",
            &["/choices/a~1b/~0key", "/spread/chosen", "/computed/chosen"],
        ),
        files.path(),
    )
    .unwrap();
    let entry = &catalog.entries["selected"];
    for candidate in ["p-7", "p-9", "m-72", "p-11", "m-80", "m-96", "p-5"] {
        assert!(entry.candidates.contains(candidate), "{candidate}");
    }
    assert!(
        entry
            .diagnostics
            .iter()
            .any(|notice| notice.code == "property-fallback")
    );
    assert!(build(&config("entry.ts", &["/choices/a~2b"]), files.path()).is_err());
}

#[test]
fn selects_members_through_namespace_exports_and_preserves_exact_export_names() {
    let files = fixture(&[
        ("entry.ts", "export * as ui from './views';"),
        (
            "views.ts",
            "const a = { selected: 'p-7', other: 'm-72' }; export { a as Card }; export const Other = 'm-80'; const literal = 'p-9'; export { literal as '/literal' };",
        ),
    ]);
    let catalog = build(&config("entry.ts", &["/ui/Card/selected"]), files.path()).unwrap();
    let entry = &catalog.entries["selected"];
    assert!(entry.candidates.contains("p-7"));
    assert!(!entry.candidates.contains("m-72"));
    assert!(!entry.candidates.contains("m-80"));
    let catalog = build(&config("views.ts", &["/literal"]), files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("p-9"));
}

#[test]
fn externally_supplied_exports_do_not_hide_other_exports_or_namespaces() {
    let files = fixture(&[
        (
            "entry.ts",
            "import { dynamicStyles, helper } from './styles'; export const Page = () => [dynamicStyles(), helper()];",
        ),
        (
            "namespace.ts",
            "import * as styles from './styles'; export const Page = () => styles;",
        ),
        (
            "styles.ts",
            "export const dynamicStyles = () => 'm-72'; export const helper = () => 'p-7';",
        ),
    ]);
    let mut configuration = config("entry.ts", &["Page"]);
    configuration
        .resolve
        .external_exports
        .insert("./styles".into(), vec!["dynamicStyles".into()]);
    let catalog = build(&configuration, files.path()).unwrap();
    let entry = &catalog.entries["selected"];
    assert!(entry.candidates.contains("p-7"));
    assert!(!entry.candidates.contains("m-72"));
    assert!(entry.external.contains("./styles#dynamicStyles"));
    configuration.entries.get_mut("selected").unwrap().path = "namespace.ts".into();
    let catalog = build(&configuration, files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("m-72"));
}

#[test]
fn externally_supplied_exports_match_resolved_root_relative_paths() {
    let files = fixture(&[
        (
            "entry.ts",
            "import { hero } from './routers/hero'; import { group } from './routers/nested/group'; export const Page = () => [hero(), group()];",
        ),
        (
            "routers/hero.ts",
            "import { gradients, helper } from './utils'; export const hero = () => [gradients('a'), helper()];",
        ),
        (
            "routers/nested/group.ts",
            "import { gradients } from '../utils/gradients'; export const group = () => gradients('b');",
        ),
        (
            "routers/utils/index.ts",
            "export * from './gradients'; export const helper = () => 'p-7';",
        ),
        (
            "routers/utils/gradients.ts",
            "export const gradients = (key) => ({ a: 'from-red-500', b: 'from-blue-500' })[key];",
        ),
    ]);
    let mut configuration = config("entry.ts", &["Page"]);
    configuration.resolve.external_exports.insert(
        "routers/utils/gradients.ts".into(),
        vec!["gradients".into()],
    );
    let catalog = build(&configuration, files.path()).unwrap();
    let entry = &catalog.entries["selected"];
    assert!(entry.candidates.contains("p-7"));
    assert!(!entry.candidates.contains("from-red-500"));
    assert!(!entry.candidates.contains("from-blue-500"));
    assert!(
        entry
            .external
            .contains("routers/utils/gradients.ts#gradients")
    );
}

#[test]
fn nonliteral_dynamic_import_requires_explicit_sources_and_traces_their_imports() {
    let files = fixture(&[
        ("entry.ts", "export const Lazy = (name) => import(name);"),
        (
            "lazy/view.tsx",
            "import { Button } from '../button'; export const View = () => <Button/>;",
        ),
        (
            "button.tsx",
            "export const Button = () => <button className='font-semibold'/>;",
        ),
    ]);
    let mut configuration = config("entry.ts", &["Lazy"]);
    assert!(
        build(&configuration, files.path())
            .unwrap_err()
            .to_string()
            .contains("entry")
    );
    configuration
        .entries
        .get_mut("selected")
        .unwrap()
        .sources
        .push("lazy/*.tsx".into());
    let catalog = build(&configuration, files.path()).unwrap();
    assert!(
        catalog.entries["selected"]
            .candidates
            .contains("font-semibold")
    );
}

#[test]
fn namespace_imports_and_export_stars_preserve_candidates() {
    let files = fixture(&[
        (
            "entry.tsx",
            "import * as UI from './barrel'; export const Page = () => <UI.Button/>;",
        ),
        (
            "barrel.ts",
            "export * from './button'; export * from './other';",
        ),
        (
            "button.tsx",
            "export const Button = () => <div className='p-5'/>;",
        ),
        (
            "other.tsx",
            "export const Other = () => <div className='p-9'/>;",
        ),
    ]);
    let catalog = build(&config("entry.tsx", &["Page"]), files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("p-5"));
    assert!(catalog.entries["selected"].candidates.contains("p-9"));
}

#[test]
fn handles_named_export_star_cycles_and_repeated_dependencies() {
    let files = fixture(&[
        ("a.ts", "export * from './b'; export const A = () => 'p-7';"),
        ("b.ts", "export * from './a'; export const B = () => 'p-8';"),
        (
            "entry.ts",
            "import { A, B } from './a'; export const Page = () => [A(), B()];",
        ),
    ]);
    let catalog = build(&config("entry.ts", &["Page"]), files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("p-7"));
    assert!(catalog.entries["selected"].candidates.contains("p-8"));
    assert!(build(&config("a.ts", &["Missing"]), files.path()).is_err());
}

#[test]
fn tracks_asset_side_imports_without_scanning_css_as_source() {
    let files = fixture(&[
        (
            "entry.tsx",
            "import './base.css'; import logo from './logo.svg'; export const View = () => <img src={logo} className='w-8'/>;",
        ),
        ("base.css", ".bg-rose-500 { color: red; }"),
        ("logo.svg", "<svg/>"),
    ]);
    let catalog = build(&config("entry.tsx", &["View"]), files.path()).unwrap();
    assert!(catalog.entries["selected"].assets.contains("base.css"));
    assert!(catalog.entries["selected"].assets.contains("logo.svg"));
    assert!(
        !catalog.entries["selected"]
            .candidates
            .contains("bg-rose-500")
    );
}

#[test]
fn supports_aliases_tsconfig_paths_and_explicit_external_modules() {
    let files = fixture(&[
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"baseUrl":".","paths":{"@ui/*":["src/*"]}}}"#,
        ),
        (
            "entry.tsx",
            "import React from 'react'; import { Button } from '@ui/button'; import { theme } from '#theme'; export const View = () => React.createElement(Button, { className: theme });",
        ),
        (
            "src/button.tsx",
            "export const Button = () => <div className='p-8'/>;",
        ),
        ("theme.ts", "export const theme = 'bg-black';"),
    ]);
    let mut configuration = config("entry.tsx", &["View"]);
    configuration.resolve.tsconfig = Some("tsconfig.json".into());
    configuration
        .resolve
        .aliases
        .insert("#theme".into(), "theme.ts".into());
    configuration.resolve.external = vec!["react".into()];
    let catalog = build(&configuration, files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("bg-black"));
    assert!(catalog.entries["selected"].candidates.contains("p-8"));
    assert!(catalog.entries["selected"].external.contains("react"));
}

#[test]
fn uses_package_exports_conditions() {
    let files = fixture(&[
        ("entry.ts", "export { Button } from 'ui/button';"),
        (
            "node_modules/ui/package.json",
            r#"{"name":"ui","exports":{"./button":{"import":"./button.js","default":"./fallback.js"}}}"#,
        ),
        (
            "node_modules/ui/button.js",
            "export const Button = () => 'rounded-3xl';",
        ),
        (
            "node_modules/ui/fallback.js",
            "export const Button = () => 'rounded-none';",
        ),
    ]);
    let catalog = build(&config("entry.ts", &["Button"]), files.path()).unwrap();
    assert!(
        catalog.entries["selected"]
            .candidates
            .contains("rounded-3xl")
    );
    assert!(
        !catalog.entries["selected"]
            .candidates
            .contains("rounded-none")
    );
}

#[cfg(unix)]
#[test]
fn follows_symlinked_workspace_packages() {
    let files = fixture(&[
        ("entry.ts", "export { Button } from 'ui';"),
        (
            "packages/ui/package.json",
            r#"{"name":"ui","exports":"./index.ts"}"#,
        ),
        (
            "packages/ui/index.ts",
            "export const Button = 'rounded-2xl';",
        ),
    ]);
    fs::create_dir_all(files.path().join("node_modules")).unwrap();
    std::os::unix::fs::symlink(
        files.path().join("packages/ui"),
        files.path().join("node_modules/ui"),
    )
    .unwrap();
    let catalog = build(&config("entry.ts", &["Button"]), files.path()).unwrap();
    assert!(
        catalog.entries["selected"]
            .candidates
            .contains("rounded-2xl")
    );
    assert!(
        catalog.entries["selected"]
            .sources
            .contains("packages/ui/index.ts")
    );
}

#[test]
fn source_root_overrides_cover_relative_dependencies_and_entry_roots() {
    let files = fixture(&[
        ("shared/entry.ts", "export { Button } from './button';"),
        ("shared/button.ts", "export const Button = 'p-7';"),
        ("project/button.ts", "export const Button = 'p-9';"),
    ]);
    let mut configuration = config("shared/entry.ts", &["Button"]);
    configuration
        .resolve
        .overrides
        .push(tailpack::config::SourceOverride {
            from: "shared".into(),
            to: "project".into(),
            ..Default::default()
        });
    let catalog = build(&configuration, files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("p-9"));
    assert!(!catalog.entries["selected"].candidates.contains("p-7"));
    configuration.entries.get_mut("selected").unwrap().path = "shared/button.ts".into();
    assert!(
        build(&configuration, files.path()).unwrap().entries["selected"]
            .sources
            .contains("project/button.ts")
    );
}

#[test]
fn importer_scoped_overrides_allow_project_components_to_extend_shared_sources() {
    let files = fixture(&[
        ("shared/entry.ts", "export { Button } from './button';"),
        ("shared/button.ts", "export const Button = 'p-7';"),
        (
            "project/button.ts",
            "import { Button as Base } from '../shared/button'; export const Button = [Base, 'p-9'];",
        ),
        (
            "shared/button_internal.ts",
            "export { Button } from './button';",
        ),
    ]);
    let mut configuration = config("shared/entry.ts", &["Button"]);
    configuration
        .resolve
        .overrides
        .push(tailpack::config::SourceOverride {
            from: "shared".into(),
            to: "project".into(),
            imported_from: Some("shared".into()),
            exclude_importers: vec!["**/*_internal.*".into()],
        });
    let catalog = build(&configuration, files.path()).unwrap();
    let selected = &catalog.entries["selected"];
    assert!(selected.candidates.contains("p-7"));
    assert!(selected.candidates.contains("p-9"));
    assert!(selected.sources.contains("project/button.ts"));

    configuration.entries.get_mut("selected").unwrap().path = "shared/button_internal.ts".into();
    let catalog = build(&configuration, files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("p-7"));
    assert!(
        !catalog.entries["selected"]
            .sources
            .contains("project/button.ts")
    );

    configuration.resolve.overrides[0].exclude_importers = vec!["[".into()];
    assert!(
        configuration
            .validate()
            .unwrap_err()
            .to_string()
            .contains("importer glob")
    );
}

#[test]
fn unions_explicit_candidates_and_reports_dynamic_templates() {
    let files = fixture(&[(
        "entry.ts",
        "export const theme = (color) => `bg-${color}-500`;",
    )]);
    let mut configuration = config("entry.ts", &["theme"]);
    configuration.candidates.push("block".into());
    configuration
        .entries
        .get_mut("selected")
        .unwrap()
        .candidates
        .push("bg-red-500".into());
    let catalog = build(&configuration, files.path()).unwrap();
    let selected = catalog.select(["selected"]).unwrap();
    assert!(selected.contains("bg-red-500"));
    assert!(selected.contains("block"));
    assert!(
        catalog.entries["selected"]
            .diagnostics
            .iter()
            .any(|notice| notice.code == "dynamic-template")
    );
    assert!(catalog.select(["missing"]).is_err());
}

#[test]
fn rejects_parse_errors_unresolved_imports_and_missing_named_exports() {
    let files = fixture(&[
        ("broken.tsx", "export const Broken = <div"),
        ("unresolved.ts", "export { A } from './missing';"),
        ("missing.ts", "export const B = 'p-7';"),
        ("wrong.ts", "export { A } from './missing';"),
    ]);
    for (file, export) in [
        ("broken.tsx", "Broken"),
        ("unresolved.ts", "A"),
        ("missing.ts", "A"),
        ("wrong.ts", "A"),
    ] {
        assert!(
            build(&config(file, &[export]), files.path()).is_err(),
            "should reject {file}"
        );
    }
}

#[test]
fn unmatched_globs_and_unknown_config_fields_fail() {
    let files = fixture(&[("entry.ts", "export const A = 'p-7';")]);
    let mut configuration = config("entry.ts", &["A"]);
    configuration
        .entries
        .get_mut("selected")
        .unwrap()
        .sources
        .push("missing/*.tsx".into());
    assert!(build(&configuration, files.path()).is_err());
    fs::write(
        files.path().join("config.json"),
        r#"{"entries":{},"typo":true}"#,
    )
    .unwrap();
    assert!(Config::load(&files.path().join("config.json")).is_err());
}

#[test]
fn rejects_multiline_explicit_candidates_and_default_through_export_star() {
    let files = fixture(&[
        ("entry.ts", "export * from './other';"),
        ("other.ts", "export default 'p-7'; export const A = 'p-9';"),
    ]);
    assert!(build(&config("entry.ts", &["default"]), files.path()).is_err());
    let mut configuration = config("other.ts", &["A"]);
    configuration.candidates.push("p-7\np-9".into());
    assert!(build(&configuration, files.path()).is_err());
}

#[test]
fn output_is_deterministic_parallel_portable_and_changes_with_source_content() {
    let input = [(
        "entry.ts",
        "export const A = 'p-7'; export const B = 'p-8';",
    )];
    let first = fixture(&input);
    let second = fixture(&input);
    let mut configuration = config("entry.ts", &["A"]);
    configuration.entries.insert(
        "other".into(),
        Entry {
            path: "entry.ts".into(),
            exports: vec!["B".into()],
            candidates: vec![],
            sources: vec![],
        },
    );
    let serial = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .build()
        .unwrap()
        .install(|| build(&configuration, first.path()).unwrap());
    let parallel = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap()
        .install(|| build(&configuration, second.path()).unwrap());
    assert_eq!(
        serde_json::to_string(&serial).unwrap(),
        serde_json::to_string(&parallel).unwrap()
    );
    fs::write(
        first.path().join("entry.ts"),
        "export const A = 'p-9'; export const B = 'p-8';",
    )
    .unwrap();
    assert_ne!(
        serial.fingerprint,
        build(&configuration, first.path()).unwrap().fingerprint
    );
    assert!(
        !serde_json::to_string(&serial)
            .unwrap()
            .contains(first.path().to_str().unwrap())
    );
}

#[test]
fn config_paths_are_relative_to_the_config_not_the_process() {
    let files = fixture(&[
        ("project/src/entry.ts", "export const A = 'p-11';"),
        (
            "project/catalog.json",
            r#"{"entries":{"a":{"path":"src/entry.ts","exports":["A"]}}}"#,
        ),
    ]);
    let (configuration, root) = Config::load(&files.path().join("project/catalog.json")).unwrap();
    assert!(
        build(&configuration, &root).unwrap().entries["a"]
            .candidates
            .contains("p-11")
    );
}

#[test]
fn resolution_cache_distinguishes_same_directory_importers_and_override_exclusions() {
    let files = fixture(&[
        ("shared/normal.ts", "export { Button } from './button';"),
        (
            "shared/view_internal.ts",
            "export { Button } from './button';",
        ),
        ("shared/button.ts", "export const Button = 'p-7';"),
        ("project/button.ts", "export const Button = 'p-9';"),
    ]);
    let mut configuration = config("shared/normal.ts", &["Button"]);
    let mut internal = configuration.entries["selected"].clone();
    internal.path = "shared/view_internal.ts".into();
    configuration.entries.insert("internal".into(), internal);
    configuration
        .resolve
        .overrides
        .push(tailpack::config::SourceOverride {
            from: "shared".into(),
            to: "project".into(),
            imported_from: Some("shared".into()),
            exclude_importers: vec!["**/*_internal.*".into()],
        });
    let catalog = build(&configuration, files.path()).unwrap();
    assert!(catalog.entries["selected"].candidates.contains("p-9"));
    assert!(!catalog.entries["selected"].candidates.contains("p-7"));
    assert!(catalog.entries["internal"].candidates.contains("p-7"));
    assert!(!catalog.entries["internal"].candidates.contains("p-9"));
}

#[test]
fn build_caches_refresh_sources_package_metadata_and_resolution_between_builds() {
    let files = fixture(&[
        ("entry.ts", "export { Button } from 'ui';"),
        (
            "node_modules/ui/package.json",
            r#"{"exports":"./first.ts","version":"1"}"#,
        ),
        ("node_modules/ui/first.ts", "export const Button = 'p-7';"),
        ("node_modules/ui/second.ts", "export const Button = 'p-9';"),
    ]);
    let configuration = config("entry.ts", &["Button"]);
    let first = build(&configuration, files.path()).unwrap();
    let package = files.path().join("node_modules/ui/package.json");
    fs::write(&package, r#"{"exports":"./first.ts","version":"2"}"#).unwrap();
    let metadata = build(&configuration, files.path()).unwrap();
    assert_ne!(first.fingerprint, metadata.fingerprint);
    assert_eq!(
        first.entries["selected"].candidates,
        metadata.entries["selected"].candidates
    );
    fs::write(&package, r#"{"exports":"./second.ts","version":"2"}"#).unwrap();
    let resolved = build(&configuration, files.path()).unwrap();
    assert!(resolved.entries["selected"].candidates.contains("p-9"));
    assert!(!resolved.entries["selected"].candidates.contains("p-7"));
    fs::write(
        files.path().join("node_modules/ui/second.ts"),
        "export const Button = 'p-11';",
    )
    .unwrap();
    let edited = build(&configuration, files.path()).unwrap();
    assert!(edited.entries["selected"].candidates.contains("p-11"));
    assert!(!edited.entries["selected"].candidates.contains("p-9"));
}

#[test]
fn unused_override_sources_still_do_not_require_existing_directories() {
    let files = fixture(&[("entry.ts", "export const Button = 'p-7';")]);
    let mut configuration = config("entry.ts", &["Button"]);
    configuration
        .resolve
        .overrides
        .push(tailpack::config::SourceOverride {
            from: "missing".into(),
            to: "also-missing".into(),
            imported_from: Some("unused".into()),
            ..Default::default()
        });
    assert!(
        build(&configuration, files.path()).unwrap().entries["selected"]
            .candidates
            .contains("p-7")
    );
}

#[test]
fn imported_json_class_maps_are_included() {
    let files = fixture(&[
        (
            "entry.ts",
            "import themes from './themes.json'; export const theme = (key) => themes[key];",
        ),
        (
            "themes.json",
            r#"{"primary":"bg-blue-500","muted":"bg-slate-200"}"#,
        ),
    ]);
    let catalog = build(&config("entry.ts", &["theme"]), files.path()).unwrap();
    assert!(
        catalog.entries["selected"]
            .candidates
            .contains("bg-blue-500")
    );
}

#[test]
fn cli_preserves_existing_output_on_failure_and_selects_without_source_files() {
    use std::process::Command;
    let files = fixture(&[
        ("entry.ts", "export const A = 'p-11';"),
        (
            "config.json",
            r#"{"entries":{"a":{"path":"entry.ts","exports":["A"]}}}"#,
        ),
    ]);
    let output = files.path().join("output.json");
    let binary = env!("CARGO_BIN_EXE_tailpack");
    let status = Command::new(binary)
        .args(["build", "--config"])
        .arg(files.path().join("config.json"))
        .arg("--output")
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success());
    let before = fs::read(&output).unwrap();
    fs::remove_file(files.path().join("entry.ts")).unwrap();
    let selected = Command::new(binary)
        .args(["select", "--catalog"])
        .arg(&output)
        .args(["--entry", "a"])
        .output()
        .unwrap();
    assert!(selected.status.success());
    assert!(
        String::from_utf8(selected.stdout)
            .unwrap()
            .lines()
            .any(|line| line == "p-11")
    );
    let status = Command::new(binary)
        .args(["build", "--config"])
        .arg(files.path().join("config.json"))
        .arg("--output")
        .arg(&output)
        .status()
        .unwrap();
    assert!(!status.success());
    assert_eq!(before, fs::read(output).unwrap());
}
