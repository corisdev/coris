//! Pictures an agent's tools return (`088`): what is kept of one, the limits
//! checked before it is decoded, and its pixels. A picture is only ever read
//! from the data of the answer, never from an address or a path (FR-008).

use std::io::Cursor;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::{ImageFormat, ImageReader, RgbaImage};
use serde::{Deserialize, Serialize};

/// The most one picture may be.
pub const MAX_BYTES: u64 = 10 * 1000 * 1000;
/// The most pixels one may have, and the longest side.
const MAX_PIXELS: u64 = 50_000_000;
const MAX_SIDE: u32 = 20_000;
/// The most pictures one call shows.
pub const MAX_IN_CALL: usize = 8;
/// The most a session keeps: the newest ones.
pub const MAX_IN_SESSION: usize = 100;
pub const MAX_SESSION_BYTES: u64 = 50 * 1000 * 1000;
/// The longest side and the most pixels a picture is drawn with.
const DRAWN_SIDE: u32 = 8192;
const DRAWN_PIXELS: u64 = 8_000_000;

/// A picture of a tool call (data-model.md `ToolPicture`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPicture {
    /// As the agent sent it.
    pub mime: String,
    pub bytes: u64,
    /// Width and height, from the head of the file.
    pub size: Option<(u32, u32)>,
    /// Unix milliseconds it came.
    pub at: u64,
    /// The file; `None` when it was left out.
    pub data: Option<PictureData>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<LeftOut>,
}

/// Why a picture is not shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeftOut {
    TooLarge,
    Broken,
    /// Of a kind Coris does not draw.
    Kind,
    /// Past the limit of one call.
    TooMany,
    /// Newer ones took its room.
    Old,
}

/// The bytes of a picture's file; base64 when saved, and never printed
/// (FR-009).
#[derive(Clone, PartialEq, Eq)]
pub struct PictureData(pub Arc<[u8]>);

impl std::fmt::Debug for PictureData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} bytes", self.0.len())
    }
}

impl Serialize for PictureData {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for PictureData {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let data = STANDARD.decode(text).map_err(serde::de::Error::custom)?;
        Ok(PictureData(data.into()))
    }
}

/// The kinds Coris draws, told by the file and not by what the agent says.
fn format(data: &[u8]) -> Option<ImageFormat> {
    image::guess_format(data).ok().filter(|f| {
        matches!(
            f,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif
        )
    })
}

/// Checks a picture without decoding its pixels.
fn check(mime: &str, base64: &str) -> Result<(Vec<u8>, (u32, u32)), LeftOut> {
    if base64.len() as u64 / 4 * 3 > MAX_BYTES {
        return Err(LeftOut::TooLarge);
    }
    let data = STANDARD.decode(base64).map_err(|_| LeftOut::Broken)?;
    let Some(format) = format(&data) else {
        let known = ["image/png", "image/jpeg", "image/webp", "image/gif"].contains(&mime);
        return Err(if known {
            LeftOut::Broken
        } else {
            LeftOut::Kind
        });
    };
    let (w, h) = ImageReader::with_format(Cursor::new(&data), format)
        .into_dimensions()
        .map_err(|_| LeftOut::Broken)?;
    if w == 0 || h == 0 {
        return Err(LeftOut::Broken);
    }
    if w.max(h) > MAX_SIDE || u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(LeftOut::TooLarge);
    }
    Ok((data, (w, h)))
}

impl ToolPicture {
    /// A picture as an answer holds it.
    pub fn read(mime: &str, base64: &str, at: u64) -> Self {
        let mut picture = Self::unread(mime, base64, at);
        match check(mime, base64) {
            Ok((data, size)) => {
                picture.bytes = data.len() as u64;
                picture.size = Some(size);
                picture.data = Some(PictureData(data.into()));
            }
            Err(why) => picture.left_out = Some(why),
        }
        picture
    }

    /// A picture past the limit of one call, not looked at.
    pub fn passed_over(mime: &str, base64: &str, at: u64) -> Self {
        ToolPicture {
            left_out: Some(LeftOut::TooMany),
            ..Self::unread(mime, base64, at)
        }
    }

    fn unread(mime: &str, base64: &str, at: u64) -> Self {
        ToolPicture {
            mime: mime.chars().take(40).collect(),
            bytes: base64.len() as u64 / 4 * 3,
            size: None,
            at,
            data: None,
            left_out: None,
        }
    }

    /// Lets its data go.
    pub fn leave_out(&mut self, why: LeftOut) {
        self.data = None;
        self.left_out = Some(why);
    }

    /// What the picture is in words, for the exported text.
    pub fn name(&self) -> String {
        self.line().unwrap_or_else(|| {
            let (w, h) = self.size.unwrap_or_default();
            format!("Picture, {w} × {h}, {}", size_text(self.bytes))
        })
    }

    /// The line in the place of a picture that is not shown.
    pub fn line(&self) -> Option<String> {
        let why = match self.left_out? {
            LeftOut::TooLarge => "It is over the limit.",
            LeftOut::Broken => "It is damaged.",
            LeftOut::Kind => "Coris cannot draw this kind.",
            LeftOut::TooMany => "The step has too many.",
            LeftOut::Old => "It was left out to keep the session small.",
        };
        Some(format!(
            "Picture not shown: {}, {}. {why}",
            self.mime,
            size_text(self.bytes)
        ))
    }
}

/// "9 KB", "2.1 MB".
fn size_text(bytes: u64) -> String {
    if bytes < 1_000_000 {
        format!("{} KB", bytes.div_ceil(1000))
    } else {
        format!("{:.1} MB", bytes as f64 / 1_000_000.)
    }
}

/// The pixels of a file [`ToolPicture::read`] took, of an animation the first
/// picture, made smaller when it is larger than can be drawn. Slow: not on
/// the interface's thread.
pub fn first_frame(data: &[u8]) -> Option<RgbaImage> {
    let image = ImageReader::with_format(Cursor::new(data), format(data)?)
        .decode()
        .ok()?
        .into_rgba8();
    let (w, h) = image.dimensions();
    let pixels = f64::from(w) * f64::from(h);
    let scale = (f64::from(DRAWN_SIDE) / f64::from(w.max(h)))
        .min((DRAWN_PIXELS as f64 / pixels).sqrt())
        .min(1.);
    if scale == 1. {
        return Some(image);
    }
    let side = |n: u32| ((f64::from(n) * scale) as u32).max(1);
    Some(image::imageops::thumbnail(&image, side(w), side(h)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A picture of one color in `format`, as base64.
    pub(crate) fn picture(w: u32, h: u32, format: ImageFormat) -> String {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::new(w, h))
            .write_to(&mut out, format)
            .unwrap();
        STANDARD.encode(out.into_inner())
    }

    #[test]
    fn each_kind_is_read_by_its_head_and_drawn() {
        for (format, mime) in [
            (ImageFormat::Png, "image/png"),
            (ImageFormat::Jpeg, "image/jpeg"),
            (ImageFormat::Gif, "image/gif"),
            (ImageFormat::WebP, "image/webp"),
        ] {
            // What the agent calls it does not matter.
            for mime in [mime, "image/x"] {
                let p = ToolPicture::read(mime, &picture(30, 20, format), 7);
                assert_eq!((p.size, p.left_out, p.at), (Some((30, 20)), None, 7));
                assert_eq!(p.line(), None);
                let drawn = first_frame(&p.data.unwrap().0).unwrap();
                assert_eq!(drawn.dimensions(), (30, 20));
            }
        }
    }

    #[test]
    fn a_picture_that_cannot_be_shown_says_why() {
        let read = |mime: &str, data: &str| {
            let p = ToolPicture::read(mime, data, 0);
            assert!(p.data.is_none());
            (p.left_out.unwrap(), p.line().unwrap())
        };
        let png = picture(30, 20, ImageFormat::Png);
        assert_eq!(read("image/png", "not base64!").0, LeftOut::Broken);
        assert_eq!(
            read("image/png", &STANDARD.encode("<html>")).0,
            LeftOut::Broken
        );
        assert_eq!(read("image/png", &png[..24]).0, LeftOut::Broken);
        assert_eq!(
            read("image/svg+xml", &STANDARD.encode("<svg/>")),
            (
                LeftOut::Kind,
                "Picture not shown: image/svg+xml, 1 KB. Coris cannot draw this kind.".into()
            )
        );
        // Only its length is looked at.
        let long = "!".repeat(MAX_BYTES as usize / 3 * 4 + 8);
        assert_eq!(
            read("image/png", &long),
            (
                LeftOut::TooLarge,
                "Picture not shown: image/png, 10.0 MB. It is over the limit.".into()
            )
        );
    }

    /// A head may promise any size: nothing is decoded to find out.
    #[test]
    fn a_picture_with_too_many_pixels_is_refused_by_its_head() {
        let mut data = STANDARD.decode(picture(1, 1, ImageFormat::Gif)).unwrap();
        for (w, h) in [(20_001u16, 1u16), (10_000, 5_001)] {
            data[6..8].copy_from_slice(&w.to_le_bytes());
            data[8..10].copy_from_slice(&h.to_le_bytes());
            let p = ToolPicture::read("image/gif", &STANDARD.encode(&data), 0);
            assert_eq!(p.left_out, Some(LeftOut::TooLarge), "{w} x {h}");
        }
    }

    #[test]
    fn a_large_picture_is_drawn_smaller() {
        let p = ToolPicture::read("image/png", &picture(100, 10_000, ImageFormat::Png), 0);
        let drawn = first_frame(&p.data.unwrap().0).unwrap();
        assert_eq!(drawn.dimensions(), (81, 8192));
    }

    #[test]
    fn a_picture_is_saved_whole_and_never_printed() {
        let png = picture(30, 20, ImageFormat::Png);
        let p = ToolPicture::read("image/png", &png, 7);
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains(&png));
        assert_eq!(serde_json::from_str::<ToolPicture>(&json).unwrap(), p);
        assert!(!format!("{p:?}").contains(&png[..16]), "{p:?}");
    }
}
