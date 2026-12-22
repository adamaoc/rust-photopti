mod common;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use common::TempDir;
use rust_photopti::batch::{self, Batch, Cover, CoverOutcome, Progress, Summary};
use rust_photopti::crop::CoverCrop;
use rust_photopti::imaging::{self, Format, Output, Resize};

fn batch_of(dir: &TempDir, images: Vec<PathBuf>) -> Batch {
    Batch {
        images,
        roots: vec![dir.0.clone()],
        output_base: None,
        output_name: "Opti".into(),
        rename: None,
        resize: Resize::Width { pixels: 60, enlarge: false },
        output: Output {
            format: Format::Jpeg,
            quality: 80,
            background: [255; 3],
            keep_metadata: false,
        },
        cover: None,
    }
}

fn run(batch: &Batch) -> Summary {
    batch::run(batch, &AtomicBool::new(false), &|_| {}).unwrap()
}

fn listing(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn writes_beside_the_originals_and_never_replaces_anything() {
    let dir = TempDir::new("beside");
    let one = dir.add("orientation-1.jpg", "a.jpg");
    let before = std::fs::read(&one).unwrap();
    let batch = batch_of(&dir, vec![one.clone(), dir.add("quad.webp", "sub/A.webp")]);

    let summary = run(&batch);
    assert_eq!((summary.processed, summary.failures.len()), (2, 0));
    assert_eq!(listing(&dir.0.join("Opti")), ["A-2.jpg", "a.jpg"]);
    assert!(summary.input_bytes > 0 && summary.output_bytes > 0);

    run(&batch);
    assert_eq!(listing(&dir.0.join("Opti")).len(), 4);
    assert_eq!(std::fs::read(&one).unwrap(), before);
}

#[test]
fn renamed_files_are_numbered_in_gallery_order() {
    let dir = TempDir::new("rename");
    let images = vec![
        dir.add("quad.gif", "z.gif"),
        dir.add("orientation-6.jpg", "b.jpg"),
        dir.add("half-clear.png", "a.png"),
    ];
    let batch = Batch { rename: Some(" trip ".into()), ..batch_of(&dir, images) };
    run(&batch);
    let out = dir.0.join("Opti");
    assert_eq!(listing(&out), ["trip-001.jpg", "trip-002.jpg", "trip-003.jpg"]);
    // Only the third source is 60 by 40 before resizing, so check its colour.
    let third = imaging::read_preview(&out.join("trip-003.jpg"), 60).unwrap();
    assert!(third.pixels[1].abs_diff(127) < 8, "half red over white was expected");
}

#[test]
fn one_bad_photo_is_reported_and_the_rest_continue() {
    let dir = TempDir::new("bad");
    let bad = dir.add("damaged.jpg", "bad.jpg");
    let batch = batch_of(&dir, vec![bad.clone(), dir.add("quad.gif", "good.gif")]);
    let summary = run(&batch);
    assert_eq!((summary.processed, summary.failed_images()), (1, 1));
    assert_eq!(summary.failures[0].path, bad);
    assert_eq!(listing(&dir.0.join("Opti")), ["good.jpg"]);
}

#[test]
fn makes_the_cover_as_an_extra_file() {
    let dir = TempDir::new("cover");
    let image = dir.add("orientation-6.jpg", "hero.jpg");
    let mut batch = batch_of(&dir, vec![image.clone()]);
    batch.cover = Some(Cover { image, crop: CoverCrop::default() });
    let summary = run(&batch);
    let made = dir.0.join("Opti/cover-hero.jpg");
    assert_eq!(summary.cover, CoverOutcome::Created(made.clone()));
    let info = imaging::read_info(&made).unwrap();
    assert_eq!((info.width, info.height), (1600, 900));
    assert_eq!(summary.processed, 1);
}

#[test]
fn unrelated_folders_need_a_chosen_output_folder() {
    let dir = TempDir::new("folders");
    let images = vec![dir.add("quad.gif", "one/a.gif"), dir.add("quad.gif", "two/a.gif")];
    let mut batch = batch_of(&dir, images);
    batch.roots = vec![dir.0.join("one"), dir.0.join("two")];
    assert!(batch::run(&batch, &AtomicBool::new(false), &|_| {}).is_err());
    batch.output_base = Some(dir.0.join("chosen"));
    assert_eq!(run(&batch).processed, 2);
    assert_eq!(listing(&dir.0.join("chosen/Opti")), ["a-2.jpg", "a.jpg"]);
}

#[test]
fn results_inside_the_output_folder_are_left_alone() {
    let dir = TempDir::new("inside");
    let old = dir.add("quad.gif", "Opti/old.gif");
    assert!(
        batch::run(&batch_of(&dir, vec![old.clone()]), &AtomicBool::new(false), &|_| {}).is_err()
    );
    let summary = run(&batch_of(&dir, vec![old, dir.add("quad.gif", "new.gif")]));
    assert_eq!(summary.processed, 1);
}

#[test]
fn cancelling_stops_new_work_and_counts_what_was_skipped() {
    let dir = TempDir::new("cancel");
    let images: Vec<_> = (0..40).map(|i| dir.add("quad.gif", &format!("{i}.gif"))).collect();
    let mut batch = batch_of(&dir, images.clone());
    batch.cover = Some(Cover { image: images[0].clone(), crop: CoverCrop::default() });
    let cancel = AtomicBool::new(false);
    let summary = batch::run(&batch, &cancel, &|_| cancel.store(true, Ordering::Relaxed)).unwrap();
    assert!(summary.cancelled());
    assert_eq!(summary.processed + summary.skipped, 40);
    assert_eq!(summary.cover, CoverOutcome::NotAsked);
}

#[test]
fn progress_counts_up_in_order() {
    let dir = TempDir::new("progress");
    let images = (0..12).map(|i| dir.add("quad.gif", &format!("{i}.gif"))).collect();
    let seen = Mutex::new(Vec::new());
    batch::run(&batch_of(&dir, images), &AtomicBool::new(false), &|progress| {
        if let Progress::Image { finished, total, ok, .. } = progress {
            assert!(ok && total == 12);
            seen.lock().unwrap().push(finished);
        }
    })
    .unwrap();
    assert_eq!(seen.into_inner().unwrap(), (1..=12).collect::<Vec<_>>());
}
