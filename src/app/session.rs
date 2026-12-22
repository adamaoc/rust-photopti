//! What the user is working on: photos, settings and the cover. Holds the
//! rules and knows nothing about drawing or threads.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::batch::{Batch, Cover, CoverOutcome, Summary};
use crate::crop::CoverCrop;
use crate::discovery::Found;
use crate::imaging::{Output, Resize};
use crate::labels::{grouped, plural};
use crate::settings::{ResizeMode, Settings};
use crate::sources;

const DISCARD_WINDOW: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Session {
    pub settings: Settings,
    pub rename: String,
    pub status: String,
    /// Shown above the gallery when a search stopped early.
    pub notice: Option<String>,
    photos: Vec<PathBuf>,
    known: HashSet<PathBuf>,
    roots: Vec<PathBuf>,
    output_base: Option<PathBuf>,
    selected: Option<PathBuf>,
    cover: Option<Cover>,
    edit: Option<CoverEdit>,
}

/// An open crop editor. The session's cover holds the live crop meanwhile.
struct CoverEdit {
    previous: Option<Cover>,
    is_new: bool,
    /// A new crop waits for the photo's shape before its box means anything.
    needs_fit: bool,
    changed: bool,
    discard_until: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditState {
    Unchanged,
    NewCover,
    Changed,
    /// Esc was pressed once with unsaved changes.
    ConfirmDiscard,
}

impl Session {
    pub fn new(settings: Settings) -> Self {
        Session { settings, ..Session::default() }
    }

    pub fn photos(&self) -> &[PathBuf] {
        &self.photos
    }
    pub fn selected(&self) -> Option<&Path> {
        self.selected.as_deref()
    }
    pub fn cover(&self) -> Option<&Cover> {
        self.cover.as_ref()
    }
    pub fn is_cover(&self, photo: &Path) -> bool {
        self.cover.as_ref().is_some_and(|cover| cover.image == photo)
    }
    pub fn is_editing_cover(&self) -> bool {
        self.edit.is_some()
    }
    pub fn output_base(&self) -> Option<&Path> {
        self.output_base.as_deref()
    }

    pub fn needs_output_base(&self) -> bool {
        sources::collapse(&self.roots).len() > 1
    }

    pub fn source_summary(&self) -> String {
        match sources::collapse(&self.roots).as_slice() {
            [] => String::new(),
            [only] => only.display().to_string(),
            several => format!("{} folders", several.len()),
        }
    }

    pub fn add(&mut self, found: Found) {
        let before = self.photos.len();
        for file in found.files {
            if self.known.insert(file.clone()) {
                self.photos.push(file);
            }
        }
        for root in found.roots {
            if !self.roots.contains(&root) {
                self.roots.push(root);
            }
        }
        // Different sources may need a different output folder.
        self.output_base = None;
        let added = self.photos.len() - before;
        self.status = if added == 0 && !found.truncated {
            "No new photos were found.".into()
        } else {
            String::new()
        };
        if found.truncated {
            self.notice = Some(format!(
                "Stopped at {} photos. Add smaller folders to include the rest.",
                grouped(self.photos.len())
            ));
        } else if added > 0 {
            self.notice = None;
        }
    }

    pub fn remove(&mut self, photo: &Path) {
        self.photos.retain(|known| known != photo);
        self.known.remove(photo);
        if self.selected.as_deref() == Some(photo) {
            self.selected = None;
        }
        if self.is_cover(photo) {
            self.cover = None;
            self.edit = None;
        }
        self.roots = sources::prune(&self.roots, self.photos.iter().map(PathBuf::as_path));
        if !self.needs_output_base() {
            self.output_base = None;
        }
    }

    pub fn clear(&mut self) {
        *self = Session {
            settings: std::mem::take(&mut self.settings),
            rename: std::mem::take(&mut self.rename),
            ..Session::default()
        };
    }

    pub fn select(&mut self, photo: &Path) {
        self.selected = Some(photo.to_path_buf());
    }

    pub fn choose_output_base(&mut self, folder: PathBuf) {
        self.output_base = Some(folder);
        self.status.clear();
    }

    /// Opens the crop editor, making `photo` the cover if it is not already.
    pub fn edit_cover(&mut self, photo: &Path) {
        if self.edit.is_some() {
            return;
        }
        let previous = self.cover.clone();
        let is_new = !self.is_cover(photo);
        if is_new {
            self.cover = Some(Cover { image: photo.to_path_buf(), crop: CoverCrop::default() });
        }
        self.edit = Some(CoverEdit {
            previous,
            is_new,
            needs_fit: is_new,
            changed: false,
            discard_until: None,
        });
        self.status.clear();
    }

    /// The live crop while the editor is open. Does not count as a change;
    /// see [`Session::change_crop`].
    pub fn crop_mut(&mut self) -> Option<&mut CoverCrop> {
        self.edit.as_ref()?;
        self.cover.as_mut().map(|cover| &mut cover.crop)
    }

    /// Shapes a new crop box once the photo's shape is known. Later calls do nothing.
    pub fn fit_new_crop(&mut self, image_aspect: f64) {
        let (Some(edit), Some(cover)) = (&mut self.edit, &mut self.cover) else { return };
        if std::mem::take(&mut edit.needs_fit) {
            cover.crop.fit_to_image(image_aspect);
        }
    }

    pub fn change_crop(&mut self, change: impl FnOnce(&mut CoverCrop)) {
        let (Some(edit), Some(cover)) = (&mut self.edit, &mut self.cover) else { return };
        change(&mut cover.crop);
        edit.changed = true;
        edit.discard_until = None;
    }

    pub fn edit_state(&self) -> EditState {
        match &self.edit {
            Some(edit) if edit.discard_until.is_some_and(|until| until > Instant::now()) => {
                EditState::ConfirmDiscard
            }
            Some(edit) if edit.is_new => EditState::NewCover,
            Some(edit) if edit.changed => EditState::Changed,
            _ => EditState::Unchanged,
        }
    }

    pub fn save_cover(&mut self) {
        if self.edit.take().is_some() {
            self.status = "Cover saved. It is made when you process the photos.".into();
        }
    }

    /// Puts back whatever cover there was before the editor opened.
    pub fn cancel_cover(&mut self) {
        let Some(edit) = self.edit.take() else { return };
        self.cover = edit.previous;
        self.status = match (edit.is_new, edit.changed, &self.cover) {
            (true, _, None) => "No cover set.".into(),
            (true, _, Some(_)) => "Cover unchanged.".into(),
            (false, true, _) => "Crop changes discarded. The saved cover is unchanged.".into(),
            (false, false, _) => String::new(),
        };
    }

    /// Esc closes the editor at once when nothing would be lost. Otherwise it
    /// has to be pressed twice.
    pub fn press_escape(&mut self) {
        match self.edit_state() {
            EditState::Unchanged | EditState::ConfirmDiscard => self.cancel_cover(),
            EditState::NewCover | EditState::Changed => {
                if let Some(edit) = &mut self.edit {
                    edit.discard_until = Some(Instant::now() + DISCARD_WINDOW);
                }
            }
        }
    }

    pub fn remove_cover(&mut self) {
        if self.cover.take().is_some() {
            self.edit = None;
            self.status = "Cover removed.".into();
        }
    }

    /// Everything a batch needs, or a message saying what is missing.
    pub fn to_batch(&self) -> Result<Batch, String> {
        if self.photos.is_empty() {
            return Err("Add photos first.".into());
        }
        if self.needs_output_base() && self.output_base.is_none() {
            return Err(
                "Your photos come from more than one folder. Choose where to save them.".into()
            );
        }
        let settings = &self.settings;
        Ok(Batch {
            images: self.photos.clone(),
            roots: self.roots.clone(),
            output_base: self.output_base.clone(),
            output_name: settings.output_name.clone(),
            rename: Some(self.rename.clone()).filter(|name| !name.trim().is_empty()),
            resize: match settings.resize_mode {
                ResizeMode::Width => {
                    Resize::Width { pixels: settings.width, enlarge: settings.enlarge }
                }
                ResizeMode::Percent => Resize::Percent(settings.percent),
            },
            output: Output {
                format: settings.format,
                quality: settings.quality,
                background: settings.background,
                keep_metadata: settings.keep_metadata,
            },
            cover: self.cover.clone(),
        })
    }
}

pub fn describe_result(summary: &Summary) -> String {
    let mut text = if summary.cancelled() {
        format!("Cancelled. {} done, {} skipped", summary.processed, summary.skipped)
    } else {
        format!("{} done", plural(summary.processed, "photo"))
    };
    if summary.failed_images() > 0 {
        text += &format!(", {} failed", summary.failed_images());
    }
    text += match summary.cover {
        CoverOutcome::Created(_) => ". Cover created.",
        CoverOutcome::Failed => ". The cover could not be made.",
        CoverOutcome::NotAsked => ".",
    };
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crop::Aspect;

    fn found(files: &[&str], roots: &[&str]) -> Found {
        Found {
            files: files.iter().map(PathBuf::from).collect(),
            roots: roots.iter().map(PathBuf::from).collect(),
            truncated: false,
        }
    }

    fn session() -> Session {
        let mut session = Session::default();
        session.add(found(&["/a/1.jpg", "/a/2.jpg"], &["/a"]));
        session
    }

    #[test]
    fn adding_again_does_not_repeat_photos() {
        let mut session = session();
        session.add(found(&["/a/1.jpg"], &["/a"]));
        assert_eq!(session.photos().len(), 2);
        assert_eq!(session.status, "No new photos were found.");
    }

    #[test]
    fn several_folders_need_an_output_folder_until_one_is_removed() {
        let mut session = session();
        assert!(session.to_batch().is_ok());
        session.add(found(&["/b/3.jpg"], &["/b"]));
        assert!(session.to_batch().unwrap_err().contains("more than one folder"));
        session.choose_output_base("/out".into());
        assert_eq!(session.to_batch().unwrap().output_base, Some("/out".into()));
        session.remove(Path::new("/b/3.jpg"));
        assert_eq!(session.to_batch().unwrap().output_base, None);
        assert_eq!(session.source_summary(), "/a");
    }

    #[test]
    fn removing_the_cover_photo_removes_the_cover() {
        let mut session = session();
        session.select(Path::new("/a/1.jpg"));
        session.edit_cover(Path::new("/a/1.jpg"));
        session.save_cover();
        session.remove(Path::new("/a/1.jpg"));
        assert!(session.cover().is_none() && session.selected().is_none());
    }

    #[test]
    fn cancelling_restores_the_saved_cover_and_crop() {
        let mut session = session();
        session.edit_cover(Path::new("/a/1.jpg"));
        session.change_crop(|crop| crop.set_aspect(Aspect::Square, 1.5));
        session.save_cover();
        let saved = session.cover().unwrap().crop.clone();

        session.edit_cover(Path::new("/a/1.jpg"));
        session.change_crop(|crop| crop.move_by(5.0, 0.0));
        session.cancel_cover();
        assert_eq!(session.cover().unwrap().crop, saved);

        session.edit_cover(Path::new("/a/2.jpg"));
        assert_eq!(session.edit_state(), EditState::NewCover);
        session.cancel_cover();
        assert!(session.is_cover(Path::new("/a/1.jpg")));
    }

    #[test]
    fn cancelling_a_first_cover_leaves_none() {
        let mut session = session();
        session.edit_cover(Path::new("/a/1.jpg"));
        session.cancel_cover();
        assert!(session.cover().is_none());
    }

    #[test]
    fn escape_asks_twice_only_when_something_would_be_lost() {
        let mut session = session();
        session.edit_cover(Path::new("/a/1.jpg"));
        session.press_escape();
        assert_eq!(session.edit_state(), EditState::ConfirmDiscard);
        session.change_crop(|crop| crop.move_by(1.0, 0.0));
        assert_eq!(session.edit_state(), EditState::NewCover);
        session.save_cover();

        session.edit_cover(Path::new("/a/1.jpg"));
        session.press_escape();
        assert!(!session.is_editing_cover());
    }

    #[test]
    fn clearing_keeps_settings() {
        let mut session = session();
        session.settings.width = 1234;
        session.clear();
        assert!(session.photos().is_empty());
        assert_eq!(session.settings.width, 1234);
    }
}
