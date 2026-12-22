//! Finds photos in whatever mix of files and folders the user adds.

use std::cmp::Ordering;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use objc2_core_foundation::{CFComparisonResult, CFRetained, CFString, CFStringCompareFlags};

pub const EXTENSIONS: [&str; 11] =
    ["png", "jpg", "jpeg", "webp", "gif", "tiff", "tif", "bmp", "avif", "heic", "heif"];

#[derive(Clone, Copy)]
pub struct Limits {
    pub max_depth: usize,
    pub max_files: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_depth: 12, max_files: 10_000 }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub files: Vec<PathBuf>,
    /// The folder each input came from: the folder itself, or a file's parent.
    pub roots: Vec<PathBuf>,
    /// True when the file limit stopped the search early.
    pub truncated: bool,
}

/// `output_name` is the output folder's name. Folders with that name are
/// skipped so earlier results are never picked up as new photos.
pub fn find_images(inputs: &[PathBuf], output_name: &str, limits: Limits) -> Found {
    let mut search = Search { found: Found::default(), seen: HashSet::new(), limits };
    for input in inputs {
        let Ok(meta) = std::fs::metadata(input) else { continue };
        if meta.is_dir() {
            search.scan(input, output_name);
        } else if meta.is_file()
            && is_photo(input)
            && search.add_file(input.clone())
            && let Some(parent) = input.parent()
        {
            search.add_root(parent);
        }
        if search.found.truncated {
            break;
        }
    }
    search.found
}

/// Hidden files include the "._IMG_0001.jpg" sidecars macOS leaves on external
/// drives. They have an image extension but are not images.
fn is_photo(path: &Path) -> bool {
    !is_hidden(path)
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(ext)))
}

fn is_hidden(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
}

struct Search {
    found: Found,
    seen: HashSet<PathBuf>,
    limits: Limits,
}

impl Search {
    fn add_root(&mut self, root: &Path) {
        if !self.found.roots.iter().any(|known| known == root) {
            self.found.roots.push(root.to_path_buf());
        }
    }

    /// Returns false when the file limit has been reached.
    fn add_file(&mut self, file: PathBuf) -> bool {
        if self.seen.contains(&file) {
            return true;
        }
        if self.found.files.len() >= self.limits.max_files {
            self.found.truncated = true;
            return false;
        }
        self.seen.insert(file.clone());
        self.found.files.push(file);
        true
    }

    fn scan(&mut self, root: &Path, output_name: &str) {
        let mut queue = VecDeque::from([(root.to_path_buf(), 0)]);
        while let Some((dir, depth)) = queue.pop_front() {
            for (path, is_dir) in sorted_entries(&dir) {
                if is_dir {
                    let is_output = path.file_name().is_some_and(|name| {
                        name.to_string_lossy().to_lowercase() == output_name.to_lowercase()
                    });
                    if depth < self.limits.max_depth && !is_output {
                        queue.push_back((path, depth + 1));
                    }
                } else if is_photo(&path) {
                    if !self.add_file(path) {
                        return;
                    }
                    self.add_root(root);
                }
            }
        }
    }
}

/// Visible files and folders in the order Finder would list them by name.
/// Links are left out, so a scan can never loop.
fn sorted_entries(dir: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut listed: Vec<(CFRetained<CFString>, PathBuf, bool)> = entries
        .flatten()
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            let path = entry.path();
            if is_hidden(&path) || !(kind.is_dir() || kind.is_file()) {
                return None;
            }
            let name = CFString::from_str(&entry.file_name().to_string_lossy());
            Some((name, path, kind.is_dir()))
        })
        .collect();
    listed.sort_by(|a, b| compare_names(&a.0, &b.0).then_with(|| a.1.cmp(&b.1)));
    listed.into_iter().map(|(_, path, is_dir)| (path, is_dir)).collect()
}

fn compare_names(a: &CFString, b: &CFString) -> Ordering {
    let flags =
        CFStringCompareFlags::CompareLocalized | CFStringCompareFlags::CompareCaseInsensitive;
    match a.compare(Some(b), flags) {
        CFComparisonResult::CompareLessThan => Ordering::Less,
        CFComparisonResult::CompareGreaterThan => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("rust-photopti-discovery-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn touch(&self, path: &str) -> PathBuf {
            let file = self.0.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, b"x").unwrap();
            file
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(found: &Found) -> Vec<String> {
        found
            .files
            .iter()
            .map(|file| file.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn finds_nested_photos_and_skips_everything_else() {
        let dir = TempDir::new("nested");
        for file in [
            "b.JPG",
            "a.png",
            "notes.txt",
            "._a.png",
            ".hidden/c.jpg",
            "sub/d.heic",
            "opti/old.jpg",
        ] {
            dir.touch(file);
        }
        let found = find_images(std::slice::from_ref(&dir.0), "Opti", Limits::default());
        assert_eq!(names(&found), ["a.png", "b.JPG", "d.heic"]);
        assert_eq!(found.roots, std::slice::from_ref(&dir.0));
        assert!(!found.truncated);
    }

    #[test]
    fn mixes_files_and_folders_without_repeats() {
        let dir = TempDir::new("mixed");
        let first = dir.touch("one/1.jpg");
        dir.touch("one/2.jpg");
        let other = dir.touch("two/3.webp");
        let inputs = [first, dir.0.join("one"), other, dir.0.join("missing.jpg")];
        let found = find_images(&inputs, "Opti", Limits::default());
        assert_eq!(names(&found), ["1.jpg", "2.jpg", "3.webp"]);
        assert_eq!(found.roots, [dir.0.join("one"), dir.0.join("two")]);
    }

    #[test]
    fn says_when_it_stopped_early() {
        let dir = TempDir::new("limits");
        for index in 0..5 {
            dir.touch(&format!("{index}.jpg"));
        }
        dir.touch("deep/er/6.jpg");
        let input = std::slice::from_ref(&dir.0);
        let few = find_images(input, "Opti", Limits { max_files: 3, max_depth: 12 });
        assert_eq!((few.files.len(), few.truncated), (3, true));
        let shallow = find_images(input, "Opti", Limits { max_files: 99, max_depth: 1 });
        assert_eq!((shallow.files.len(), shallow.truncated), (5, false));
    }
}
