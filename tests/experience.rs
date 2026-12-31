use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tailpack::{
    Catalog, Config, build, explain,
    explain::{Edge, OriginKind},
};
use tempfile::TempDir;

fn run(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tailpack"))
        .current_dir(path)
        .args(args)
        .output()
        .unwrap()
}

fn ok(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn project(entries: Value, files: &[(&str, &str)]) -> (TempDir, Config) {
    let dir = tempfile::tempdir().unwrap();
    for (file, source) in files {
        fs::write(dir.path().join(file), source).unwrap();
    }
    (
        dir,
        serde_json::from_value(json!({"entries":entries})).unwrap(),
    )
}

#[test]
fn demo_needs_no_project_and_leaves_the_working_directory_alone() {
    let root = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    let permissions = fs::metadata(root.path()).unwrap().permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o555)).unwrap();
    }
    let output = run(root.path(), &["demo", "--json"]);
    #[cfg(unix)]
    fs::set_permissions(root.path(), permissions).unwrap();
    assert!(output.stderr.is_empty());
    let report: Value = serde_json::from_str(&ok(output)).unwrap();
    assert_eq!(report["selected_without_sources"], true);
    assert_eq!(report["selected"], json!(["shell", "hero"]));
    for token in ["hover:bg-blue-700", "opacity-50"] {
        assert!(
            report["removed_on_switch_to_faq"]
                .as_array()
                .unwrap()
                .contains(&json!(token))
        );
    }
    assert!(
        report["added_on_switch_to_faq"]
            .as_array()
            .unwrap()
            .contains(&json!("cursor-pointer"))
    );
    assert!(
        !report["candidates"]
            .as_array()
            .unwrap()
            .contains(&json!("backdrop:blur-3xl"))
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn editable_demo_rebuilds_byte_for_byte_and_refuses_to_overwrite_work() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("package.json"),
        r#"{"name":"other-project"}"#,
    )
    .unwrap();
    let args = ["demo", "--output", "new project"];
    let stdout = ok(run(root.path(), &args));
    assert!(stdout.contains("Hero") && stdout.contains("Button"));
    let dir = root.path().join("new project");
    let catalog = ok(run(&dir, &["build", "--strict"]));
    assert_eq!(
        catalog,
        fs::read_to_string(dir.join("catalog.json")).unwrap()
    );
    assert!(!catalog.contains("origins") && !catalog.contains("buttonStates.ready"));
    let file = dir.join("src/components/hero.tsx");
    fs::write(&file, "edited").unwrap();
    assert!(!run(root.path(), &args).status.success());
    assert_eq!(fs::read_to_string(file).unwrap(), "edited");
    fs::remove_dir_all(dir.join("src")).unwrap();
    assert_eq!(
        ok(run(
            &dir,
            &[
                "select",
                "--catalog",
                "catalog.json",
                "--entry",
                "shell",
                "--entry",
                "hero"
            ]
        )),
        fs::read_to_string(dir.join("used.txt")).unwrap()
    );
}

#[cfg(unix)]
#[test]
fn build_and_explain_leave_read_only_inputs_alone() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    ok(run(root.path(), &["demo", "--output", "read only"]));
    let dir = root.path().join("read only");
    let mut saved = Vec::new();
    for name in [
        "src/components/primitives.tsx",
        "src/components",
        "src",
        "tailpack.json",
        ".",
    ] {
        let path = dir.join(name);
        let permissions = fs::metadata(&path).unwrap().permissions();
        let mode = permissions.mode() & !0o222;
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        saved.push((path, permissions));
    }
    let built = run(&dir, &["build", "--strict", "--output", "../catalog.json"]);
    let traced = run(&dir, &["explain", "hover:bg-blue-700", "--entry", "hero"]);
    for (path, permissions) in saved.into_iter().rev() {
        fs::set_permissions(path, permissions).unwrap();
    }
    ok(built);
    assert!(ok(traced).contains("buttonStates.ready"));
    assert_eq!(
        fs::read(root.path().join("catalog.json")).unwrap(),
        fs::read(dir.join("catalog.json")).unwrap()
    );
}

#[test]
fn explain_traces_a_barrel_import_and_nested_state() {
    let root = Path::new("examples/basic");
    let args = ["explain", "hover:bg-blue-700", "--entry", "hero"];
    let message = ok(run(root, &args));
    assert!(message.contains("buttonStates.ready"));
    let mut args = args.to_vec();
    args.push("--json");
    let machine = ok(run(root, &args));
    assert_eq!(machine, ok(run(root, &args)));
    let output: Value = serde_json::from_str(&machine).unwrap();
    let origin = &output["entries"]["hero"]["origins"][0];
    assert_eq!(
        origin["chain"],
        json!([
            {"via":"entry","file":"src/components/index.ts","export":"Hero"},
            {"via":"re_export","file":"src/components/hero.tsx","export":"Hero"},
            {"via":"import","file":"src/components/primitives.tsx","export":"Button"}
        ])
    );
    assert_eq!(origin["span"]["line"], 2);
    assert_eq!(origin["span"]["column"], 23);
    let missed = run(
        root,
        &["explain", "backdrop:blur-3xl", "--entry", "hero", "--json"],
    );
    assert!(!missed.status.success());
    assert!(String::from_utf8_lossy(&missed.stderr).contains("sources"));
    assert_eq!(
        serde_json::from_slice::<Value>(&missed.stdout).unwrap()["entries"]["hero"]["origins"],
        json!([])
    );
    assert!(
        !run(root, &["explain", "opacity-50", "--entry", "missing"])
            .status
            .success()
    );
}

#[test]
fn every_matching_entry_and_exact_occurrence_has_a_span() {
    let text = "export const Main = () => { /* p-4 */\r\n const label = 'été'; return 'p-40 p-4 p-4' };\nexport const Other = 'p-4'";
    let (dir, config) = project(
        json!({
            "main":{"path":"entry.ts","exports":["Main"]},
            "other":{"path":"entry.ts","exports":["Other"]}
        }),
        &[("entry.ts", text)],
    );
    let result = explain(&config, dir.path(), "p-4", &[]).unwrap();
    assert_eq!(result.entries["main"].origins.len(), 2);
    assert_eq!(result.entries["other"].origins.len(), 1);
    for origin in &result.entries["main"].origins {
        let span = origin.span.unwrap();
        assert_eq!(span.line, 2);
        assert_eq!(&text[span.start..span.end], "p-4");
        assert_eq!(Some("Main"), origin.binding.as_deref());
    }
    assert!(explain(&config, dir.path(), "p-4 p-8", &[]).is_err());
}

#[test]
fn trace_distinguishes_config_sources_external_dependencies_and_dynamic_gaps() {
    let (dir, mut config) = project(
        json!({"card":{"path":"card.ts","exports":["Card"],"candidates":["p-4"]}}),
        &[
            (
                "card.ts",
                "import { Button } from 'external-kit'; export const Card = (tone) => [Button, import(tone), `bg-${tone}`];",
            ),
            ("preview.html", "<div class='p-4'/>"),
        ],
    );
    config.resolve.external = vec!["external-kit".into()];
    config.candidates = vec!["p-4".into()];
    let err = explain(&config, dir.path(), "p-4", &[]).unwrap_err();
    assert!(format!("{err:#}").contains("entry.sources"));
    config.entries.get_mut("card").unwrap().sources = vec!["preview.*".into()];
    let report = explain(&config, dir.path(), "p-4", &[]).unwrap();
    let result = &report.entries["card"];
    assert!(result.external.contains("external-kit"));
    assert_eq!(
        result
            .diagnostics
            .iter()
            .map(|d| d.code.as_str())
            .collect::<Vec<_>>(),
        ["dynamic-import", "dynamic-template"]
    );
    for kind in [
        OriginKind::GlobalCandidate,
        OriginKind::EntryCandidate,
        OriginKind::WholeFile,
    ] {
        assert!(result.origins.iter().any(|item| item.kind == kind));
    }
    let source = result
        .origins
        .iter()
        .find(|item| item.span.is_some())
        .unwrap();
    assert_eq!(source.chain[0].via, Edge::ExplicitSource);
    assert_eq!(source.chain[0].file, "preview.html");
}

#[test]
fn side_effects_lazy_imports_and_conservative_commonjs_have_distinct_reasons() {
    let (dir, config) = project(
        json!({"app":{"path":"root.ts","exports":["Card"]}}),
        &[
            ("root.ts", "export * from './views'; import './setup';"),
            (
                "views.ts",
                "export const Card = () => import('./lazy').then(m => m.Hero);",
            ),
            (
                "lazy.ts",
                "export const Hero = 'p-4'; export const Hidden = 'p-60'",
            ),
            (
                "setup.ts",
                "register('shadow-md'); require('./common.cjs');",
            ),
            ("common.cjs", "exports.Extra = 'rounded-sm'"),
        ],
    );
    let report = explain(&config, dir.path(), "p-4", &[]).unwrap();
    let path = &report.entries["app"].origins.first().unwrap().chain;
    assert_eq!(
        path.iter().map(|e| e.via).collect::<Vec<_>>(),
        [Edge::Entry, Edge::StarReExport, Edge::DynamicImport]
    );
    assert!(!explain(&config, dir.path(), "p-60", &[]).unwrap().found());
    let report = explain(&config, dir.path(), "rounded-sm", &[]).unwrap();
    let origin = report.entries["app"].origins.first().unwrap();
    assert_eq!(origin.kind, OriginKind::WholeFile);
    assert_eq!(origin.chain[1].via, Edge::SideEffectImport);
    assert_eq!(origin.chain[2].via, Edge::Require);
    assert!(
        report.entries["app"]
            .diagnostics
            .iter()
            .any(|d| d.code == "commonjs-fallback")
    );
}

#[test]
fn whole_file_scripts_and_destructured_exports_do_not_claim_a_single_owner() {
    let (dir, config) = project(
        json!({
            "script":{"path":"script.js"},
            "pair":{"path":"pair.js","exports":["first"]},
            "effects":{"path":"effects.js","exports":["Card"]}
        }),
        &[
            ("script.js", "const style = 'p-4'"),
            ("pair.js", "export const [first, second] = ['p-8','p-4']"),
            ("effects.js", "register('p-4'); export function Card() {}"),
        ],
    );
    let result = explain(&config, dir.path(), "p-4", &[]).unwrap();
    let first = |name: &str| result.entries[name].origins.first().unwrap();
    assert_eq!(first("script").kind, OriginKind::WholeFile);
    assert_eq!(first("pair").kind, OriginKind::Declaration);
    assert!(first("pair").binding.is_none());
    assert_eq!(first("effects").kind, OriginKind::SideEffect);
}

#[test]
fn library_catalog_v1_selects_complete_button_states_without_dialog() {
    let (config, root) = Config::load(Path::new("examples/library/kit/tailpack.json")).unwrap();
    let catalog = build(&config, &root).unwrap();
    let portable: Catalog = serde_json::from_slice(&serde_json::to_vec(&catalog).unwrap()).unwrap();
    let candidates = portable.select(["button"]).unwrap();
    assert!(candidates.contains("hover:bg-blue-700") && candidates.contains("opacity-50"));
    assert!(!candidates.contains("backdrop:blur-3xl"));
    assert!(
        portable
            .select(["dialog"])
            .unwrap()
            .contains("backdrop:blur-3xl")
    );
    assert!(portable.entries["button"].sources.contains("index.js"));
    assert!(portable.entries["button"].sources.contains("components.js"));
}

#[test]
fn editor_schema_lists_all_supported_config_keys() {
    let (mut config, _) = Config::load(Path::new("examples/basic/tailpack.json")).unwrap();
    config.resolve.overrides.push(Default::default());
    let schema: Value =
        serde_json::from_str(include_str!("../npm/schema/tailpack.v1.json")).unwrap();
    assert_eq!(schema["properties"]["version"]["const"], config.version);
    let serialized = serde_json::to_value(config).unwrap();
    let entry = &schema["definitions"]["entry"];
    let resolve = &schema["definitions"]["resolve"];
    let override_schema = &resolve["properties"]["overrides"]["items"];
    for (rule, data) in [
        (&schema, &serialized),
        (entry, &serialized["entries"]["hero"]),
        (resolve, &serialized["resolve"]),
        (override_schema, &serialized["resolve"]["overrides"][0]),
    ] {
        assert_eq!(rule["additionalProperties"], false);
        let expected = data.as_object().unwrap();
        let fields = rule["properties"].as_object().unwrap();
        assert_eq!(expected.len(), fields.len());
        for field in expected.keys() {
            assert!(fields.contains_key(field), "missing schema key {field:?}");
        }
    }
}

#[test]
fn prior_catalog_is_still_selectable_and_future_versions_are_rejected() {
    let mut old: Catalog = serde_json::from_value(json!({
        "schema_version":1, "generator":"tailpack/0.1.0", "fingerprint":"legacy", "sources":{},
        "entries":{"page":{"sources":[],"assets":[],"diagnostics":[],"external":[],"candidates":["p-4"]}}
    })).unwrap();
    assert!(old.select(["page"]).unwrap().contains("p-4"));
    old.schema_version = 2;
    assert!(old.select(["page"]).is_err());
}
