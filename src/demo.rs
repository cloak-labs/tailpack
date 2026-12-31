use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::BTreeSet, fs, path::Path};
use tailpack::{Catalog, Config};

// Embed the same fixture used in tests. The standalone binary works offline.
macro_rules! fixture {
    ($($path:literal),+ $(,)?) => {
        &[$(($path, include_str!(concat!("../examples/basic/", $path)))),+]
    };
}

const FILES: &[(&str, &str)] = fixture![
    "package.json",
    "tailpack.json",
    "src/shell.tsx",
    "src/components/index.ts",
    "src/components/hero.tsx",
    "src/components/primitives.tsx",
    "src/components/faq.tsx",
    "src/components/unused.tsx",
];

fn write_example(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir.join("src/components"))?;
    for (path, source) in FILES {
        fs::write(dir.join(path), source)?;
    }
    Ok(())
}

#[derive(Serialize)]
struct Demo {
    selected: [&'static str; 2],
    fingerprint: String,
    candidates: BTreeSet<String>,
    removed_on_switch_to_faq: BTreeSet<String>,
    added_on_switch_to_faq: BTreeSet<String>,
    selected_without_sources: bool,
}

pub fn run(output: Option<&Path>, json: bool) -> Result<()> {
    let dir = tempfile::tempdir()?;
    write_example(dir.path())?;
    let (config, root) = Config::load(&dir.path().join("tailpack.json"))?;
    let catalog = tailpack::build(&config, &root)?;
    let selected = ["shell", "hero"];
    let candidates = catalog.select(selected)?;
    let bytes = super::json_bytes(&catalog)?;
    dir.close().context("removing the temporary example")?;

    let portable: Catalog = serde_json::from_slice(&bytes)?;
    let replay = portable.select(selected)?;
    ensure!(
        candidates == replay,
        "selection changed after removing source files"
    );
    let faq = portable.select(["shell", "faq"])?;
    let demo = Demo {
        selected,
        fingerprint: portable.fingerprint,
        removed_on_switch_to_faq: candidates.difference(&faq).cloned().collect(),
        added_on_switch_to_faq: faq.difference(&candidates).cloned().collect(),
        candidates,
        selected_without_sources: true,
    };
    ensure!(
        ["hover:bg-blue-700", "opacity-50", "cursor-not-allowed"]
            .iter()
            .all(|token| demo.removed_on_switch_to_faq.contains(*token))
            && demo.added_on_switch_to_faq.contains("cursor-pointer")
            && !demo.candidates.contains("backdrop:blur-3xl")
            && !demo.candidates.contains("cursor-pointer"),
        "demo selection did not match the bundled example"
    );

    if let Some(path) = output {
        fs::create_dir(path).with_context(|| {
            format!(
                "creating {} (choose a new directory with an existing parent)",
                path.display()
            )
        })?;
        write_example(path)?;
        super::output(&path.join("catalog.json"), &bytes)?;
        super::output(&path.join("used.txt"), &super::lines(&demo.candidates))?;
    }
    if json {
        return super::output(Path::new("-"), &super::json_bytes(&demo)?);
    }
    println!("Selected shell + hero\n");
    println!("  Hero → Button   hover:bg-blue-700, opacity-50, cursor-not-allowed");
    println!("  UnusedDialog    skipped backdrop:blur-3xl in the same file as Button");
    println!("  FAQ             skipped cursor-pointer\n");
    println!("Removed the temporary sources. The catalog gave the same candidates.");
    println!("Switching to FAQ drops the button states and adds cursor-pointer.");
    if let Some(path) = output {
        println!("\nExample written to {}", path.display());
        println!("From that folder, run tailpack explain 'hover:bg-blue-700' --entry hero");
    } else {
        println!("\nTo edit the example, run tailpack demo --output my-library");
    }
    Ok(())
}
