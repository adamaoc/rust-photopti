//! Runs a batch without the window, for comparing output and speed.
//!
//! cargo run --release --example convert -- <output-folder> <jpeg|webp|avif> <width> <quality> <photos or folders...>

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use rust_photopti::batch::{self, Batch};
use rust_photopti::discovery::{Limits, find_images};
use rust_photopti::imaging::{Format, Output, Resize};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [output, format, width, quality, inputs @ ..] = args.as_slice() else {
        return Err("usage: convert <output-folder> <format> <width> <quality> <inputs...>".into());
    };
    let format = Format::ALL
        .into_iter()
        .find(|known| known.label().eq_ignore_ascii_case(format))
        .ok_or("unknown format")?;
    let inputs: Vec<PathBuf> = inputs.iter().map(PathBuf::from).collect();
    let found = find_images(&inputs, "Opti", Limits::default());
    let batch = Batch {
        images: found.files,
        roots: found.roots,
        output_base: Some(PathBuf::from(output)),
        output_name: "Opti".into(),
        rename: None,
        resize: Resize::Width { pixels: width.parse()?, enlarge: false },
        output: Output {
            format,
            quality: quality.parse()?,
            background: [255; 3],
            keep_metadata: std::env::var_os("KEEP_METADATA").is_some(),
        },
        cover: None,
    };
    let start = Instant::now();
    let summary = batch::run(&batch, &AtomicBool::new(false), &|_| {})?;
    println!(
        "{} ok, {} failed, {} bytes, {} ms",
        summary.processed,
        summary.failures.len(),
        summary.output_bytes,
        start.elapsed().as_millis()
    );
    for failure in &summary.failures {
        println!("  {}: {}", failure.path.display(), failure.message);
    }
    Ok(())
}
