//! Runs a batch: resizes every photo, then makes the cover image.

mod budget;
mod naming;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::crop::CoverCrop;
use crate::imaging::{self, ImageError, Output, Resize};
use crate::sources;
use budget::Budget;
use naming::Destinations;
pub use naming::clean_name;

/// Enough for eight 12-megapixel JPEGs or two 48-megapixel HEICs at once. More
/// would gain little speed, and eight of those HEICs would need almost 5 GB.
const MEMORY_BUDGET: u64 = 1_300_000_000;

#[derive(Clone, Debug)]
pub struct Batch {
    pub images: Vec<PathBuf>,
    /// The folders the images came from. See [`sources`].
    pub roots: Vec<PathBuf>,
    /// Chosen by the user. Needed when the images span unrelated folders.
    pub output_base: Option<PathBuf>,
    pub output_name: String,
    /// Names results "base-001", "base-002" instead of after the original.
    pub rename: Option<String>,
    pub resize: Resize,
    pub output: Output,
    pub cover: Option<Cover>,
}

#[derive(Clone, Debug)]
pub struct Cover {
    pub image: PathBuf,
    pub crop: CoverCrop,
}

#[derive(Clone, Debug)]
pub enum Progress {
    /// One photo finished, well or badly.
    Image {
        path: PathBuf,
        ok: bool,
        finished: usize,
        failed: usize,
        total: usize,
    },
    CoverStarted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub path: PathBuf,
    pub is_cover: bool,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoverOutcome {
    NotAsked,
    Created(PathBuf),
    Failed,
}

#[derive(Clone, Debug)]
pub struct Summary {
    pub output_dir: PathBuf,
    pub processed: usize,
    /// Photos never started because the batch was cancelled.
    pub skipped: usize,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub failures: Vec<Failure>,
    pub cover: CoverOutcome,
}

impl Summary {
    pub fn cancelled(&self) -> bool {
        self.skipped > 0
    }

    pub fn failed_images(&self) -> usize {
        self.failures.iter().filter(|failure| !failure.is_cover).count()
    }
}

struct Job<'a> {
    source: &'a Path,
    destination: PathBuf,
}

#[derive(Default)]
struct Tally {
    processed: usize,
    input_bytes: u64,
    output_bytes: u64,
    /// Kept with the job number, so the list reads in gallery order.
    failures: Vec<(usize, Failure)>,
}

/// Blocks until done, so call it from a background thread. Source files are
/// only ever read, and existing files are never replaced.
pub fn run(
    batch: &Batch,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(Progress) + Sync),
) -> Result<Summary, ImageError> {
    let output_name = clean_name(&batch.output_name, "Output folder")?;
    let rename = batch.rename.as_deref().map(|name| clean_name(name, "Rename base")).transpose()?;
    let output_dir = output_base(batch)?.join(output_name);

    // Earlier results inside this output folder are never optimised again.
    let images: Vec<&Path> = batch
        .images
        .iter()
        .map(PathBuf::as_path)
        .filter(|image| !image.starts_with(&output_dir))
        .collect();
    if images.is_empty() {
        return Err(ImageError::new("There are no photos to process."));
    }
    fs::create_dir_all(&output_dir).map_err(|error| {
        ImageError::new(format!("Could not create {}: {error}", output_dir.display()))
    })?;

    let extension = batch.output.format.extension();
    let mut destinations = Destinations::new(&output_dir);
    let jobs: Vec<Job> = images
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let stem = match &rename {
                Some(base) => format!("{base}-{:03}", index + 1),
                None => naming::stem(source),
            };
            Job { source, destination: destinations.reserve(&stem, extension) }
        })
        .collect();

    let (tally, started) = run_jobs(batch, &jobs, cancel, on_progress);
    let skipped = jobs.len() - started;
    let mut failures = tally.failures;
    failures.sort_by_key(|(index, _)| *index);
    let mut failures: Vec<Failure> = failures.into_iter().map(|(_, failure)| failure).collect();

    let wanted = batch.cover.as_ref().filter(|cover| images.contains(&cover.image.as_path()));
    let cover = match wanted {
        Some(cover) if skipped == 0 => {
            on_progress(Progress::CoverStarted);
            let base = rename.unwrap_or_else(|| naming::stem(&cover.image));
            let destination = destinations.reserve(&format!("cover-{base}"), extension);
            let made = guarded(|| {
                let (area, size) = (cover.crop.area(), cover.crop.output_size());
                imaging::convert_cover(&cover.image, area, size, &batch.output)
            });
            match made.and_then(|bytes| write_new(&destination, &bytes)) {
                Ok(()) => CoverOutcome::Created(destination),
                Err(error) => {
                    failures.push(Failure {
                        path: cover.image.clone(),
                        is_cover: true,
                        message: error.to_string(),
                    });
                    CoverOutcome::Failed
                }
            }
        }
        _ => CoverOutcome::NotAsked,
    };

    Ok(Summary {
        output_dir,
        processed: tally.processed,
        skipped,
        input_bytes: tally.input_bytes,
        output_bytes: tally.output_bytes,
        failures,
        cover,
    })
}

fn output_base(batch: &Batch) -> Result<PathBuf, ImageError> {
    if let Some(base) = &batch.output_base {
        return Ok(base.clone());
    }
    match sources::collapse(&batch.roots).as_slice() {
        [only] => Ok(only.clone()),
        [] => Err(ImageError::new("No source folder could be determined.")),
        _ => {
            Err(ImageError::new("Photos come from several folders. Choose an output folder first."))
        }
    }
}

/// Leaves a core free for the window. More than eight gains little.
fn worker_count() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    cores.saturating_sub(1).clamp(1, 8)
}

fn run_jobs(
    batch: &Batch,
    jobs: &[Job],
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(Progress) + Sync),
) -> (Tally, usize) {
    let next = AtomicUsize::new(0);
    let started = AtomicUsize::new(0);
    let budget = Budget::new(MEMORY_BUDGET);
    let tally = Mutex::new(Tally::default());
    std::thread::scope(|scope| {
        for _ in 0..worker_count().min(jobs.len()) {
            scope.spawn(|| {
                while !cancel.load(Ordering::Relaxed) {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(index) else { break };
                    let share = budget.take(imaging::memory_needed(job.source, batch.resize));
                    // The wait can be long enough for the user to cancel.
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    started.fetch_add(1, Ordering::Relaxed);
                    let result = process(batch, job);
                    drop(share);
                    let ok = result.is_ok();
                    let mut tally = tally.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    match result {
                        Ok((input, output)) => {
                            tally.processed += 1;
                            tally.input_bytes += input;
                            tally.output_bytes += output;
                        }
                        Err(error) => tally.failures.push((
                            index,
                            Failure {
                                path: job.source.to_path_buf(),
                                is_cover: false,
                                message: error.to_string(),
                            },
                        )),
                    }
                    // Sent while the tally is locked, so counts arrive in order.
                    on_progress(Progress::Image {
                        path: job.source.to_path_buf(),
                        ok,
                        finished: tally.processed + tally.failures.len(),
                        failed: tally.failures.len(),
                        total: jobs.len(),
                    });
                }
            });
        }
    });
    (tally.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner()), started.into_inner())
}

fn process(batch: &Batch, job: &Job) -> Result<(u64, u64), ImageError> {
    let bytes = guarded(|| imaging::convert(job.source, batch.resize, &batch.output))?;
    write_new(&job.destination, &bytes)?;
    let input = fs::metadata(job.source).map_or(0, |meta| meta.len());
    Ok((input, bytes.len() as u64))
}

/// The JPEG encoder reports some errors by panicking. One bad photo must not
/// take the rest of the batch down with it.
fn guarded<T>(work: impl FnOnce() -> Result<T, ImageError>) -> Result<T, ImageError> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(ImageError::new("This image could not be processed")))
}

/// Refuses to replace a file, and leaves nothing behind when writing fails.
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), ImageError> {
    let failed = |error: std::io::Error| ImageError::new(format!("Could not save: {error}"));
    let mut file = OpenOptions::new().write(true).create_new(true).open(path).map_err(failed)?;
    file.write_all(bytes).map_err(|error| {
        let _ = fs::remove_file(path);
        failed(error)
    })
}
