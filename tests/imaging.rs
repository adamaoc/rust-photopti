mod common;

use common::{TempDir, fixture};
use rust_photopti::crop::CropBox;
use rust_photopti::imaging::{self, Bitmap, Format, Output, Resize};

const RED: [u8; 3] = [220, 30, 30];
const GREEN: [u8; 3] = [30, 200, 30];
const BLUE: [u8; 3] = [30, 30, 220];
const WHITE: [u8; 3] = [240, 240, 240];

fn output(format: Format) -> Output {
    Output { format, quality: 90, background: [255; 3], keep_metadata: false }
}

fn exact(pixels: u32) -> Resize {
    Resize::Width { pixels, enlarge: false }
}

/// Decodes finished bytes again so the test sees what a viewer would.
fn reopen(name: &str, bytes: &[u8]) -> (Bitmap, String) {
    let dir = TempDir::new(name);
    let path = dir.0.join("result");
    std::fs::write(&path, bytes).unwrap();
    let info = imaging::read_info(&path).unwrap();
    (imaging::read_preview(&path, 4000).unwrap(), info.format)
}

fn assert_colour(bitmap: &Bitmap, (across, down): (f64, f64), expected: [u8; 3], context: &str) {
    let x = (f64::from(bitmap.width) * across) as usize;
    let y = (f64::from(bitmap.height) * down) as usize;
    let start = (y * bitmap.width as usize + x) * 4;
    let found = &bitmap.pixels[start..start + 3];
    let close = found.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 14);
    assert!(close, "{context}: expected {expected:?} at {across},{down}, found {found:?}");
}

fn assert_quadrants(bitmap: &Bitmap, context: &str) {
    assert_colour(bitmap, (0.25, 0.25), RED, context);
    assert_colour(bitmap, (0.75, 0.25), GREEN, context);
    assert_colour(bitmap, (0.25, 0.75), BLUE, context);
    assert_colour(bitmap, (0.75, 0.75), WHITE, context);
}

#[test]
fn every_camera_rotation_comes_out_upright() {
    for orientation in 1..=8 {
        let path = fixture(&format!("orientation-{orientation}.jpg"));
        let context = format!("orientation {orientation}");
        let info = imaging::read_info(&path).unwrap();
        assert_eq!((info.width, info.height), (120, 80), "{context}");
        assert_quadrants(&imaging::read_preview(&path, 100).unwrap(), &context);

        let bytes = imaging::convert(&path, exact(60), &output(Format::Jpeg)).unwrap();
        let (result, _) = reopen(&format!("rotation-{orientation}"), &bytes);
        assert_eq!((result.width, result.height), (60, 40), "{context}");
        assert_quadrants(&result, &context);
    }
}

#[test]
fn reads_every_input_format_and_writes_every_output_format() {
    for input in ["quad.webp", "quad.tiff", "quad.gif", "quad.bmp", "quad.avif"] {
        for format in Format::ALL {
            let context = format!("{input} to {}", format.label());
            let bytes = imaging::convert(&fixture(input), exact(60), &output(format)).unwrap();
            let (result, found) = reopen(&context.replace(' ', "-"), &bytes);
            assert_eq!((result.width, result.height), (60, 40), "{context}");
            assert_quadrants(&result, &context);
            assert_eq!(found, format.label().to_uppercase());
        }
    }
}

#[test]
fn reads_heic() {
    let info = imaging::read_info(&fixture("sample.heic")).unwrap();
    assert_eq!((info.width, info.height, info.format.as_str()), (64, 32, "HEIC"));
    let bytes =
        imaging::convert(&fixture("sample.heic"), exact(32), &output(Format::Jpeg)).unwrap();
    let (result, _) = reopen("heic", &bytes);
    assert_eq!((result.width, result.height), (32, 16));
}

#[test]
fn enlarges_only_when_asked() {
    let path = fixture("orientation-1.jpg");
    let width = |resize| {
        let bytes = imaging::convert(&path, resize, &output(Format::Jpeg)).unwrap();
        reopen("enlarge", &bytes).0.width
    };
    assert_eq!(width(exact(500)), 120);
    assert_eq!(width(Resize::Width { pixels: 240, enlarge: true }), 240);
    assert_eq!(width(Resize::Percent(50.0)), 60);
    assert_eq!(width(Resize::Percent(200.0)), 240);
}

#[test]
fn transparency_is_filled_for_jpeg_and_kept_elsewhere() {
    let path = fixture("half-clear.png");
    let green = Output { background: [0, 255, 0], ..output(Format::Jpeg) };
    let (jpeg, _) = reopen("fill", &imaging::convert(&path, exact(60), &green).unwrap());
    assert_colour(&jpeg, (0.5, 0.5), [128, 127, 0], "half red over green");

    for format in [Format::Webp, Format::Avif] {
        let (clear, _) =
            reopen("clear", &imaging::convert(&path, exact(30), &output(format)).unwrap());
        // Previews are multiplied by alpha, so half-clear red reads as 128, 0, 0.
        assert_colour(&clear, (0.5, 0.5), [128, 0, 0], format.label());
        assert!(clear.pixels[3].abs_diff(128) <= 3, "{}: {}", format.label(), clear.pixels[3]);
    }
}

#[test]
fn metadata_and_colour_profile_are_kept_only_when_asked() {
    let path = fixture("p3-exif.jpg");
    let has = |bytes: &[u8], text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
    for format in Format::ALL {
        let label = format.label();
        let plain = imaging::convert(&path, exact(60), &output(format)).unwrap();
        assert!(!has(&plain, "Test Owner"), "{label}");

        let keep = Output { keep_metadata: true, ..output(format) };
        let kept = imaging::convert(&path, exact(60), &keep).unwrap();
        for text in ["Test Owner", "Test Camera"] {
            assert!(has(&kept, text), "{label} lost {text}");
        }
        // Colours must look the same whether or not the profile is there, and
        // the kept rotation tag must not turn the photo a second time.
        for (name, bytes) in [("stripped", &plain), ("kept", &kept)] {
            let context = format!("{label} {name}");
            let (result, _) = reopen(&format!("keep-{label}-{name}"), bytes);
            assert_eq!((result.width, result.height), (60, 40), "{context}");
            assert_quadrants(&result, &context);
        }
    }
}

#[test]
fn covers_are_cut_from_the_upright_photo_at_the_exact_size() {
    let area = CropBox { x: 50.0, y: 0.0, width: 50.0, height: 50.0 };
    for orientation in 1..=8 {
        let path = fixture(&format!("orientation-{orientation}.jpg"));
        let bytes = imaging::convert_cover(&path, area, (90, 160), &output(Format::Jpeg)).unwrap();
        let (cover, _) = reopen(&format!("cover-{orientation}"), &bytes);
        assert_eq!((cover.width, cover.height), (90, 160));
        for spot in [(0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)] {
            assert_colour(&cover, spot, GREEN, &format!("orientation {orientation}"));
        }
    }
}

#[test]
fn damaged_files_are_errors() {
    let jpeg = output(Format::Jpeg);
    assert!(imaging::convert(&fixture("damaged.jpg"), exact(100), &jpeg).is_err());
    assert!(imaging::convert(&fixture("missing.jpg"), exact(100), &jpeg).is_err());
    let dir = TempDir::new("junk");
    let junk = dir.0.join("junk.jpg");
    std::fs::write(&junk, "not an image").unwrap();
    assert!(imaging::convert(&junk, exact(100), &jpeg).is_err());
    assert!(imaging::read_info(&junk).is_err());
    assert!(imaging::read_preview(&junk, 100).is_err());
}

/// Every way of cutting a file short must be an error, never a half-grey photo.
#[test]
fn files_cut_short_are_errors() {
    let dir = TempDir::new("cut");
    let jpeg = output(Format::Jpeg);
    for name in [
        "damaged.jpg",
        "orientation-1.jpg",
        "p3-exif.jpg",
        "half-clear.png",
        "sample.heic",
        "quad.avif",
        "quad.webp",
        "quad.gif",
        "quad.tiff",
        "quad.bmp",
    ] {
        let whole = std::fs::read(fixture(name)).unwrap();
        for percent in [50, 90, 99] {
            let path = dir.0.join(format!("{percent}-{name}"));
            std::fs::write(&path, &whole[..whole.len() * percent / 100]).unwrap();
            // 5% also covers large JPEGs being decoded at a reduced size.
            for size in [Resize::Percent(100.0), Resize::Percent(5.0)] {
                let result = imaging::convert(&path, size, &jpeg);
                assert!(result.is_err(), "{percent}% of {name} was accepted at {size:?}");
            }
        }
    }
}
