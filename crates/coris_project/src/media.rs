//! Files shown as pictures (`specs/050-media-preview`): which files are
//! images, and the zoom of the image view. Reading a picture runs nothing.

use std::path::Path;

/// A file kind the image view draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Ico,
    Tiff,
    /// Text, shown rendered or as source like Markdown.
    Svg,
}

impl MediaKind {
    /// The kind of `path` by its extension, in any letter case.
    pub fn of(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            "gif" => Self::Gif,
            "webp" => Self::Webp,
            "bmp" => Self::Bmp,
            "ico" => Self::Ico,
            "tif" | "tiff" => Self::Tiff,
            "svg" => Self::Svg,
            _ => return None,
        })
    }

    /// Whether the file is binary pixels, not text.
    pub fn is_raster(self) -> bool {
        self != Self::Svg
    }
}

/// The zoom steps of a click, as scales (VS Code's Image Preview).
pub const ZOOM_STEPS: [f32; 18] = [
    0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1., 1.5, 2., 3., 5., 7., 10., 15., 20.,
];

/// Below a step by less than this still counts as on it.
const EPSILON: f32 = 0.001;

/// The next step above `scale`, or `None` at the largest.
pub fn zoom_in(scale: f32) -> Option<f32> {
    ZOOM_STEPS.into_iter().find(|s| *s > scale + EPSILON)
}

/// The next step below `scale`, or `None` at the smallest.
pub fn zoom_out(scale: f32) -> Option<f32> {
    ZOOM_STEPS.into_iter().rev().find(|s| *s < scale - EPSILON)
}

/// `scale` within the first and last step, for wheel and pinch zoom.
pub fn clamp_zoom(scale: f32) -> f32 {
    scale.clamp(ZOOM_STEPS[0], ZOOM_STEPS[ZOOM_STEPS.len() - 1])
}

/// The scale that fits an image of `image` (width, height) in a view of
/// `view` with `margin` on each side; never above 1, so a small image
/// shows at its own size.
pub fn fit_scale(image: (f32, f32), view: (f32, f32), margin: f32) -> f32 {
    let room = |v: f32| (v - 2. * margin).max(1.);
    if image.0 <= 0. || image.1 <= 0. {
        return 1.;
    }
    (room(view.0) / image.0).min(room(view.1) / image.1).min(1.)
}

/// One axis of an image drawn at `scale` in a view `view` long: the
/// scrollable content's length and where the image starts in it. A smaller
/// image is centered; a larger one has `margin` before and after it.
pub fn place(image: f32, scale: f32, view: f32, margin: f32) -> (f32, f32) {
    let drawn = image * scale;
    let content = (drawn + 2. * margin).max(view);
    (content, (content - drawn) / 2.)
}

/// One axis of the scroll (how far the content is scrolled, from 0) after
/// the scale goes from `from` to `to`, so the image point under `pointer`
/// (from the view's start) stays under it.
pub fn zoom_scroll(
    image: f32,
    view: f32,
    margin: f32,
    (scroll, pointer): (f32, f32),
    (from, to): (f32, f32),
) -> f32 {
    let (_, start) = place(image, from, view, margin);
    let at = ((pointer + scroll - start) / from).clamp(0., image);
    let (content, start) = place(image, to, view, margin);
    (start + at * to - pointer).clamp(0., (content - view).max(0.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_extension_in_any_case() {
        assert_eq!(MediaKind::of(Path::new("a/logo.PNG")), Some(MediaKind::Png));
        assert_eq!(MediaKind::of(Path::new("p.jpeg")), Some(MediaKind::Jpeg));
        assert_eq!(MediaKind::of(Path::new("p.JPG")), Some(MediaKind::Jpeg));
        assert_eq!(MediaKind::of(Path::new("s.tif")), Some(MediaKind::Tiff));
        assert_eq!(MediaKind::of(Path::new("i.svg")), Some(MediaKind::Svg));
        assert!(!MediaKind::Svg.is_raster());
        assert!(MediaKind::Gif.is_raster());
        for none in ["p.avif", "notes.txt", "Makefile", ".png"] {
            assert_eq!(MediaKind::of(Path::new(none)), None, "{none}");
        }
    }

    #[test]
    fn zoom_goes_to_the_next_step() {
        assert_eq!(zoom_in(1.), Some(1.5));
        assert_eq!(zoom_out(1.), Some(0.9));
        assert_eq!(zoom_in(0.37), Some(0.4));
        assert_eq!(zoom_out(0.37), Some(0.3));
        assert_eq!(zoom_in(4.), Some(5.));
        assert_eq!(zoom_in(20.), None);
        assert_eq!(zoom_out(0.1), None);
        assert_eq!(zoom_out(0.05), None);
        assert_eq!(clamp_zoom(50.), 20.);
        assert_eq!(clamp_zoom(0.01), 0.1);
    }

    #[test]
    fn fit_shrinks_but_never_enlarges() {
        assert_eq!(fit_scale((100., 50.), (800., 600.), 16.), 1.);
        assert_eq!(fit_scale((1536., 100.), (800., 600.), 16.), 0.5);
        assert_eq!(fit_scale((100., 1136.), (800., 600.), 16.), 0.5);
        assert_eq!(fit_scale((0., 0.), (800., 600.), 16.), 1.);
    }

    #[test]
    fn a_small_image_is_centered_and_a_large_one_has_a_margin() {
        assert_eq!(place(100., 1., 800., 16.), (800., 350.));
        assert_eq!(place(1000., 1., 800., 16.), (1032., 16.));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        // 1000 px image at 1x in an 800 view, scrolled 116: the pointer at
        // 400 is over image pixel 500; at 2x that pixel is at 16 + 1000.
        assert_eq!(zoom_scroll(1000., 800., 16., (116., 400.), (1., 2.)), 616.);
        // Zooming out to a size that fits scrolls back to the start.
        assert_eq!(zoom_scroll(1000., 800., 16., (116., 400.), (1., 0.5)), 0.);
    }
}
