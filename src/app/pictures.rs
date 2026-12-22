//! Sizes and pictures for the photos on screen, loaded only when needed.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

use super::workers::Workers;
use crate::imaging::ImageInfo;

/// Long side in pixels. Sharp on a Retina screen at the gallery's row height.
const THUMBNAIL_SIDE: u32 = 480;
const PREVIEW_SIDE: u32 = 2400;
/// Roughly three screens' worth. Older ones are dropped and reloaded if needed.
const MAX_THUMBNAILS: usize = 240;

#[derive(Default)]
pub struct Pictures {
    infos: HashMap<PathBuf, Option<ImageInfo>>,
    thumbnails: HashMap<PathBuf, Thumbnail>,
    loading: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    preview: Option<(PathBuf, Option<TextureHandle>)>,
    frame: u64,
}

struct Thumbnail {
    texture: TextureHandle,
    last_used: u64,
}

impl Pictures {
    /// `None` while loading, `Some(None)` when the file cannot be read.
    pub fn info(&self, photo: &Path) -> Option<Option<&ImageInfo>> {
        self.infos.get(photo).map(Option::as_ref)
    }

    /// Width divided by height, once known.
    pub fn aspect(&self, photo: &Path) -> Option<f64> {
        let info = self.infos.get(photo)?.as_ref()?;
        Some(f64::from(info.width) / f64::from(info.height))
    }

    pub fn set_info(&mut self, photo: PathBuf, info: Option<ImageInfo>) {
        self.infos.insert(photo, info);
    }

    pub fn has_failed(&self, photo: &Path) -> bool {
        self.failed.contains(photo)
    }

    pub fn thumbnail(&mut self, photo: &Path) -> Option<TextureHandle> {
        let thumbnail = self.thumbnails.get_mut(photo)?;
        thumbnail.last_used = self.frame;
        Some(thumbnail.texture.clone())
    }

    /// Call once per frame with the photos on or near the screen, in order.
    pub fn show<'a>(&mut self, photos: impl Iterator<Item = &'a Path>, workers: &Workers) {
        self.frame += 1;
        let mut missing = Vec::new();
        for photo in photos {
            if let Some(thumbnail) = self.thumbnails.get_mut(photo) {
                thumbnail.last_used = self.frame;
            } else if !self.failed.contains(photo) {
                missing.push(photo.to_path_buf());
            }
        }
        if missing.iter().any(|photo| !self.loading.contains(photo)) {
            for dropped in workers.want_thumbnails(Vec::new(), THUMBNAIL_SIDE) {
                self.loading.remove(&dropped);
            }
            missing.retain(|photo| self.loading.insert(photo.clone()));
            workers.want_thumbnails(missing, THUMBNAIL_SIDE);
        }
    }

    pub fn set_thumbnail(
        &mut self,
        context: &Context,
        photo: PathBuf,
        picture: Option<ColorImage>,
    ) {
        // Ignores photos that were removed while loading.
        if !self.loading.remove(&photo) {
            return;
        }
        let Some(picture) = picture else {
            self.failed.insert(photo);
            return;
        };
        let name = photo.to_string_lossy().into_owned();
        let texture = context.load_texture(name, picture, TextureOptions::LINEAR);
        self.thumbnails.insert(photo, Thumbnail { texture, last_used: self.frame });
        if self.thumbnails.len() > MAX_THUMBNAILS {
            let oldest = self
                .thumbnails
                .iter()
                .filter(|(_, thumbnail)| thumbnail.last_used < self.frame)
                .min_by_key(|(_, thumbnail)| thumbnail.last_used)
                .map(|(photo, _)| photo.clone());
            if let Some(oldest) = oldest {
                self.thumbnails.remove(&oldest);
            }
        }
    }

    /// The large picture for the crop editor, or the thumbnail until it loads.
    pub fn preview(&mut self, photo: &Path, workers: &Workers) -> Option<TextureHandle> {
        match &self.preview {
            Some((loaded, texture)) if loaded == photo => {
                if let Some(texture) = texture {
                    return Some(texture.clone());
                }
            }
            _ => {
                self.preview = Some((photo.to_path_buf(), None));
                workers.read_preview(photo.to_path_buf(), PREVIEW_SIDE);
            }
        }
        self.thumbnail(photo)
    }

    pub fn set_preview(&mut self, context: &Context, photo: &Path, picture: Option<ColorImage>) {
        if let (Some((wanted, texture)), Some(picture)) = (&mut self.preview, picture)
            && wanted == photo
        {
            *texture = Some(context.load_texture("cover preview", picture, TextureOptions::LINEAR));
        }
    }

    /// Frees the large picture when the crop editor closes.
    pub fn close_preview(&mut self) {
        self.preview = None;
    }

    pub fn forget(&mut self, photo: &Path) {
        self.infos.remove(photo);
        self.thumbnails.remove(photo);
        self.loading.remove(photo);
        self.failed.remove(photo);
    }
}
