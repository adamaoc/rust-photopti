use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::imaging::ImageError;

/// Makes a typed name safe to use as a single file or folder name.
pub fn clean_name(name: &str, label: &str) -> Result<String, ImageError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ImageError::new(format!("{label} cannot be empty.")));
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err(ImageError::new(format!("{label} cannot contain slashes.")));
    }
    let unsafe_character = |c: char| c.is_control() || "<>:\"|?*".contains(c);
    Ok(name.replace(unsafe_character, "-"))
}

pub fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Hands out file names that are free on disk and not promised to another photo.
pub struct Destinations<'a> {
    folder: &'a Path,
    /// Lowercase, because Mac disks treat "A.jpg" and "a.jpg" as one file.
    taken: HashSet<String>,
}

impl<'a> Destinations<'a> {
    pub fn new(folder: &'a Path) -> Self {
        Destinations { folder, taken: HashSet::new() }
    }

    pub fn reserve(&mut self, stem: &str, extension: &str) -> PathBuf {
        let mut name = format!("{stem}.{extension}");
        let mut number = 2;
        while self.taken.contains(&name.to_lowercase()) || self.folder.join(&name).exists() {
            name = format!("{stem}-{number}.{extension}");
            number += 1;
        }
        self.taken.insert(name.to_lowercase());
        self.folder.join(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        assert_eq!(clean_name(" Web:Ready ", "Name").unwrap(), "Web-Ready");
        for bad in ["", "  ", ".", "..", "a/b", "../up", "a\\b"] {
            assert!(clean_name(bad, "Name").is_err(), "{bad:?} was allowed");
        }
    }

    #[test]
    fn repeated_names_get_numbers() {
        let mut names = Destinations::new(Path::new("/nowhere"));
        assert_eq!(names.reserve("a", "jpg"), Path::new("/nowhere/a.jpg"));
        assert_eq!(names.reserve("A", "jpg"), Path::new("/nowhere/A-2.jpg"));
        assert_eq!(names.reserve("a", "jpg"), Path::new("/nowhere/a-3.jpg"));
    }
}
