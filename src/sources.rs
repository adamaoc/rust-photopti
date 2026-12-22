//! The folders a batch came from. They decide where the output folder goes.

use std::path::{Path, PathBuf};

/// Drops duplicates and folders nested inside another one, so adding a folder
/// and then a photo from one of its subfolders still counts as one source.
pub fn collapse(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut sorted: Vec<&PathBuf> = roots.iter().collect();
    sorted.sort_by_key(|root| root.as_os_str().len());
    let mut kept: Vec<PathBuf> = Vec::new();
    for root in sorted {
        if !kept.iter().any(|parent| root.starts_with(parent)) {
            kept.push(root.clone());
        }
    }
    kept
}

/// Keeps only the folders that still hold at least one listed image.
pub fn prune<'a>(
    roots: &[PathBuf],
    images: impl Iterator<Item = &'a Path> + Clone,
) -> Vec<PathBuf> {
    roots
        .iter()
        .filter(|root| images.clone().any(|image| image.starts_with(root)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn nested_and_repeated_folders_count_once() {
        let roots = paths(&["/a/b/c", "/a/b", "/a/b", "/a/bee"]);
        assert_eq!(collapse(&roots), paths(&["/a/b", "/a/bee"]));
    }

    #[test]
    fn folders_without_images_are_dropped() {
        let images = paths(&["/a/b/1.jpg"]);
        let kept = prune(&paths(&["/a/b", "/z"]), images.iter().map(PathBuf::as_path));
        assert_eq!(kept, paths(&["/a/b"]));
    }
}
