//! Cover crop geometry. The crop box is stored as percentages of the upright
//! image, so it does not depend on how large the image is drawn.

pub const MAX_DIMENSION: u32 = 20_000;
pub const MIN_CROP_PERCENT: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aspect {
    Wide,
    Square,
    Classic,
    Free,
}

impl Aspect {
    pub const ALL: [Aspect; 4] = [Aspect::Wide, Aspect::Square, Aspect::Classic, Aspect::Free];

    pub fn label(self) -> &'static str {
        match self {
            Aspect::Wide => "16:9",
            Aspect::Square => "1:1",
            Aspect::Classic => "4:3",
            Aspect::Free => "Free",
        }
    }

    /// Width divided by height, or `None` for a free crop.
    fn ratio(self, orientation: Orientation) -> Option<f64> {
        let (long, short) = match self {
            Aspect::Wide => (16.0, 9.0),
            Aspect::Square => (1.0, 1.0),
            Aspect::Classic => (4.0, 3.0),
            Aspect::Free => return None,
        };
        Some(match orientation {
            Orientation::Landscape => long / short,
            Orientation::Portrait => short / long,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Landscape,
    Portrait,
}

impl Orientation {
    pub fn label(self) -> &'static str {
        match self {
            Orientation::Landscape => "Landscape",
            Orientation::Portrait => "Portrait",
        }
    }
}

/// Which output dimension the user last set. The other one follows the ratio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Width,
    Height,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Whole-pixel region of the upright image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRegion {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl CropBox {
    fn moved(self, dx: f64, dy: f64) -> Self {
        CropBox {
            x: (self.x + dx).clamp(0.0, 100.0 - self.width),
            y: (self.y + dy).clamp(0.0, 100.0 - self.height),
            ..self
        }
    }

    /// Reshapes the box to `ratio`, keeping its centre where the image edges
    /// allow. Without `width`, the box keeps roughly the same area.
    fn fitted(self, ratio: f64, image_aspect: f64, width: Option<f64>) -> Self {
        let relative = ratio / image_aspect;
        let mut w = match width {
            Some(width) => width.clamp(MIN_CROP_PERCENT, 100.0),
            None => {
                let area = (self.width * self.height).max(MIN_CROP_PERCENT.powi(2));
                (area * relative).sqrt()
            }
        };
        let mut h = w / relative;
        if w > 100.0 {
            w = 100.0;
            h = w / relative;
        }
        if h > 100.0 {
            h = 100.0;
            w = h * relative;
        }
        let w = w.clamp(MIN_CROP_PERCENT, 100.0);
        let h = h.clamp(MIN_CROP_PERCENT, 100.0);
        CropBox {
            x: (self.x + self.width / 2.0 - w / 2.0).clamp(0.0, 100.0 - w),
            y: (self.y + self.height / 2.0 - h / 2.0).clamp(0.0, 100.0 - h),
            width: w,
            height: h,
        }
    }

    pub fn to_pixels(self, image_width: u32, image_height: u32) -> PixelRegion {
        let (w, h) = (f64::from(image_width), f64::from(image_height));
        let left = ((self.x / 100.0 * w).floor() as u32).min(image_width.saturating_sub(1));
        let top = ((self.y / 100.0 * h).floor() as u32).min(image_height.saturating_sub(1));
        PixelRegion {
            left,
            top,
            width: ((self.width / 100.0 * w).round() as u32).clamp(1, (image_width - left).max(1)),
            height: ((self.height / 100.0 * h).round() as u32)
                .clamp(1, (image_height - top).max(1)),
        }
    }
}

/// The cover image's crop and output size. Every edit keeps the two in step.
#[derive(Clone, Debug, PartialEq)]
pub struct CoverCrop {
    aspect: Aspect,
    orientation: Orientation,
    width: u32,
    height: u32,
    anchor: Anchor,
    area: CropBox,
}

impl Default for CoverCrop {
    fn default() -> Self {
        CoverCrop {
            aspect: Aspect::Wide,
            orientation: Orientation::Landscape,
            width: 1600,
            height: 900,
            anchor: Anchor::Width,
            area: CropBox { x: 5.0, y: 24.6875, width: 90.0, height: 50.625 },
        }
    }
}

impl CoverCrop {
    pub fn aspect(&self) -> Aspect {
        self.aspect
    }
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }
    pub fn output_size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn area(&self) -> CropBox {
        self.area
    }

    fn ratio(&self, image_aspect: f64) -> f64 {
        self.aspect
            .ratio(self.orientation)
            .unwrap_or(self.area.width / self.area.height * image_aspect)
    }

    fn set_output(&mut self, value: u32, anchor: Anchor, image_aspect: f64) -> bool {
        let ratio = self.ratio(image_aspect);
        let value_f = f64::from(value);
        let (width, height) = match anchor {
            Anchor::Width => (value_f, (value_f / ratio).round().max(1.0)),
            Anchor::Height => ((value_f * ratio).round().max(1.0), value_f),
        };
        let allowed = 1.0..=f64::from(MAX_DIMENSION);
        if !allowed.contains(&width) || !allowed.contains(&height) {
            return false;
        }
        self.anchor = anchor;
        self.width = width as u32;
        self.height = height as u32;
        true
    }

    fn refresh_output(&mut self, image_aspect: f64) {
        let value = match self.anchor {
            Anchor::Width => self.width,
            Anchor::Height => self.height,
        };
        self.set_output(value, self.anchor, image_aspect);
    }

    /// Call when the image's real shape is known, before showing the crop.
    pub fn fit_to_image(&mut self, image_aspect: f64) {
        self.area = self.area.fitted(self.ratio(image_aspect), image_aspect, None);
        if self.aspect == Aspect::Free {
            self.refresh_output(image_aspect);
        }
    }

    pub fn set_aspect(&mut self, aspect: Aspect, image_aspect: f64) {
        self.aspect = aspect;
        self.anchor = match self.orientation {
            Orientation::Portrait => Anchor::Height,
            Orientation::Landscape => Anchor::Width,
        };
        self.refresh_output(image_aspect);
        self.area = self.area.fitted(self.ratio(image_aspect), image_aspect, None);
    }

    pub fn flip_orientation(&mut self, image_aspect: f64) {
        let old_ratio = self.ratio(image_aspect);
        self.orientation = match self.orientation {
            Orientation::Landscape => Orientation::Portrait,
            Orientation::Portrait => Orientation::Landscape,
        };
        std::mem::swap(&mut self.width, &mut self.height);
        self.anchor = match self.anchor {
            Anchor::Width => Anchor::Height,
            Anchor::Height => Anchor::Width,
        };
        if self.aspect == Aspect::Free {
            self.area = self.area.fitted(1.0 / old_ratio, image_aspect, None);
            self.refresh_output(image_aspect);
        } else {
            self.area = self.area.fitted(self.ratio(image_aspect), image_aspect, None);
        }
    }

    /// Sets the crop width as a percentage of the image, keeping its shape.
    pub fn set_scale(&mut self, percent: f64, image_aspect: f64) {
        self.area = self.area.fitted(self.ratio(image_aspect), image_aspect, Some(percent));
    }

    /// Returns false, and changes nothing, when either side would leave 1..=20000.
    pub fn set_output_width(&mut self, width: u32, image_aspect: f64) -> bool {
        self.set_output(width, Anchor::Width, image_aspect)
    }

    pub fn set_output_height(&mut self, height: u32, image_aspect: f64) -> bool {
        self.set_output(height, Anchor::Height, image_aspect)
    }

    pub fn move_by(&mut self, dx: f64, dy: f64) {
        self.area = self.area.moved(dx, dy);
    }

    /// Keyboard resize: grows or shrinks by a percentage of the image width.
    pub fn grow_by(&mut self, delta: f64, image_aspect: f64) {
        if self.aspect == Aspect::Free {
            let scale = (self.area.width + delta) / self.area.width;
            self.area.width =
                (self.area.width * scale).clamp(MIN_CROP_PERCENT, 100.0 - self.area.x);
            self.area.height =
                (self.area.height * scale).clamp(MIN_CROP_PERCENT, 100.0 - self.area.y);
            self.refresh_output(image_aspect);
        } else {
            self.set_scale(self.area.width + delta, image_aspect);
        }
    }

    /// Drags the bottom-right corner. `start` is the box when the drag began;
    /// the top-left corner stays put.
    pub fn drag_corner(&mut self, start: CropBox, dx: f64, dy: f64, image_aspect: f64) {
        let room = (100.0 - start.x, 100.0 - start.y);
        if self.aspect == Aspect::Free {
            self.area = CropBox {
                width: (start.width + dx).clamp(MIN_CROP_PERCENT, room.0),
                height: (start.height + dy).clamp(MIN_CROP_PERCENT, room.1),
                ..start
            };
            self.refresh_output(image_aspect);
            return;
        }
        let relative = self.ratio(image_aspect) / image_aspect;
        let max = room.0.min(room.1 * relative);
        let min = MIN_CROP_PERCENT.max(MIN_CROP_PERCENT * relative).min(max);
        let width = (start.width + dx).clamp(min, max);
        self.area = CropBox { width, height: width / relative, ..start };
    }

    pub fn describe(&self) -> String {
        format!(
            "{} {} · {} × {} px",
            self.aspect.label(),
            self.orientation.label().to_lowercase(),
            self.width,
            self.height
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHOTO: f64 = 1.5;

    fn shape(crop: &CoverCrop, image_aspect: f64) -> f64 {
        crop.area.width / crop.area.height * image_aspect
    }

    fn assert_close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} is not {b}");
    }

    #[test]
    fn new_covers_start_at_16_by_9() {
        let crop = CoverCrop::default();
        assert_eq!(crop.output_size(), (1600, 900));
        assert_eq!(crop.describe(), "16:9 landscape · 1600 × 900 px");
    }

    #[test]
    fn fitting_uses_the_real_image_shape_and_stays_inside() {
        for image in [0.5, 1.0, PHOTO, 3.0] {
            let mut crop = CoverCrop::default();
            crop.fit_to_image(image);
            assert_close(shape(&crop, image), 16.0 / 9.0);
            assert!(crop.area.x >= 0.0 && crop.area.x + crop.area.width <= 100.0 + 1e-9);
            assert!(crop.area.y >= 0.0 && crop.area.y + crop.area.height <= 100.0 + 1e-9);
        }
    }

    #[test]
    fn flipping_swaps_the_output_and_flips_back_exactly() {
        let mut crop = CoverCrop::default();
        crop.fit_to_image(PHOTO);
        crop.flip_orientation(PHOTO);
        assert_eq!(crop.output_size(), (900, 1600));
        assert_close(shape(&crop, PHOTO), 9.0 / 16.0);
        crop.flip_orientation(PHOTO);
        assert_eq!(crop.output_size(), (1600, 900));
    }

    #[test]
    fn output_follows_whichever_side_was_edited() {
        let mut crop = CoverCrop::default();
        assert!(crop.set_output_width(800, PHOTO));
        assert_eq!(crop.output_size(), (800, 450));
        assert!(crop.set_output_height(1080, PHOTO));
        assert_eq!(crop.output_size(), (1920, 1080));
    }

    #[test]
    fn refuses_output_sizes_out_of_range() {
        let mut crop = CoverCrop::default();
        assert!(!crop.set_output_width(0, PHOTO));
        assert!(!crop.set_output_height(20_000, PHOTO));
        assert_eq!(crop.output_size(), (1600, 900));
    }

    #[test]
    fn moving_stops_at_the_edges() {
        let mut crop = CoverCrop::default();
        crop.move_by(-50.0, 500.0);
        assert_close(crop.area.x, 0.0);
        assert_close(crop.area.y + crop.area.height, 100.0);
    }

    #[test]
    fn corner_drag_keeps_the_shape_and_top_left_corner() {
        let mut crop = CoverCrop::default();
        crop.fit_to_image(PHOTO);
        let start = crop.area;
        for dx in [-500.0, -20.0, 3.0, 500.0] {
            crop.drag_corner(start, dx, 0.0, PHOTO);
            assert_close(crop.area.x, start.x);
            assert_close(crop.area.y, start.y);
            assert_close(shape(&crop, PHOTO), 16.0 / 9.0);
            assert!(crop.area.x + crop.area.width <= 100.0 + 1e-9);
            assert!(crop.area.y + crop.area.height <= 100.0 + 1e-9);
        }
    }

    #[test]
    fn free_crop_output_follows_the_box() {
        let mut crop = CoverCrop::default();
        crop.set_aspect(Aspect::Free, PHOTO);
        let start = CropBox { x: 0.0, y: 0.0, width: 50.0, height: 50.0 };
        crop.drag_corner(start, 0.0, 25.0, PHOTO);
        assert_eq!(crop.output_size(), (1600, 1600));
    }

    #[test]
    fn scale_shrinks_when_the_height_would_not_fit() {
        let mut crop = CoverCrop::default();
        crop.set_aspect(Aspect::Square, 3.0);
        crop.set_scale(100.0, 3.0);
        assert_close(crop.area.height, 100.0);
        assert_close(crop.area.width, 100.0 / 3.0);
    }

    #[test]
    fn converts_to_whole_pixels_inside_the_image() {
        let area = CropBox { x: 10.0, y: 20.0, width: 50.0, height: 25.0 };
        assert_eq!(
            area.to_pixels(1000, 800),
            PixelRegion { left: 100, top: 160, width: 500, height: 200 }
        );
        let edge = CropBox { x: 99.0, y: 99.0, width: 1.0, height: 1.0 };
        assert_eq!(edge.to_pixels(10, 10), PixelRegion { left: 9, top: 9, width: 1, height: 1 });
    }
}
