//! Repeat fresh library builds in one process for sampling profilers.
use anyhow::{Context, Result};
use std::{path::Path, time::Instant};
use tailpack::{Config, build};

fn main() -> Result<()> {
    let arguments: Vec<_> = std::env::args().collect();
    let file = arguments
        .get(1)
        .context("usage: profile CONFIG [ITERATIONS]")?;
    let iterations: usize = arguments
        .get(2)
        .map(|count| count.parse())
        .transpose()?
        .unwrap_or(20);
    let (config, root) = Config::load(Path::new(file))?;
    let started = Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(build(&config, &root)?);
    }
    eprintln!(
        "{iterations} fresh builds in {:.2}s",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
